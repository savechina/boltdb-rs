//! Transaction layer: `Tx` handle, shared `RawTx`, and managed `update`/`view`.
//!
//! Ownership: the `update`/`view` scope owns a `bumpalo::Bump` arena and a
//! `RawTx`; `Tx<'tx>`/`Bucket<'tx>`/`Cursor<'tx>` borrow them for `'tx`. Keys
//! and values are copied into the arena (append-only, heap-stable), so reads
//! return `&'tx [u8]` soundly — references point into the arena (alive for `'tx`),
//! never into a lock guard. Mutation is serialized by `Mutex`.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use bumpalo::Bump;

use crate::bucket::Bucket;
use crate::common::bucket::{BUCKET_HEADER_SIZE, InBucket};
use crate::common::inode::Inode;
use crate::common::meta::{META_SLOT_COUNT, Meta, meta_page_id};
use crate::common::page::{BUCKET_LEAF_FLAG, MappedLeafElement, MappedPage};
use crate::common::types::{FIRST_DATA_PGID, INLINE_BUCKET_THRESHOLD_DIVISOR};
use crate::common::{PgId, TxId};
use crate::cursor::Cursor;
use crate::db::{MappingSnapshot, RawDB};
use crate::errors::Error;
use crate::node::{DEFAULT_FILL_PERCENT, NodeArena, NodeData, NodeId, SpillSink};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EntryKind {
    Missing,
    Record,
    Bucket,
}

/// Lazy node cache for one bucket path. `root_node` handles inline buckets,
/// whose page id is zero and therefore cannot use the page-id cache alone.
#[derive(Debug, Default)]
pub(crate) struct RawBucket {
    pub(crate) root: PgId,
    pub(crate) root_node: Option<NodeId>,
    pub(crate) nodes: HashMap<PgId, NodeId>,
    pub(crate) sequence: u64,
    /// Durable leaf-page bytes for a root-page-zero bucket (after `InBucket`).
    pub(crate) inline_page: Option<Vec<u8>>,
}

struct TxSpillSink<'a, 'tx> {
    tx: &'a RawTx<'tx>,
    meta: &'a mut Meta,
}

impl<'a, 'tx> SpillSink for TxSpillSink<'a, 'tx> {
    fn allocate(&mut self, count: usize) -> PgId {
        self.tx.alloc(self.meta, count)
    }

    fn write(&mut self, pgid: PgId, data: &NodeData) -> crate::Result<()> {
        self.tx.write_node_timed(pgid, data)
    }

    fn free(&mut self, pgid: PgId) -> crate::Result<()> {
        let Some(fl) = &self.tx.db.freelist else {
            return Ok(());
        };
        let overflow = self.tx.page_overflow(pgid)?;
        let txid = self.meta.txid();
        fl.lock().free(txid, pgid, overflow)
    }
}

/// Shared transaction state, borrowed for `'tx` by the managed closure.
pub struct RawTx<'tx> {
    db: Arc<RawDB>,
    writable: bool,
    meta: Mutex<Meta>,
    pub(crate) byte_arena: parking_lot::Mutex<Bump>,
    /// Live node arena. All arena mutation is serialized by `trees`.
    pub(crate) node_arena: parking_lot::Mutex<NodeArena>,
    /// Internal transaction-state lock order is `trees -> node_arena`.
    /// `trees` owns bucket namespace metadata; `node_arena` owns live nodes.
    pub(crate) trees: parking_lot::Mutex<HashMap<Vec<Vec<u8>>, RawBucket>>,
    closed: AtomicBool,
    writer_guard: Mutex<Option<parking_lot::ArcMutexGuard<parking_lot::RawMutex, ()>>>,
    commit_handlers: Mutex<Vec<Box<dyn FnOnce() + Send + 'tx>>>,
    /// Read-tx freelist pin (bbolt `AddReadonlyTXID`); removed at close.
    pin: Option<TxId>,
    /// Immutable mapping generation captured at begin (FR-033/FR-043).
    mapping_snapshot: Option<MappingSnapshot>,
    /// Old root pages of buckets deleted in this tx; freed at commit (T071).
    deleted_roots: Mutex<Vec<PgId>>,
    /// Live per-tx counters, snapshotted by `Tx::stats` (T074).
    stats: TxCounters,
}

impl<'tx> Drop for RawTx<'tx> {
    fn drop(&mut self) {
        // FR-039: dropping the last handle of an unclosed tx rolls it back
        // (releases the writer lock and the reader pin; discards live nodes).
        self.close();
    }
}

/// Append-only arena allocation valid for `'tx`.
///
/// SAFETY(FR-045): the arena is owned by `RawTx`, held via `Arc` by every
/// handle for the transaction's lifetime `'tx`; allocations are append-only
/// and never freed during that transaction. The lifetime extension is the sole
/// transaction-arena lifetime-branding boundary.
pub(crate) fn byte_alloc<'tx>(byte_arena: &Bump, bytes: &[u8]) -> &'tx [u8] {
    let r: &[u8] = byte_arena.alloc_slice_copy(bytes);
    unsafe { std::mem::transmute::<&[u8], &'tx [u8]>(r) }
}

pub(crate) fn checked_mapped_page_span(
    pgid: PgId,
    page_size: u64,
    overflow: u32,
) -> crate::Result<(u64, u64)> {
    let start = pgid
        .checked_mul(page_size)
        .ok_or(crate::errors::Error::Invalid)?;
    let pages = (overflow as u64)
        .checked_add(1)
        .ok_or(crate::errors::Error::Invalid)?;
    let length = pages
        .checked_mul(page_size)
        .ok_or(crate::errors::Error::Invalid)?;
    let end = start
        .checked_add(length)
        .ok_or(crate::errors::Error::Invalid)?;
    Ok((start, end))
}

impl<'tx> RawTx<'tx> {
    /// Allocate a transaction-stable byte slice from shared state.
    ///
    /// The returned slice is owned by the arena, so dropping the mutex guard is
    /// safe; the lock exists only to serialize Bump's interior mutation.
    pub(crate) fn alloc_bytes(&self, bytes: &[u8]) -> &'tx [u8] {
        let arena = self.byte_arena.lock();
        byte_alloc(&arena, bytes)
    }

    /// Borrow one page span directly from this transaction's immutable map.
    /// Used only by committed-read cursors; writers keep their owned arena path.
    pub(crate) fn mapped_page<'borrow>(
        &'borrow self,
        pgid: PgId,
    ) -> crate::Result<crate::common::page::MappedPage<'tx>> {
        let snapshot = self
            .mapping_snapshot
            .as_ref()
            .ok_or(crate::errors::Error::InvalidMapping)?;
        let ps = self.db.page_size();
        let start = pgid
            .checked_mul(ps as u64)
            .ok_or(crate::errors::Error::Invalid)?;
        let header_end = start
            .checked_add(ps as u64)
            .ok_or(crate::errors::Error::Invalid)?;
        let header = snapshot.slice_tx(start as usize, header_end as usize)?;
        let overflow = crate::common::page::PageHeader::from_bytes(header)?.overflow();
        let (_, end) = checked_mapped_page_span(pgid, ps as u64, overflow)?;
        let bytes = snapshot.slice_tx(start as usize, end as usize)?;
        crate::common::page::MappedPage::from_node_bytes(bytes, pgid)
    }

    /// Read bytes from this transaction's immutable mapping generation.
    pub(crate) fn read_range(&self, off: u64, len: usize) -> crate::Result<Vec<u8>> {
        self.db
            .read_range_from(self.mapping_snapshot.as_ref(), off, len)
    }

    pub(crate) fn page_overflow(&self, pgid: PgId) -> crate::Result<u32> {
        let ps = self.db.page_size();
        let hdr = self.read_range(pgid * ps as u64, ps)?;
        Ok(crate::common::page::PageHeader::from_bytes(&hdr)?.overflow())
    }

    pub(crate) fn load_node(&self, pgid: PgId) -> crate::Result<NodeData> {
        self.db.load_node_from(self.mapping_snapshot.as_ref(), pgid)
    }
}

/// A transaction handle (managed `update`/`view`).
#[derive(Clone)]
pub struct Tx<'tx> {
    state: Arc<RawTx<'tx>>,
    _lt: PhantomData<&'tx ()>,
}

impl<'tx> RawTx<'tx> {
    pub(crate) fn load(db: Arc<RawDB>, writable: bool) -> crate::Result<Self> {
        db.check_open()?;
        let byte_arena = Bump::new();
        let stats = TxCounters::default();
        // bbolt beginTx obtains a coherent mmap/meta view before tree setup.
        // In Rust, cloning the snapshot under the mapping lock is that same
        // short critical section.
        let (mapping_snapshot, mut meta) = db.begin_mapping_meta()?;
        let mut pin = None;
        if writable {
            // bbolt tx.init: a writable tx's id is last committed + 1.
            meta.inc_txid();
        } else if let Some(fl) = &db.freelist {
            // Pin the snapshot's pages before loading them (bbolt beginTx).
            let tid = meta.txid();
            fl.lock().add_readonly_txid(tid);
            pin = Some(tid);
        }
        db.tx_opened(writable)?;
        let top_level = match Self::load_root_headers(&db, Some(&mapping_snapshot), &meta, &stats) {
            Ok(b) => b,
            Err(e) => {
                if let Some(tid) = pin {
                    if let Some(fl) = &db.freelist {
                        fl.lock().remove_readonly_txid(tid);
                    }
                }
                db.tx_closed(writable);
                return Err(e);
            }
        };
        let mut trees = HashMap::new();
        trees.insert(
            Vec::new(),
            RawBucket {
                root: meta.root_bucket().root_page(),
                ..RawBucket::default()
            },
        );
        trees.extend(top_level);
        Ok(Self {
            db,
            writable,
            meta: Mutex::new(meta),
            byte_arena: parking_lot::Mutex::new(byte_arena),
            node_arena: NodeArena::new().into(),
            trees: parking_lot::Mutex::new(trees),
            closed: AtomicBool::new(false),
            writer_guard: Mutex::new(None),
            commit_handlers: Mutex::new(Vec::new()),
            pin,
            mapping_snapshot: Some(mapping_snapshot),
            deleted_roots: Mutex::new(Vec::new()),
            stats,
        })
    }

    /// Scan only top-level bucket headers. Records and nested namespaces are
    /// materialized through the live-node tree on demand.
    fn load_root_headers(
        db: &RawDB,
        snapshot: Option<&MappingSnapshot>,
        meta: &Meta,
        stats: &TxCounters,
    ) -> crate::Result<HashMap<Vec<Vec<u8>>, RawBucket>> {
        fn walk(
            db: &RawDB,
            snapshot: Option<&MappingSnapshot>,
            pgid: PgId,
            stats: &TxCounters,
            buckets: &mut HashMap<Vec<Vec<u8>>, RawBucket>,
        ) -> crate::Result<()> {
            let node = db.load_node_from(snapshot, pgid)?;
            stats.node_count.fetch_add(1, Ordering::Relaxed);
            if node.is_leaf {
                for entry in &node.inodes {
                    if entry.flags() & BUCKET_LEAF_FLAG != 0 {
                        let header = InBucket::from_value(entry.value())?;
                        buckets.insert(
                            vec![entry.key().clone()],
                            RawBucket {
                                root: header.root_page(),
                                sequence: header.in_sequence(),
                                inline_page: (header.root_page() == 0)
                                    .then(|| entry.value().to_vec()),
                                ..RawBucket::default()
                            },
                        );
                    }
                }
            } else {
                for e in &node.inodes {
                    walk(db, snapshot, e.pgid(), stats, buckets)?;
                }
            }
            stats.node_deref.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
        let mut buckets = HashMap::new();
        let root_pgid = meta.root_bucket().root_page();
        if root_pgid != 0 {
            walk(db, snapshot, root_pgid, stats, &mut buckets)?;
        }
        Ok(buckets)
    }

    /// Idempotent close: unpin, merge stats, account, release the writer lock.
    fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Some(tid) = self.pin {
            if let Some(fl) = &self.db.freelist {
                fl.lock().remove_readonly_txid(tid);
            }
        }
        self.db.merge_tx_stats(&self.stats.snapshot());
        self.db.tx_closed(self.writable);
        *self.writer_guard.lock() = None;
    }

    pub(crate) fn inc_cursor_count(&self) {
        self.stats.cursor_count.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn is_writable(&self) -> bool {
        self.writable
    }

    pub(crate) fn check_open(&self) -> crate::Result<()> {
        if self.closed.load(Ordering::Acquire) {
            return Err(Error::TxClosed);
        }
        Ok(())
    }

    pub(crate) fn bucket_exists(&self, path: &[Vec<u8>]) -> bool {
        if self.check_open().is_err() {
            return false;
        }
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        self.ensure_tree(&mut arena, &mut trees, path).is_ok()
    }

    /// Materialize every inode in the bucket's live tree. Branch children are
    /// recursively materialized so traversal and statistics use one authority.
    fn collect_tree_inodes(
        &self,
        arena: &mut NodeArena,
        cache: &mut HashMap<PgId, NodeId>,
        current: NodeId,
        output: &mut Vec<Inode>,
    ) -> crate::Result<()> {
        let (is_leaf, inodes, _children) = {
            let node = arena.node(current).ok_or(Error::Invalid)?;
            (node.is_leaf, node.inodes.clone(), node.children.clone())
        };
        if is_leaf {
            output.extend(inodes);
            return Ok(());
        }
        for inode in inodes {
            let parent = current;
            let child = self.materialize(arena, cache, inode.pgid(), Some(parent))?;
            if let Some(child_node) = arena.node_mut(child) {
                child_node.parent_key = inode.key().clone();
            }
            if let Some(parent_node) = arena.node_mut(parent) {
                if !parent_node.children.contains(&child) {
                    parent_node.children.push(child);
                }
            }
            self.collect_tree_inodes(arena, cache, child, output)?;
        }
        Ok(())
    }

    /// Return ordered inode payload for a bucket, using only live-tree state.
    fn bucket_inodes(&self, path: &[Vec<u8>]) -> crate::Result<Vec<Inode>> {
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let root = self.ensure_tree(&mut arena, &mut trees, path)?;
        let tree = trees.get_mut(path).ok_or(Error::Invalid)?;
        let mut output = Vec::new();
        self.collect_tree_inodes(&mut arena, &mut tree.nodes, root, &mut output)?;
        Ok(output)
    }

    pub(crate) fn bucket_names(&self) -> Vec<Vec<u8>> {
        if self.check_open().is_err() {
            return Vec::new();
        }
        self.bucket_inodes(&[])
            .unwrap_or_default()
            .into_iter()
            .filter(|inode| inode.flags() & BUCKET_LEAF_FLAG != 0)
            .map(|inode| inode.key().clone())
            .collect()
    }
    pub(crate) fn child_names(&self, path: &[Vec<u8>]) -> Vec<Vec<u8>> {
        if self.check_open().is_err() {
            return Vec::new();
        }
        self.bucket_inodes(path)
            .unwrap_or_default()
            .into_iter()
            .filter(|inode| inode.flags() & BUCKET_LEAF_FLAG != 0)
            .map(|inode| inode.key().clone())
            .collect()
    }

    pub(crate) fn create_bucket(&self, path: &[Vec<u8>]) -> crate::Result<()> {
        self.check_open()?;
        if !self.writable {
            return Err(Error::TxNotWritable);
        }
        let (name, parent) = path.split_last().ok_or(Error::BucketNameRequired)?;
        if name.is_empty() {
            return Err(Error::BucketNameRequired);
        }
        // Lock order: trees -> node_arena.
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let parent_root = self.ensure_tree(&mut arena, &mut trees, parent)?;
        let parent_tree = trees.get_mut(parent).ok_or(Error::BucketNotFound)?;
        let existing_kind = {
            let leaf = self.leaf_for_key(&mut arena, &mut parent_tree.nodes, parent_root, name)?;
            arena
                .node(leaf)
                .and_then(|node| node.get(name))
                .map(|inode| {
                    if inode.flags() & BUCKET_LEAF_FLAG == 0 {
                        EntryKind::Record
                    } else {
                        EntryKind::Bucket
                    }
                })
                .unwrap_or(EntryKind::Missing)
        };
        match existing_kind {
            EntryKind::Record => return Err(Error::IncompatibleValue),
            EntryKind::Bucket => return Err(Error::BucketExists),
            EntryKind::Missing => {}
        }
        // New buckets have no old root page (bbolt root=0); the root page is
        // allocated at commit spill. No phantom high-water-mark bump (T071).
        {
            let header = InBucket::new(0, 0).to_value();
            let leaf = self.leaf_for_key(&mut arena, &mut parent_tree.nodes, parent_root, name)?;
            if let Some(node) = arena.node_mut(leaf) {
                node.put(name, name, &header, 0, BUCKET_LEAF_FLAG);
            }
        }
        if trees.insert(path.to_vec(), RawBucket::default()).is_some() {
            return Err(Error::BucketExists);
        }
        Ok(())
    }

    /// Classify whether `key` is absent, a value record, or a child bucket.
    fn key_kind(&self, path: &[Vec<u8>], key: &[u8]) -> crate::Result<EntryKind> {
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let root = self.ensure_tree(&mut arena, &mut trees, path)?;
        let cache = trees.get_mut(path).ok_or(Error::Invalid)?;
        let leaf = self.leaf_for_key(&mut arena, &mut cache.nodes, root, key)?;
        let kind = arena
            .node(leaf)
            .and_then(|node| node.get(key))
            .map(|inode| {
                if inode.flags() & BUCKET_LEAF_FLAG == 0 {
                    EntryKind::Record
                } else {
                    EntryKind::Bucket
                }
            })
            .unwrap_or(EntryKind::Missing);
        Ok(kind)
    }

    pub(crate) fn delete_bucket(&self, path: &[Vec<u8>]) -> crate::Result<()> {
        self.check_open()?;
        if !self.writable {
            return Err(Error::TxNotWritable);
        }
        let (name, parent) = path.split_last().ok_or(Error::BucketNotFound)?;
        match self.key_kind(parent, name)? {
            EntryKind::Missing => return Err(Error::BucketNotFound),
            EntryKind::Record => return Err(Error::IncompatibleValue),
            EntryKind::Bucket => {}
        }
        // Lock order: trees -> node_arena.
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let parent_root = self.ensure_tree(&mut arena, &mut trees, parent)?;
        let parent_tree = trees.get_mut(parent).ok_or(Error::BucketNotFound)?;
        let removed = {
            let leaf = self.leaf_for_key(&mut arena, &mut parent_tree.nodes, parent_root, name)?;
            let inode = arena
                .node(leaf)
                .and_then(|node| node.get(name))
                .filter(|inode| inode.flags() & BUCKET_LEAF_FLAG != 0)
                .ok_or(Error::BucketNotFound)?;
            let header = InBucket::from_value(inode.value())?;
            let removed = header.root_page();
            if let Some(node) = arena.node_mut(leaf) {
                node.del(name);
            }
            removed
        };
        // The whole old subtree becomes garbage at commit (T071). Recording
        // the root here keeps rollback trivially safe: nothing is freed yet.
        if removed >= 2 {
            self.deleted_roots.lock().push(removed);
        }
        let path = parent
            .iter()
            .cloned()
            .chain(std::iter::once(name.clone()))
            .collect::<Vec<_>>();
        // Invalidate the deleted namespace and every descendant cache entry;
        // stale nested handles must resolve through the missing ancestor.
        trees.retain(|cached_path, _| !cached_path.starts_with(&path));
        Ok(())
    }

    pub(crate) fn put(&self, path: &[Vec<u8>], key: &[u8], value: &[u8]) -> crate::Result<()> {
        self.check_open()?;
        if !self.writable {
            return Err(Error::TxNotWritable);
        }
        if key.is_empty() {
            return Err(Error::KeyRequired);
        }
        if key.len() > crate::MAX_KEY_SIZE {
            return Err(Error::KeyTooLarge);
        }
        if value.len() > crate::MAX_VALUE_SIZE {
            return Err(Error::ValueTooLarge);
        }
        // Lock order: trees -> node_arena.
        {
            let mut trees = self.trees.lock();
            let mut arena = self.node_arena.lock();
            let root_node = self.ensure_tree(&mut arena, &mut trees, path)?;
            let tree = trees.get_mut(path).ok_or(Error::BucketNotFound)?;
            let leaf = self.leaf_for_key(&mut arena, &mut tree.nodes, root_node, key)?;
            let is_bucket = arena
                .node(leaf)
                .and_then(|node| node.get(key))
                .is_some_and(|entry| entry.flags() & BUCKET_LEAF_FLAG != 0);
            if is_bucket {
                return Err(Error::IncompatibleValue);
            }
            if let Some(node) = arena.node_mut(leaf) {
                node.put(key, key, value, 0, 0);
            }
        }
        Ok(())
    }

    pub(crate) fn delete(&self, path: &[Vec<u8>], key: &[u8]) -> crate::Result<()> {
        self.check_open()?;
        if !self.writable {
            return Err(Error::TxNotWritable);
        }
        // Lock order: trees -> node_arena.
        {
            let mut trees = self.trees.lock();
            let mut arena = self.node_arena.lock();
            let root_node = self.ensure_tree(&mut arena, &mut trees, path)?;
            let tree = trees.get_mut(path).ok_or(Error::BucketNotFound)?;
            let leaf = self.leaf_for_key(&mut arena, &mut tree.nodes, root_node, key)?;
            if let Some(node) = arena.node_mut(leaf) {
                if let Some(inode) = node.get(key) {
                    if inode.flags() & BUCKET_LEAF_FLAG != 0 {
                        return Err(Error::IncompatibleValue);
                    }
                }
                node.del(key);
            }
        }
        Ok(())
    }

    pub(crate) fn get(&self, path: &[Vec<u8>], key: &[u8]) -> Option<&'tx [u8]> {
        if self.closed.load(Ordering::Acquire) {
            return None;
        }
        // Committed read transactions serve point lookups directly from their
        // immutable mapping snapshot. The returned slice borrows the mapping
        // generation owned by RawTx, so no record bytes are copied.
        if !self.writable {
            let page = self.mapped_bucket_page(path)?;
            let element = self.mapped_find(page, key)?;
            if element.is_bucket() {
                return None;
            }
            return element.value().ok();
        }
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let root_node = match self.ensure_tree(&mut arena, &mut trees, path) {
            Ok(root) => root,
            Err(_) => return None,
        };
        let tree = trees.get_mut(path)?;
        let Ok(leaf) = self.leaf_for_key(&mut arena, &mut tree.nodes, root_node, key) else {
            return None;
        };
        arena
            .node(leaf)
            .and_then(|node| node.get(key))
            .filter(|entry| entry.flags() & BUCKET_LEAF_FLAG == 0)
            .map(|entry| self.alloc_bytes(entry.value()))
    }

    /// Resolve a bucket path using only immutable mapped pages. Inline buckets
    /// are pages embedded in the parent leaf value; durable buckets have their
    /// own root page. Returns `None` for missing/wrong-kind paths.
    fn mapped_bucket_page(&self, path: &[Vec<u8>]) -> Option<MappedPage<'tx>> {
        let root_pgid = self.meta.lock().root_bucket().root_page();
        let mut page = self.mapped_page(root_pgid).ok()?;
        for name in path {
            let element = self.mapped_find(page, name)?;
            if !element.is_bucket() {
                return None;
            }
            let value = element.value().ok()?;
            let header = InBucket::from_value(value).ok()?;
            page = if header.root_page() == 0 {
                let inline = value.get(BUCKET_HEADER_SIZE..)?;
                MappedPage::from_node_bytes(inline, 0).ok()?
            } else {
                self.mapped_page(header.root_page()).ok()?
            };
        }
        Some(page)
    }

    /// Binary-search a mapped B+tree. The branch selection mirrors
    /// `leaf_for_key`: choose the child at the first separator >= key, falling
    /// back to the previous child when no separator exactly matches.
    fn mapped_find(&self, mut page: MappedPage<'tx>, key: &[u8]) -> Option<MappedLeafElement<'tx>> {
        loop {
            let count = page.header().count() as usize;
            if page.header().is_leaf_page() {
                let mut index = 0;
                while index < count {
                    let entry = page.leaf_element(index).ok()?;
                    if entry.key().ok()? >= key {
                        break;
                    }
                    index += 1;
                }
                if index >= count {
                    return None;
                }
                let entry = page.leaf_element(index).ok()?;
                return (entry.key().ok()? == key).then_some(entry);
            }
            if count == 0 {
                return None;
            }
            let mut index = 0;
            while index < count {
                let entry = page.branch_element(index).ok()?;
                if entry.key().ok()? >= key {
                    break;
                }
                index += 1;
            }
            let exact = index < count && page.branch_element(index).ok()?.key().ok()? == key;
            if !exact {
                index = index.saturating_sub(1);
            }
            let index = index.min(count - 1);
            let child = page.branch_element(index).ok()?.pgid();
            page = self.mapped_page(child).ok()?;
        }
    }

    pub(crate) fn ensure_tree(
        &self,
        arena: &mut NodeArena,
        trees: &mut HashMap<Vec<Vec<u8>>, RawBucket>,
        path: &[Vec<u8>],
    ) -> crate::Result<NodeId> {
        // Resolve nested headers on demand through the parent's live tree. A
        // bucket created in this transaction already has a staged default tree;
        // re-reading its parent header is both unnecessary and fragile while
        // the parent's leaf split/rebalance state is still in flight.
        let staged_new = trees.get(path).is_some_and(|tree| {
            tree.root == 0
                && tree.root_node.is_none()
                && tree.inline_page.is_none()
                && tree.nodes.is_empty()
        });
        if path.len() > 1
            && !staged_new
            && trees.get(path).is_none_or(|tree| tree.root_node.is_none())
        {
            let (name, parent_path) = path.split_last().ok_or(Error::BucketNotFound)?;
            self.ensure_tree(arena, trees, parent_path)?;
            let parent_tree = trees.get(parent_path).ok_or(Error::BucketNotFound)?;
            let parent_node_id = parent_tree.root_node.ok_or(Error::BucketNotFound)?;
            let header_value = {
                Self::find_bucket_header(self, arena, trees, parent_path, parent_node_id, name)?
                    .ok_or(Error::BucketNotFound)?
            };
            let header = InBucket::from_value(&header_value)?;
            let tree = trees.entry(path.to_vec()).or_default();
            tree.root = header.root_page();
            tree.sequence = header.in_sequence();
            if tree.root == 0 && header_value.len() > BUCKET_HEADER_SIZE {
                tree.inline_page = Some(header_value);
            }
        }

        let existed = trees.contains_key(path);
        let tree = trees.entry(path.to_vec()).or_default();
        if let Some(root) = tree.root_node {
            return Ok(root);
        }

        // Prefer registered durable/live state; there is no separate staging map.
        if tree.root != 0 || tree.inline_page.is_some() {
            let root = if let Some(inline_value) = tree.inline_page.as_ref() {
                let data = NodeData::from_inline_page(inline_value)?;
                let id = arena.alloc(true, 0, Vec::new(), None);
                if let Some(node) = arena.node_mut(id) {
                    node.inodes = data.inodes;
                }
                id
            } else {
                self.materialize(arena, &mut tree.nodes, tree.root, None)?
            };
            tree.root_node = Some(root);
            return Ok(root);
        }

        if !existed {
            trees.remove(path);
            return Err(Error::BucketNotFound);
        }
        // A namespace created in this transaction has no durable root page.
        let root = arena.alloc(true, 0, Vec::new(), None);
        tree.root_node = Some(root);
        Ok(root)
    }

    /// A top-level root can be a multi-page branch. Bucket headers live in its
    /// leaves, so resolve a nested namespace by descending the live branch tree.
    fn find_bucket_header(
        state: &Self,
        arena: &mut NodeArena,
        trees: &mut HashMap<Vec<Vec<u8>>, RawBucket>,
        parent_path: &[Vec<u8>],
        current: NodeId,
        name: &[u8],
    ) -> crate::Result<Option<Vec<u8>>> {
        let node = arena.node(current).ok_or(Error::Invalid)?;
        if node.is_leaf {
            return Ok(node
                .get(name)
                .filter(|inode| inode.flags() & BUCKET_LEAF_FLAG != 0)
                .map(|inode| inode.value().to_vec()));
        }
        let mut index = node
            .inodes
            .partition_point(|inode| inode.key().as_slice() < name);
        let exact = index < node.inodes.len() && node.inodes[index].key().as_slice() == name;
        if !exact {
            index = index.saturating_sub(1);
        }
        let index = index.min(node.inodes.len().saturating_sub(1));
        let child_pgid = node.inodes[index].pgid();
        let cache = &mut trees
            .get_mut(parent_path)
            .ok_or(Error::BucketNotFound)?
            .nodes;
        let child = state.materialize(arena, cache, child_pgid, Some(current))?;
        Self::find_bucket_header(state, arena, trees, parent_path, child, name)
    }

    pub(crate) fn materialize(
        &self,
        arena: &mut NodeArena,
        cache: &mut HashMap<PgId, NodeId>,
        pgid: PgId,
        parent: Option<NodeId>,
    ) -> crate::Result<NodeId> {
        if let Some(&id) = cache.get(&pgid) {
            return Ok(id);
        }
        let data = self.load_node(pgid)?;
        let key = data
            .inodes
            .first()
            .map(|entry| entry.key().clone())
            .unwrap_or_default();
        let id = arena.alloc(data.is_leaf, data.pgid, key, parent);
        if let Some(node) = arena.node_mut(id) {
            node.inodes = data.inodes;
        }
        cache.insert(pgid, id);
        Ok(id)
    }

    /// Binary search a branch chain to the leaf containing `key`.
    fn leaf_for_key(
        &self,
        arena: &mut NodeArena,
        cache: &mut HashMap<PgId, NodeId>,
        mut current: NodeId,
        key: &[u8],
    ) -> crate::Result<NodeId> {
        loop {
            let Some(node) = arena.node(current) else {
                return Err(Error::Invalid);
            };
            if node.is_leaf {
                return Ok(current);
            }
            let mut index = node
                .inodes
                .partition_point(|inode| inode.key().as_slice() < key);
            // bbolt's non-exact branch search selects the previous separator;
            // an exact separator selects the child whose first key matches.
            let exact = index < node.inodes.len() && node.inodes[index].key().as_slice() == key;
            if !exact {
                index = index.saturating_sub(1);
            }
            let index = index.min(node.inodes.len().saturating_sub(1));
            let child_pgid = node.inodes[index].pgid();
            let parent_key = node.inodes[index].key().clone();
            let parent = current;
            current = self.materialize(arena, cache, child_pgid, Some(parent))?;
            if let Some(child_node) = arena.node_mut(current) {
                child_node.parent_key = parent_key;
            }
            if let Some(parent_node) = arena.node_mut(parent) {
                if !parent_node.children.contains(&current) {
                    parent_node.children.push(current);
                }
            }
        }
    }

    pub(crate) fn sequence(&self, path: &[Vec<u8>]) -> crate::Result<u64> {
        self.check_open()?;
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        self.ensure_tree(&mut arena, &mut trees, path)?;
        Ok(trees.get(path).map(|tree| tree.sequence).unwrap_or(0))
    }
    pub(crate) fn set_sequence(&self, path: &[Vec<u8>], v: u64) -> crate::Result<()> {
        self.check_open()?;
        if !self.writable {
            return Err(Error::TxNotWritable);
        }
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        self.ensure_tree(&mut arena, &mut trees, path)?;
        trees.get_mut(path).ok_or(Error::BucketNotFound)?.sequence = v;
        Ok(())
    }
    pub(crate) fn next_sequence(&self, path: &[Vec<u8>]) -> crate::Result<u64> {
        self.check_open()?;
        if !self.writable {
            return Err(Error::TxNotWritable);
        }
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        self.ensure_tree(&mut arena, &mut trees, path)?;
        let tree = trees.get_mut(path).ok_or(Error::BucketNotFound)?;
        // bbolt increments the sequence with Go's wrap-on-overflow semantics.
        // Match that behavior explicitly so debug and release builds agree.
        tree.sequence = tree.sequence.wrapping_add(1);
        Ok(tree.sequence)
    }

    pub(crate) fn for_each_entry<F>(&self, path: &[Vec<u8>], mut f: F) -> crate::Result<()>
    where
        F: FnMut(&'tx [u8], Option<&'tx [u8]>) -> crate::Result<()>,
    {
        self.check_open()?;
        for inode in self.bucket_inodes(path)? {
            let key: &'tx [u8] = self.alloc_bytes(inode.key());
            if inode.flags() & BUCKET_LEAF_FLAG == 0 {
                let value: &'tx [u8] = self.alloc_bytes(inode.value());
                f(key, Some(value))?;
            } else {
                f(key, None)?;
            }
        }
        Ok(())
    }

    pub(crate) fn bucket_stats(
        &self,
        path: &[Vec<u8>],
    ) -> crate::Result<crate::bucket::BucketStats> {
        self.check_open()?;
        // The live namespace is authoritative for both read snapshots and
        // writable staged edits; child subtree metadata is resolved by path.
        let bucket_payload = self.bucket_inodes(path)?;
        let mut stats = Self::local_bucket_stats(&bucket_payload, self.db.page_size());
        let mut child_depth = 0;
        for inode in &bucket_payload {
            if inode.flags() & BUCKET_LEAF_FLAG != 0 {
                let mut child_path = path.to_vec();
                child_path.push(inode.key().clone());
                let child_stats = self.bucket_stats(&child_path)?;
                child_depth = child_depth.max(child_stats.depth);
                stats.add(child_stats);
            }
        }
        // A nested child adds its height below this bucket's local height.
        stats.depth += child_depth;
        // A durable root-zero namespace is represented by an inline page.
        {
            let mut trees = self.trees.lock();
            let mut arena = self.node_arena.lock();
            self.ensure_tree(&mut arena, &mut trees, path)?;
            if let Some(tree) = trees.get(path) {
                if tree.root == 0 {
                    if let Some(inline_page) = &tree.inline_page {
                        stats.inline_bucket_n = 1;
                        stats.inline_bucket_inuse =
                            inline_page.len().saturating_sub(BUCKET_HEADER_SIZE) as i64;
                        // bbolt counts an inline namespace's payload in the
                        // parent leaf's inline accounting, not as a physical page.
                        stats.leaf_page_n = 0;
                        stats.leaf_overflow_n = 0;
                        stats.leaf_alloc = 0;
                        stats.leaf_inuse = 0;
                    }
                }
            }
        }
        Ok(stats)
    }

    /// Statistics for one live bucket level without nested subtrees.
    fn local_bucket_stats(inodes: &[Inode], ps: usize) -> crate::bucket::BucketStats {
        use crate::bucket::BucketStats;
        let leaves = NodeData::leaf_groups(inodes, ps);
        let mut local = BucketStats {
            bucket_n: 1,
            depth: 1,
            ..Default::default()
        };
        for leaf in &leaves {
            local.key_n += leaf.len() as i64;
            let nd = NodeData {
                is_leaf: true,
                inodes: leaf.clone(),
                ..Default::default()
            };
            let pc = nd.page_count(ps);
            local.leaf_page_n += 1;
            local.leaf_overflow_n += (pc - 1) as i64;
            local.leaf_inuse += nd.serialized_size() as i64;
        }
        if leaves.len() > 1 {
            // Mirror the live arena's multi-level branch fanout, not a fixed
            // one-branch approximation.
            let capacity = crate::node::branch_capacity(ps, crate::node::DEFAULT_FILL_PERCENT);
            let mut level = leaves
                .iter()
                .map(|leaf| leaf.first().map(|i| i.key().clone()).unwrap_or_default())
                .collect::<Vec<_>>();
            let mut branch_levels = 0;
            while level.len() > 1 {
                for keys in level.chunks(capacity) {
                    let mut branch = NodeData {
                        is_leaf: false,
                        ..Default::default()
                    };
                    for key in keys {
                        branch.put(key, key, &[], 0, 0);
                    }
                    let pc = branch.page_count(ps);
                    local.branch_page_n += 1;
                    local.branch_overflow_n += (pc - 1) as i64;
                    local.branch_inuse += branch.serialized_size() as i64;
                }
                branch_levels += 1;
                level = level
                    .chunks(capacity)
                    .map(|keys| keys.first().cloned().unwrap_or_default())
                    .collect();
            }
            local.depth += branch_levels;
        }
        local.branch_alloc = (local.branch_page_n + local.branch_overflow_n) * ps as i64;
        local.leaf_alloc = (local.leaf_page_n + local.leaf_overflow_n) * ps as i64;
        local
    }

    pub(crate) fn move_bucket(
        &self,
        child: &[u8],
        source: &[Vec<u8>],
        dest: &[Vec<u8>],
    ) -> crate::Result<()> {
        self.check_open()?;
        if !self.writable {
            return Err(Error::TxNotWritable);
        }
        match self.key_kind(source, child)? {
            EntryKind::Missing => return Err(Error::BucketNotFound),
            EntryKind::Record => return Err(Error::IncompatibleValue),
            EntryKind::Bucket => {}
        }
        if source == dest {
            return Err(Error::SameBuckets);
        }
        match self.key_kind(dest, child)? {
            EntryKind::Record => return Err(Error::IncompatibleValue),
            EntryKind::Bucket => return Err(Error::BucketExists),
            EntryKind::Missing => {}
        }
        // Lock order: trees -> node_arena.
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let source_root = self.ensure_tree(&mut arena, &mut trees, source)?;
        let source_tree = trees.get_mut(source).ok_or(Error::BucketNotFound)?;
        let (source_leaf, moved) = {
            let leaf = self.leaf_for_key(&mut arena, &mut source_tree.nodes, source_root, child)?;
            let inode = arena
                .node(leaf)
                .and_then(|node| node.get(child))
                .filter(|inode| inode.flags() & BUCKET_LEAF_FLAG != 0)
                .ok_or(Error::BucketNotFound)?;
            let moved = inode.clone();
            if let Some(node) = arena.node_mut(leaf) {
                node.del(child);
            }
            (leaf, moved)
        };
        let dest_root = self.ensure_tree(&mut arena, &mut trees, dest)?;
        let dest_tree = trees.get_mut(dest).ok_or(Error::BucketNotFound)?;
        {
            let leaf = self.leaf_for_key(&mut arena, &mut dest_tree.nodes, dest_root, child)?;
            if arena.node(leaf).and_then(|node| node.get(child)).is_some() {
                // Restore the source namespace before reporting the conflict.
                if let Some(node) = arena.node_mut(source_leaf) {
                    node.put(child, child, moved.value(), moved.pgid(), moved.flags());
                }
                return Err(Error::BucketExists);
            }
            if let Some(node) = arena.node_mut(leaf) {
                node.put(child, child, moved.value(), moved.pgid(), moved.flags());
            }
        }
        let source_child = source
            .iter()
            .cloned()
            .chain(std::iter::once(child.to_vec()))
            .collect::<Vec<_>>();
        let dest_child = dest
            .iter()
            .cloned()
            .chain(std::iter::once(child.to_vec()))
            .collect::<Vec<_>>();
        // Preserve live staged state and rewrite every descendant path so the
        // moved namespace keeps its root_node/page-cache association.
        let mut moved_trees = HashMap::new();
        for (path, tree) in trees.drain() {
            if path.starts_with(&source_child) {
                let suffix = &path[source_child.len()..];
                moved_trees.insert(
                    dest_child
                        .iter()
                        .cloned()
                        .chain(suffix.iter().cloned())
                        .collect::<Vec<_>>(),
                    tree,
                );
            } else if !path.starts_with(&dest_child) {
                moved_trees.insert(path, tree);
            }
        }
        *trees = moved_trees;
        Ok(())
    }

    /// Free every page of an old on-disk tree into pending (bbolt `node.free`
    /// over the whole re-spilled subtree). `descend_buckets` also frees nested
    /// bucket subtrees (deleted buckets); otherwise child bucket roots are left
    /// to `write_bucket`'s recursion so each page is freed exactly once.
    fn free_old_tree(
        db: &RawDB,
        snapshot: Option<&MappingSnapshot>,
        txid: TxId,
        pgid: PgId,
        descend_buckets: bool,
    ) -> crate::Result<()> {
        if pgid < FIRST_DATA_PGID {
            return Ok(());
        }
        let node = db.load_node_from(snapshot, pgid)?;
        // Use the on-disk overflow span, not a recomputed size: reference
        // files may pack pages differently (T071).
        let ps = db.page_size();
        let hdr = db.read_range_from(snapshot, pgid * ps as u64, ps)?;
        let overflow = crate::common::page::PageHeader::from_bytes(&hdr)?.overflow();
        if let Some(fl) = &db.freelist {
            fl.lock().free(txid, pgid, overflow)?;
        }
        if node.is_leaf {
            if descend_buckets {
                for e in &node.inodes {
                    if e.flags() & BUCKET_LEAF_FLAG != 0 {
                        let hdr = InBucket::from_value(e.value())?;
                        Self::free_old_tree(db, snapshot, txid, hdr.root_page(), true)?;
                    }
                }
            }
        } else {
            for e in &node.inodes {
                Self::free_old_tree(db, snapshot, txid, e.pgid(), descend_buckets)?;
            }
        }
        Ok(())
    }

    /// Allocate `count` pages and account them in the tx stats (T074).
    fn alloc(&self, meta: &mut Meta, count: usize) -> PgId {
        let pid = self.db.alloc_pgid(meta, count);
        self.stats
            .page_count
            .fetch_add(count as i64, Ordering::Relaxed);
        self.stats
            .page_alloc
            .fetch_add((count * self.db.page_size()) as i64, Ordering::Relaxed);
        pid
    }

    /// Write one node, counting a spill and a timed physical write (T074).
    fn write_node_timed(&self, pgid: PgId, node: &NodeData) -> crate::Result<()> {
        let t = std::time::Instant::now();
        self.db.write_node(pgid, node)?;
        self.stats.spill.fetch_add(1, Ordering::Relaxed);
        self.stats.write.fetch_add(1, Ordering::Relaxed);
        self.stats
            .write_time_ns
            .fetch_add(t.elapsed().as_nanos() as i64, Ordering::Relaxed);
        Ok(())
    }

    /// Snapshot a bucket's live root, sequence, headers, and full inode payload
    /// without retaining either transaction lock across recursive work.
    fn bucket_snapshot(
        &self,
        path: &[Vec<u8>],
    ) -> crate::Result<(NodeId, u64, Vec<Inode>, Vec<Inode>)> {
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let root = self.ensure_tree(&mut arena, &mut trees, path)?;
        let (root, sequence, mut cache) = {
            let tree = trees.get_mut(path).ok_or(Error::Invalid)?;
            (root, tree.sequence, std::mem::take(&mut tree.nodes))
        };
        let mut inodes = Vec::new();
        self.collect_tree_inodes(&mut arena, &mut cache, root, &mut inodes)?;

        if let Some(tree) = trees.get_mut(path) {
            tree.nodes = cache;
        }
        let headers: Vec<Inode> = inodes
            .iter()
            .filter(|inode| inode.flags() & BUCKET_LEAF_FLAG != 0)
            .cloned()
            .collect();
        Ok((root, sequence, inodes, headers))
    }

    /// A namespace is inlineable only when it has no child namespaces and its
    /// serialized live leaf fits bbolt's quarter-page threshold.
    fn inlineable_bucket(inodes: &[Inode], page_size: usize) -> bool {
        if inodes
            .iter()
            .any(|inode| inode.flags() & BUCKET_LEAF_FLAG != 0)
        {
            return false;
        }
        let data = NodeData {
            is_leaf: true,
            pgid: 0,
            inodes: inodes.to_vec(),
        };
        data.serialized_size() <= page_size / INLINE_BUCKET_THRESHOLD_DIVISOR
    }

    /// Build an inline bucket value from the live root payload.
    fn inline_bucket_value(inodes: &[Inode], sequence: u64) -> crate::Result<Vec<u8>> {
        let mut sorted = inodes.to_vec();
        sorted.sort_by(|left, right| left.key().cmp(right.key()));
        let data = NodeData {
            is_leaf: true,
            pgid: 0,
            inodes: sorted,
        };
        let mut value = vec![0_u8; BUCKET_HEADER_SIZE + data.serialized_size()];
        value[..BUCKET_HEADER_SIZE].copy_from_slice(&InBucket::new(0, sequence).to_value());
        data.write_to_buffer(&mut value[BUCKET_HEADER_SIZE..], 0, 0)?;
        Ok(value)
    }

    fn spill_bucket(&self, path: &[Vec<u8>], meta: &mut Meta) -> crate::Result<PgId> {
        let (root, _sequence, _inodes, headers) = self.bucket_snapshot(path)?;
        let page_size = self.db.page_size();

        // Children spill first. A small child becomes a durable inline value;
        // otherwise its live root spills incrementally and its header changes.
        let mut updated_headers = Vec::new();
        for header_inode in headers {
            let name = header_inode.key().clone();
            let mut child_path = path.to_vec();
            child_path.push(name.clone());
            let child_header = InBucket::from_value(header_inode.value())?;
            let (_, child_sequence, child_inodes, _) = self.bucket_snapshot(&child_path)?;
            let value = if Self::inlineable_bucket(&child_inodes, page_size) {
                Self::free_old_tree(
                    &self.db,
                    self.mapping_snapshot.as_ref(),
                    meta.txid(),
                    child_header.root_page(),
                    false,
                )?;
                Self::inline_bucket_value(&child_inodes, child_sequence)?
            } else {
                let pid = self.spill_bucket(&child_path, meta)?;
                InBucket::new(pid, child_sequence).to_value()
            };
            updated_headers.push((name, value));
        }

        // Apply changed child headers, rebalance this level, then spill only
        // dirty live nodes (plus ancestors made dirty by those changes). A
        // bucket root can be a branch page, so headers must be written to the
        // leaf that owns the child key rather than into the branch node.
        let mut cache = {
            let mut trees = self.trees.lock();
            trees
                .get_mut(path)
                .map(|tree| std::mem::take(&mut tree.nodes))
                .unwrap_or_default()
        };
        let mut arena = self.node_arena.lock();
        if let Some(node) = arena.node_mut(root) {
            node.spilled = true;
        }
        for (name, value) in updated_headers {
            let leaf = self.leaf_for_key(&mut arena, &mut cache, root, &name)?;
            if let Some(node) = arena.node_mut(leaf) {
                node.put(&name, &name, &value, 0, BUCKET_LEAF_FLAG);
            }
        }
        arena.rebalance_all(root, page_size);
        let mut sink = TxSpillSink { tx: self, meta };
        let result = arena.spill(root, page_size, DEFAULT_FILL_PERCENT, &mut sink);
        drop(arena);
        let mut trees = self.trees.lock();
        if let Some(tree) = trees.get_mut(path) {
            tree.nodes = cache;
        }
        result
    }

    pub(crate) fn commit(&self) -> crate::Result<()> {
        self.check_open()?;
        if !self.writable {
            return Err(Error::TxNotWritable);
        }
        match self.commit_write() {
            Ok((_need, _mapping)) => {
                self.close();
                for handler in self.commit_handlers.lock().drain(..) {
                    handler();
                }
                Ok(())
            }
            Err(e) => {
                self.close();
                Err(e)
            }
        }
    }

    /// Snapshot commit inputs without holding locks across recursive spill.
    /// The writer lock serializes writers. On any failure the pre-commit
    /// freelist state is restored (bbolt physical rollback), so the prior
    /// committed state remains fully intact (FR-019).
    fn commit_write(&self) -> crate::Result<(usize, Option<crate::db::MappingSnapshot>)> {
        let (txid, old_root, old_fl, mut meta) = {
            let meta = self.meta.lock();
            (
                meta.txid(),
                meta.root_bucket().root_page(),
                meta.freelist(),
                *meta,
            )
        };
        let pre = self.db.freelist.as_ref().map(|f| f.lock().snapshot());
        let r = self.write_committed(&mut meta, txid, old_root, old_fl);
        if r.is_err() {
            if let (Some(fl), Some(snap)) = (&self.db.freelist, pre) {
                fl.lock().restore(snap);
            }
        } else {
            *self.meta.lock() = meta;
        }
        r
    }

    fn write_committed(
        &self,
        meta: &mut Meta,
        txid: TxId,
        _old_root: PgId,
        old_fl: PgId,
    ) -> crate::Result<(usize, Option<crate::db::MappingSnapshot>)> {
        let db = &self.db;
        let ps = db.page_size();
        let spill_start = std::time::Instant::now();
        // Free deleted-bucket subtrees and the old top-level root tree (T071).
        for pid in self.deleted_roots.lock().iter() {
            Self::free_old_tree(db, self.mapping_snapshot.as_ref(), txid, *pid, true)?;
        }
        if old_fl >= FIRST_DATA_PGID && old_fl != crate::common::types::PGID_NO_FREELIST {
            let overflow = self.page_overflow(old_fl)?;
            if let Some(fl) = &db.freelist {
                fl.lock().free(txid, old_fl, overflow)?;
            }
        }
        let (root_id, _root_sequence, _root_inodes, headers) = self.bucket_snapshot(&[])?;
        let mut updated_headers = Vec::new();
        for header_inode in headers {
            let name = header_inode.key().clone();
            let path = vec![name.clone()];
            let old_header = InBucket::from_value(header_inode.value())?;
            let (_, sequence, bucket_inodes, _) = self.bucket_snapshot(&path)?;
            // Top-level buckets always own a durable root page; only nested
            // namespaces qualify for bbolt's inline representation.
            let value = if path.len() > 1 && Self::inlineable_bucket(&bucket_inodes, ps) {
                Self::free_old_tree(
                    db,
                    self.mapping_snapshot.as_ref(),
                    txid,
                    old_header.root_page(),
                    false,
                )?;
                Self::inline_bucket_value(&bucket_inodes, sequence)?
            } else {
                let pid = self.spill_bucket(&path, meta)?;
                InBucket::new(pid, sequence).to_value()
            };
            updated_headers.push((name, value));
        }
        let mut cache = {
            let mut trees = self.trees.lock();
            trees
                .get_mut(&Vec::new())
                .map(|tree| std::mem::take(&mut tree.nodes))
                .unwrap_or_default()
        };
        let mut arena = self.node_arena.lock();
        for (name, value) in updated_headers {
            let leaf = self.leaf_for_key(&mut arena, &mut cache, root_id, &name)?;
            if let Some(node) = arena.node_mut(leaf) {
                node.put(&name, &name, &value, 0, BUCKET_LEAF_FLAG);
            }
        }
        if let Some(node) = arena.node_mut(root_id) {
            node.spilled = true;
        }
        arena.rebalance_all(root_id, ps);
        let mut sink = TxSpillSink { tx: self, meta };
        let root_pgid = arena.spill(root_id, ps, DEFAULT_FILL_PERCENT, &mut sink)?;
        drop(arena);
        {
            let mut trees = self.trees.lock();
            if let Some(tree) = trees.get_mut(&Vec::new()) {
                tree.nodes = cache;
            }
        }
        meta.set_root_bucket(InBucket::new(root_pgid, 0));
        self.stats
            .spill_time_ns
            .fetch_add(spill_start.elapsed().as_nanos() as i64, Ordering::Relaxed);
        // Persist the freelist (COW). Pending pages are NOT released here:
        // release happens at the next writable begin, respecting open reader
        // pins (bbolt beginRWTx/ReleasePendingPages model, T069/T070).
        // With no_freelist_sync the page is skipped and the sentinel recorded;
        // reopen reconstructs the free set by scanning (T077).
        if db.no_freelist_sync {
            meta.set_freelist(crate::common::types::PGID_NO_FREELIST);
        } else if let Some(fl_arc) = &db.freelist {
            let count = fl_arc.lock().estimated_write_page_size().div_ceil(ps);
            let fl_pgid = self.alloc(meta, count);
            let mut owned = crate::common::page::OwnedPage::new(count * ps);
            {
                let fl = fl_arc.lock();
                fl.write_to_buffer(owned.buf_mut(), fl_pgid, ps)?;
            }
            let t = std::time::Instant::now();
            db.write_bytes_at(fl_pgid * ps as u64, owned.buf())?;
            self.stats.write.fetch_add(1, Ordering::Relaxed);
            self.stats
                .write_time_ns
                .fetch_add(t.elapsed().as_nanos() as i64, Ordering::Relaxed);
            meta.set_freelist(fl_pgid);
        }
        let need = meta.pgid() as usize * ps;
        let current_len = {
            let guard = db.current_mapping.read();
            guard
                .as_ref()
                .map(crate::db::MappingSnapshot::len)
                .unwrap_or(0)
        };
        let replacement = (current_len < need)
            .then(|| db.build_mapping(need))
            .transpose()?;
        // Metadata and mapping install share one begin boundary; failed meta
        // publication leaves the previous mapping installed (FR-043/FR-046).
        let t = std::time::Instant::now();
        db.publish_meta_with_mapping(replacement, meta)?;
        self.stats.write.fetch_add(1, Ordering::Relaxed);
        self.stats
            .write_time_ns
            .fetch_add(t.elapsed().as_nanos() as i64, Ordering::Relaxed);
        Ok((need, None))
    }

    pub(crate) fn rollback(&self) -> crate::Result<()> {
        if self.closed.load(Ordering::Acquire) {
            return Err(Error::TxClosed);
        }
        if self.writable {
            if let Some(fl) = &self.db.freelist {
                let txid = self.meta.lock().txid();
                fl.lock().rollback(txid);
            }
        }
        self.node_arena.lock().clear();
        self.trees.lock().clear();
        self.close();
        Ok(())
    }
}

impl<'tx> Tx<'tx> {
    pub(crate) fn from_state(state: Arc<RawTx<'tx>>) -> Self {
        Self {
            state,
            _lt: PhantomData,
        }
    }

    /// The transaction id exposed by this handle.
    pub fn id(&self) -> TxId {
        self.state.meta.lock().txid()
    }
    /// The database this transaction belongs to (api-contract §4).
    pub fn db(&self) -> crate::db::DB {
        crate::db::DB(self.state.db.clone())
    }
    /// A cursor over the transaction root: top-level buckets in key order,
    /// each entry's value `None` (api-contract §4, reference `Tx.Cursor`).
    pub fn cursor(&self) -> Cursor<'tx> {
        Cursor::new(self.state.clone(), Vec::new())
    }
    /// Whether this transaction may mutate the database.
    pub fn is_writable(&self) -> bool {
        self.state.writable
    }
    #[allow(dead_code)] // exercised by db view tests
    pub(crate) fn writable(&self) -> bool {
        self.state.writable
    }

    /// Create a top-level bucket. Rejects empty/duplicate names and requires a
    /// writable transaction.
    pub fn create_bucket(&self, name: &[u8]) -> crate::Result<Bucket<'tx>> {
        let path = vec![name.to_vec()];
        self.state.create_bucket(&path)?;
        Ok(Bucket::new(self.state.clone(), path))
    }
    /// Create a top-level bucket, returning the existing handle if present.
    /// Requires a writable transaction even when the bucket already exists.
    pub fn create_bucket_if_not_exists(&self, name: &[u8]) -> crate::Result<Bucket<'tx>> {
        self.state.check_open()?;
        if !self.state.is_writable() {
            return Err(Error::TxNotWritable);
        }
        let path = vec![name.to_vec()];
        if self.state.bucket_exists(&path) {
            return Ok(Bucket::new(self.state.clone(), path));
        }
        self.create_bucket(name)
    }
    /// Look up a top-level bucket, returning `None` when absent or closed.
    pub fn bucket(&self, name: &[u8]) -> Option<Bucket<'tx>> {
        let path = vec![name.to_vec()];
        if self.state.bucket_exists(&path) {
            Some(Bucket::new(self.state.clone(), path))
        } else {
            None
        }
    }
    /// Delete a top-level bucket and its subtree. Requires a writable
    /// transaction.
    pub fn delete_bucket(&self, name: &[u8]) -> crate::Result<()> {
        self.state.delete_bucket(&[name.to_vec()])
    }
    /// Visit every top-level bucket in key order, passing its name and handle.
    pub fn for_each<F>(&self, mut f: F) -> crate::Result<()>
    where
        F: FnMut(&[u8], &Bucket<'tx>) -> crate::Result<()>,
    {
        self.state.check_open()?;
        for name in self.state.bucket_names() {
            let b = Bucket::new(self.state.clone(), vec![name.clone()]);
            f(&name, &b)?;
        }
        Ok(())
    }
    /// Move a child bucket between namespaces (`None` = root). The only public
    /// bucket-move operation (FR-035).
    pub fn move_bucket(
        &self,
        child: &[u8],
        source: Option<&Bucket<'tx>>,
        dest: Option<&Bucket<'tx>>,
    ) -> crate::Result<()> {
        self.state.check_open()?;
        if !self.state.is_writable() {
            return Err(Error::TxNotWritable);
        }
        if source.is_some_and(|bucket| !bucket.belongs_to(&self.state))
            || dest.is_some_and(|bucket| !bucket.belongs_to(&self.state))
        {
            return Err(Error::DifferentDB);
        }
        let src = source.map(|b| b.path().to_vec()).unwrap_or_default();
        let dst = dest.map(|b| b.path().to_vec()).unwrap_or_default();
        self.state.move_bucket(child, &src, &dst)
    }

    /// A snapshot of this transaction's statistics (api-contract §7).
    pub fn stats(&self) -> TxStats {
        self.state.stats.snapshot()
    }

    /// Current database size in bytes as seen by this transaction.
    pub fn size(&self) -> u64 {
        let m = self.state.meta.lock();
        m.pgid() * self.state.db.page_size() as u64
    }

    /// Write exactly `size()` bytes of the transaction snapshot to `w`
    /// (bbolt `Tx.WriteTo`): this tx's own meta in both slots (meta 1 carries
    /// txid-1), then the data pages. With reader pinning (T069) the snapshot
    /// stays byte-stable even if later commits advance the file.
    pub fn write_to<W: std::io::Write>(&self, mut w: W) -> crate::Result<()> {
        self.state.check_open()?;
        let size = self.size();
        let ps = self.state.db.page_size();
        let mut meta = *self.state.meta.lock();
        let mut current = vec![0u8; ps];
        let mut previous = vec![0u8; ps];
        {
            meta.write_to_buffer(&mut current, !self.state.db.no_freelist_sync)?;
            // write_to_buffer encodes txid parity into page id 0/1.
        }
        meta.set_txid(meta.txid().saturating_sub(1));
        {
            meta.write_to_buffer(&mut previous, !self.state.db.no_freelist_sync)?;
        }
        // write_to_buffer identifies the alternate slot by txid parity. Emit
        // the two buffers in physical page order so an odd current txid writes
        // page 1's image after page 0's image rather than overwriting slot 0.
        if meta_page_id(meta.txid()) == 0 {
            w.write_all(&previous)?;
            w.write_all(&current)?;
        } else {
            w.write_all(&current)?;
            w.write_all(&previous)?;
        }
        let meta_bytes = META_SLOT_COUNT as u64 * ps as u64;
        let data_len = size.saturating_sub(meta_bytes);
        if data_len > 0 {
            let data = self.state.read_range(meta_bytes, data_len as usize)?;
            w.write_all(&data)?;
        }
        Ok(())
    }

    /// Copy the snapshot to `path` (FR-036): rejects the source file and a
    /// symlink at the final destination component, writes a complete temp
    /// file, flushes it, preserves Unix source mode, and atomically replaces
    /// the destination. Partial failure removes the temp and preserves the
    /// prior destination.
    pub fn copy_file<P: AsRef<std::path::Path>>(&self, path: P) -> crate::Result<()> {
        self.state.check_open()?;
        let path = path.as_ref();
        let src = self.state.db.path();
        let same = std::fs::canonicalize(path)
            .ok()
            .zip(std::fs::canonicalize(&src).ok())
            .map(|(a, b)| a == b)
            .unwrap_or(false);
        if same || path == src {
            return Err(Error::Invalid);
        }
        // Follow symlinked parent directories, but reject a symlinked final
        // component (lstat on the destination itself).
        if let Ok(md) = std::fs::symlink_metadata(path) {
            if md.file_type().is_symlink() {
                return Err(Error::Invalid);
            }
        }
        let tmp = path.with_extension("bolttmp");
        let result = (|| -> crate::Result<()> {
            let mut f = std::fs::File::create(&tmp)?;
            self.write_to(&mut f)?;
            f.sync_all()?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&src)?.permissions().mode();
                f.set_permissions(std::fs::Permissions::from_mode(mode))?;
            }
            std::fs::rename(&tmp, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }

    /// Register a handler run after a successful commit.
    pub fn on_commit<F: FnOnce() + Send + 'tx>(&self, f: F) {
        self.state.commit_handlers.lock().push(Box::new(f));
    }

    /// Commit the transaction, making all changes durable atomically. Consumes
    /// the handle; live bucket/cursor handles become stale (`TxClosed`).
    pub fn commit(self) -> crate::Result<()> {
        self.state.commit()
    }
    /// Roll back the transaction, releasing its writer/reader resources.
    /// Returns [`crate::Error::TxClosed`] if the state was already closed.
    pub fn rollback(self) -> crate::Result<()> {
        self.state.rollback()
    }
}

/// Load a writable transaction state, acquiring the serialized writer lock.
fn load_writable<'tx>(db: Arc<RawDB>) -> crate::Result<RawTx<'tx>> {
    if db.read_only {
        return Err(Error::DatabaseReadOnly);
    }
    let guard = db.rwlock.clone().lock_arc();
    // Release pending pages no open reader can still reference (bbolt
    // beginRWTx). Done under the writer lock, before loading the snapshot.
    if let Some(fl) = &db.freelist {
        fl.lock().release_pending_pages();
    }
    let state = RawTx::load(db, true)?;
    *state.writer_guard.lock() = Some(guard);
    Ok(state)
}

/// Managed writable transaction: commit on `Ok`, rollback on `Err`.
pub(crate) fn update<F>(db: Arc<RawDB>, f: F) -> crate::Result<()>
where
    F: FnOnce(&Tx<'_>) -> crate::Result<()>,
{
    let state = Arc::new(load_writable(db)?);
    let tx = Tx::from_state(state.clone());
    match f(&tx) {
        Ok(()) => state.commit(),
        Err(e) => {
            let _ = state.rollback();
            Err(e)
        }
    }
}

/// Managed read-only transaction.
pub(crate) fn view<F>(db: Arc<RawDB>, f: F) -> crate::Result<()>
where
    F: FnOnce(&Tx<'_>) -> crate::Result<()>,
{
    let state = Arc::new(RawTx::load(db, false)?);
    let tx = Tx::from_state(state.clone());
    let r = f(&tx);
    let _ = state.rollback();
    r
}

/// Begin a manual read-only transaction.
pub(crate) fn begin<'tx>(db: Arc<RawDB>) -> crate::Result<Tx<'tx>> {
    Ok(Tx::from_state(Arc::new(RawTx::load(db, false)?)))
}

/// Begin a manual writable transaction.
pub(crate) fn begin_writable<'tx>(db: Arc<RawDB>) -> crate::Result<Tx<'tx>> {
    Ok(Tx::from_state(Arc::new(load_writable(db)?)))
}

/// Live per-transaction counters (internal). Snapshotted into the public
/// plain-integer [`TxStats`] (api-contract §7, T074).
///
/// `rebalance`/`rebalance_time_ns` stay zero: this engine rebalances implicitly
/// by re-spilling the ordered tree at commit (docs/arch.md); `split`/`spill`
/// carry the equivalent work counters.
#[derive(Debug, Default)]
pub(crate) struct TxCounters {
    page_count: AtomicI64,
    page_alloc: AtomicI64,
    cursor_count: AtomicI64,
    node_count: AtomicI64,
    node_deref: AtomicI64,
    split: AtomicI64,
    spill: AtomicI64,
    spill_time_ns: AtomicI64,
    write: AtomicI64,
    write_time_ns: AtomicI64,
}

impl TxCounters {
    fn snapshot(&self) -> TxStats {
        TxStats {
            page_count: self.page_count.load(Ordering::Relaxed),
            page_alloc: self.page_alloc.load(Ordering::Relaxed),
            cursor_count: self.cursor_count.load(Ordering::Relaxed),
            node_count: self.node_count.load(Ordering::Relaxed),
            node_deref: self.node_deref.load(Ordering::Relaxed),
            rebalance: 0,
            rebalance_time_ns: 0,
            split: self.split.load(Ordering::Relaxed),
            spill: self.spill.load(Ordering::Relaxed),
            spill_time_ns: self.spill_time_ns.load(Ordering::Relaxed),
            write: self.write.load(Ordering::Relaxed),
            write_time_ns: self.write_time_ns.load(Ordering::Relaxed),
        }
    }
}

/// A snapshot of one transaction's statistics (api-contract §7). Plain signed
/// integers; later commits never mutate a returned snapshot.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TxStats {
    /// Pages allocated by this transaction.
    pub page_count: i64,
    /// Bytes allocated by this transaction.
    pub page_alloc: i64,
    /// Cursors created.
    pub cursor_count: i64,
    /// Nodes materialized from pages.
    pub node_count: i64,
    /// Materialized nodes dropped.
    pub node_deref: i64,
    /// Node rebalances (implicit re-spill design: always 0).
    pub rebalance: i64,
    /// Nanoseconds spent rebalancing (always 0).
    pub rebalance_time_ns: i64,
    /// Leaf splits performed while spilling.
    pub split: i64,
    /// Nodes spilled to pages.
    pub spill: i64,
    /// Nanoseconds spent spilling.
    pub spill_time_ns: i64,
    /// Physical writes performed.
    pub write: i64,
    /// Nanoseconds spent writing.
    pub write_time_ns: i64,
}

impl TxStats {
    /// Signed difference `self - previous`; out-of-order snapshots may produce
    /// negative values (FR-038). No saturation.
    pub fn difference(&self, previous: &TxStats) -> TxStats {
        TxStats {
            page_count: self.page_count - previous.page_count,
            page_alloc: self.page_alloc - previous.page_alloc,
            cursor_count: self.cursor_count - previous.cursor_count,
            node_count: self.node_count - previous.node_count,
            node_deref: self.node_deref - previous.node_deref,
            rebalance: self.rebalance - previous.rebalance,
            rebalance_time_ns: self.rebalance_time_ns - previous.rebalance_time_ns,
            split: self.split - previous.split,
            spill: self.spill - previous.spill,
            spill_time_ns: self.spill_time_ns - previous.spill_time_ns,
            write: self.write - previous.write,
            write_time_ns: self.write_time_ns - previous.write_time_ns,
        }
    }

    /// Accumulate a closed transaction's snapshot into database totals.
    pub(crate) fn add(&mut self, other: &TxStats) {
        self.page_count += other.page_count;
        self.page_alloc += other.page_alloc;
        self.cursor_count += other.cursor_count;
        self.node_count += other.node_count;
        self.node_deref += other.node_deref;
        self.rebalance += other.rebalance;
        self.rebalance_time_ns += other.rebalance_time_ns;
        self.split += other.split;
        self.spill += other.spill;
        self.spill_time_ns += other.spill_time_ns;
        self.write += other.write;
        self.write_time_ns += other.write_time_ns;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tx_stats_difference_is_signed() {
        let a = TxStats {
            page_count: 5,
            write_time_ns: 100,
            ..Default::default()
        };
        let b = TxStats {
            page_count: 9,
            write_time_ns: 30,
            ..Default::default()
        };
        let d = a.difference(&b);
        assert_eq!(d.page_count, -4);
        assert_eq!(d.write_time_ns, 70);
        let mut acc = TxStats::default();
        acc.add(&a);
        acc.add(&b);
        assert_eq!(acc.page_count, 14);
    }
}
