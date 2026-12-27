//! Transaction layer: `Tx` handle, shared `RawTx`, and managed `update`/`view`.
//!
//! Transaction, bucket and cursor handles share an `Arc<RawTx>`. Committed
//! reads borrow the pinned mapping. Writable reads use an append-only arena.
//! Public views borrow the bucket or cursor that keeps this storage alive,
//! even if another handle closes the transaction. Only the manager may
//! finish a callback's transaction.

use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};

use bumpalo::Bump;

use crate::bucket::{Bucket, BucketStats};
use crate::common::bucket::{BUCKET_HEADER_SIZE, InBucket};
use crate::common::inode::Inode;
use crate::common::meta::{META_SLOT_COUNT, Meta};
use crate::common::page::{
    BRANCH_PAGE_ELEMENT_SIZE, BUCKET_LEAF_FLAG, LEAF_PAGE_ELEMENT_SIZE, MappedLeafElement,
    MappedPage, PAGE_HEADER_SIZE, PAGE_ID_OFFSET, checked_page_offset, put_u64,
};
use crate::common::types::{
    FIRST_DATA_PGID, INLINE_BUCKET_THRESHOLD_DIVISOR, SharedBytes, go_quote_bytes,
};
use crate::common::{PgId, TxId};
use crate::cursor::Cursor;
use crate::db::{MappingSnapshot, RawDB};
use crate::errors::Error;
use crate::logger::Level;
use crate::node::{DEFAULT_FILL_PERCENT, NodeArena, NodeData, NodeId, NodeSource, SpillSink};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EntryKind {
    Missing,
    Record,
    Bucket,
}

/// Heap staging buffer used for the write-flag re-open read path.
///
/// This is deliberately allocated as a `Vec<u8>` rather than a large aligned
/// stack local: Windows rejects oversized/aligned stack frames in test threads.
const WRITE_FLAG_BUFFER_LEN: usize = 65536;

fn stream_file_data<R, W>(
    mut reader: R,
    mut writer: W,
    offset: u64,
    data_len: usize,
    chunk_size: usize,
) -> crate::Result<()>
where
    R: std::io::Read + std::io::Seek,
    W: std::io::Write,
{
    reader.seek(std::io::SeekFrom::Start(offset))?;
    let mut buffer = vec![0u8; WRITE_FLAG_BUFFER_LEN];
    let mut remaining = data_len;
    while remaining > 0 {
        let want = remaining.min(chunk_size);
        let chunk = buffer.get_mut(..want).ok_or(Error::Invalid)?;
        reader.read_exact(chunk)?;
        writer.write_all(chunk)?;
        remaining -= want;
    }
    Ok(())
}

/// Lazy node cache for one bucket path, mirroring bbolt v1.4.0 `Bucket`
/// (`bucket.go`) caches with arena handles. `root_node` handles inline buckets,
/// whose page id is zero and therefore cannot use the page-id cache alone.
#[derive(Debug)]
pub(crate) struct RawBucket {
    /// Page id of the bucket's root page; zero means the bucket is stored
    /// inline in its parent leaf value.
    pub(crate) root: PgId,
    /// Optional arena handle to the materialized root node, used for inline
    /// buckets and fast root access without consulting `nodes`.
    pub(crate) root_node: Option<NodeId>,
    /// Page id to arena node handle cache for pages materialized in this
    /// transaction.
    pub(crate) nodes: HashMap<PgId, NodeId>,
    /// Persisted bucket sequence counter (`u64`), loaded from the bucket
    /// header and advanced by `next_sequence`.
    pub(crate) sequence: u64,
    /// Durable leaf-page bytes for a root-page-zero bucket (after `InBucket`).
    pub(crate) inline_page: Option<SharedBytes>,
    /// Whether staged in-memory mutations for this bucket need spilling or
    /// inline serialization at commit.
    pub(crate) dirty: bool,
    /// Transaction-local split/rebalance fill percentage; defaults to
    /// `DEFAULT_FILL_PERCENT` for every new or opened bucket and is clamped
    /// when thresholds are computed.
    pub(crate) fill_percent: f64,
}

impl Default for RawBucket {
    fn default() -> Self {
        Self {
            root: 0,
            root_node: None,
            nodes: HashMap::new(),
            sequence: 0,
            inline_page: None,
            dirty: false,
            fill_percent: DEFAULT_FILL_PERCENT,
        }
    }
}

/// Commit-time `SpillSink` adapter that allocates and writes pages through the
/// owning transaction while updating its metadata allocator/freelist state.
struct TxSpillSink<'a, 'tx> {
    /// Borrowed transaction state providing allocation, freelist, and page
    /// write operations.
    tx: &'a RawTx<'tx>,
    /// Mutable transaction metadata receiving allocated page ids and freelist
    /// updates during spill.
    meta: &'a mut Meta,
}

/// `NodeSource` adapter that materializes on-disk pages into the transaction
/// arena and caches their page-id-to-node handles for one bucket.
struct TxNodeSource<'a, 'tx> {
    /// Borrowed transaction state used to load and materialize pages.
    tx: &'a RawTx<'tx>,
    /// Mutable per-bucket cache mapping page ids to arena node handles.
    cache: &'a mut HashMap<PgId, NodeId>,
}

impl NodeSource for TxNodeSource<'_, '_> {
    fn materialize(
        &mut self,
        arena: &mut NodeArena,
        parent: NodeId,
        pgid: PgId,
    ) -> crate::Result<Option<NodeId>> {
        if let Some(&id) = self.cache.get(&pgid) {
            if arena.contains(id) {
                return Ok(Some(id));
            }
            self.cache.remove(&pgid);
        }
        Ok(Some(self.tx.materialize(
            arena,
            self.cache,
            pgid,
            Some(parent),
        )?))
    }

    fn evict(&mut self, pgid: PgId) {
        self.cache.remove(&pgid);
    }
}

impl<'a, 'tx> SpillSink for TxSpillSink<'a, 'tx> {
    fn allocate(&mut self, count: usize) -> crate::Result<PgId> {
        self.tx.alloc(self.meta, count)
    }

    fn split(&mut self) {
        self.tx.stats.split.fetch_add(1, Ordering::Relaxed);
    }

    fn rebalanced(&mut self) {
        self.tx.stats.rebalance.fetch_add(1, Ordering::Relaxed);
    }

    fn write(&mut self, pgid: PgId, data: &NodeData) -> crate::Result<()> {
        self.tx.write_node_timed(pgid, data)
    }

    fn free(&mut self, pgid: PgId) -> crate::Result<()> {
        let Some(fl) = self.tx.db.freelist.get() else {
            return Ok(());
        };
        let overflow = self.tx.page_overflow(pgid)?;
        let txid = self.meta.txid();
        fl.lock().free(txid, pgid, overflow)
    }
}

/// Shared transaction state, borrowed for `'tx` by the managed closure.
/// Mirrors bbolt v1.4.0 `Tx` (`tx.go`) state with Rust arena, mapping snapshot,
/// and mutex ownership.
pub struct RawTx<'tx> {
    /// Shared database state owning the file, mapping snapshot, locks, and
    /// freelist used by this transaction.
    db: Arc<RawDB>,
    /// Whether this transaction may mutate data; read transactions hold only
    /// an immutable snapshot.
    writable: bool,
    /// Transaction-local metadata copy guarded by a mutex; holds txid, root
    /// bucket, freelist id, and high-water page id until commit publication.
    meta: Mutex<Meta>,
    /// Mutex guarding the append-only bump arena that owns keys and values
    /// returned for the transaction lifetime `'tx`.
    pub(crate) byte_arena: parking_lot::Mutex<Bump>,
    /// Live node arena. All arena mutation is serialized by `trees`.
    pub(crate) node_arena: parking_lot::Mutex<NodeArena>,
    /// Internal transaction-state lock order is `trees -> node_arena`.
    /// `trees` owns bucket namespace metadata; `node_arena` owns live nodes.
    pub(crate) trees: parking_lot::Mutex<HashMap<Vec<Vec<u8>>, RawBucket>>,
    /// Atomic closed flag set on commit/rollback/drop; further operations
    /// return `TxClosed`.
    closed: AtomicBool,
    /// Manager owns completion authority, including through cloned handles.
    managed: bool,
    /// Raw transaction-local re-open flag used by [`Tx::write_to`] when
    /// non-zero (reference `Tx.WriteFlag`).
    write_flag: AtomicI32,
    /// Holds the serialized writer mutex guard for writable transactions and
    /// `None` for readers; clearing it in `close` releases writer ownership.
    writer_guard: Mutex<Option<parking_lot::ArcMutexGuard<parking_lot::RawMutex, ()>>>,
    /// Callbacks registered through `on_commit`, guarded by a mutex and
    /// drained after a successful commit.
    commit_handlers: Mutex<Vec<Box<dyn FnOnce() + Send + 'tx>>>,
    /// Read-tx freelist pin (bbolt `AddReadonlyTXID`); removed when the last handle drops.
    pin: Option<TxId>,
    /// Immutable mapping generation captured at begin (FR-033/FR-043).
    pub(crate) mapping_snapshot: Option<MappingSnapshot>,
    /// Live per-tx counters, snapshotted by `Tx::stats` (T074).
    stats: TxCounters,
}

impl<'tx> Drop for RawTx<'tx> {
    fn drop(&mut self) {
        // FR-039: dropping the last handle of an unclosed tx rolls it back
        // (releases the writer lock and the reader pin; discards live nodes).
        if !self.closed.load(Ordering::Acquire) {
            let _ = self.rollback();
        }
        // Views borrow a bucket/cursor, which retains this owner even if a
        // different handle closed the transaction. Only now may pages be reused.
        if let Some(tid) = self.pin {
            self.db.end_read(tid);
        }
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
        let hdr = self.read_range(checked_page_offset(pgid, ps)?, ps)?;
        Ok(crate::common::page::PageHeader::from_bytes(&hdr)?.overflow())
    }

    pub(crate) fn load_node(&self, pgid: PgId) -> crate::Result<NodeData> {
        self.db.load_node_from(self.mapping_snapshot.as_ref(), pgid)
    }
}

/// One consistency-check finding returned by [`Tx::check`]: an optional page
/// id and the reference-equal diagnostic message.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct CheckError {
    /// Page id associated with the finding when known.
    pub page_id: Option<u64>,
    /// Diagnostic message; byte-equal to the pinned Go `Tx.Check` output.
    pub message: String,
}

impl std::fmt::Display for CheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Options for [`Tx::check`]: optional starting page id and key/value renderers
/// used in diagnostic messages. The default uses [`hex_kv_stringer`] for both
/// renderers and checks the whole database from the root.
#[derive(Debug, Clone, Copy)]
pub struct CheckOptions {
    /// Optional page id at which to start checking instead of the whole tree.
    pub page_id: Option<u64>,
    /// Renderer used for keys in diagnostic messages.
    pub key_to_string: fn(&[u8]) -> String,
    /// Renderer used for values in diagnostic messages.
    pub value_to_string: fn(&[u8]) -> String,
}

impl Default for CheckOptions {
    fn default() -> Self {
        Self {
            page_id: None,
            key_to_string: hex_kv_stringer(),
            value_to_string: hex_kv_stringer(),
        }
    }
}

/// Default hexadecimal key/value renderer used by [`CheckOptions::default`].
pub fn hex_kv_stringer() -> fn(&[u8]) -> String {
    hex_encode
}

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(output, "{byte:02x}");
    }
    output
}

/// Information about one database page returned by [`Tx::page`]: stable page
/// id, classification (`"free"`, `"meta"`, `"leaf"`, `"branch"`, or
/// `"freelist"`), element count, and overflow page count.
#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub struct PageInfo {
    /// Page id within the database file.
    pub id: u64,
    /// Page classification: `"free"` for freed pages, otherwise the page
    /// header type name.
    pub r#type: String,
    /// Page header element count (leaf/branch elements or freelist count).
    pub count: usize,
    /// Number of additional contiguous overflow pages following this page.
    pub overflow_count: u32,
}

/// A handle to a read-only or read-write transaction on the database.
/// Read-only transactions may retrieve values and create cursors; read-write
/// transactions may also create/remove buckets and keys. Call [`Tx::commit`]
/// or [`Tx::rollback`] when done: pages cannot be reclaimed while readers hold
/// them, so a long-running read transaction can make the database grow
/// quickly. This contract corresponds to bbolt v1.4.0 `Tx` (`tx.go`).
#[derive(Clone)]
pub struct Tx<'tx> {
    /// Shared transaction state; `Arc` keeps the transaction, arena, and
    /// mapping snapshot alive while handles or bucket/cursor values exist.
    state: Arc<RawTx<'tx>>,
    /// Binds transaction handles and returned views to the arena lifetime
    /// `'tx`.
    _lt: PhantomData<&'tx ()>,
}

impl<'tx> RawTx<'tx> {
    pub(crate) fn load(db: Arc<RawDB>, writable: bool) -> crate::Result<Self> {
        let log_db = db.clone();
        if log_db.logging_enabled(Level::Debug) {
            log_db.log(
                Level::Debug,
                format_args!("Starting a new transaction [writable: {writable}]"),
            );
        }
        let result = (|| -> crate::Result<Self> {
            db.check_open()?;
            let byte_arena = Bump::new();
            let stats = TxCounters::default();
            let (mapping_snapshot, meta, pin) = if writable {
                let (snapshot, mut meta) = db.begin_mapping_meta()?;
                meta.inc_txid();
                (snapshot, meta, None)
            } else {
                db.begin_read()?
            };
            db.tx_opened(writable).inspect_err(|_| {
                if let Some(tid) = pin {
                    db.end_read(tid);
                }
            })?;
            // FR-033 lazy begin: only the root namespace is registered and its
            // root page materialized (O(1) page reads); top-level bucket
            // headers resolve on demand through `ensure_tree`. Materializing
            // the root page keeps corrupt-root rejection at begin (FR-002).
            let mut trees = HashMap::new();
            trees.insert(
                Vec::new(),
                RawBucket {
                    root: meta.root_bucket().root_page(),
                    ..RawBucket::default()
                },
            );
            let state = Self {
                db: db.clone(),
                writable,
                meta: Mutex::new(meta),
                byte_arena: parking_lot::Mutex::new(byte_arena),
                node_arena: NodeArena::new().into(),
                trees: parking_lot::Mutex::new(trees),
                closed: AtomicBool::new(false),
                managed: false,
                write_flag: AtomicI32::new(0),
                writer_guard: Mutex::new(None),
                commit_handlers: Mutex::new(Vec::new()),
                pin,
                mapping_snapshot: Some(mapping_snapshot),
                stats,
            };
            let root_materialized = {
                let mut trees = state.trees.lock();
                let mut arena = state.node_arena.lock();
                state.ensure_tree(&mut arena, &mut trees, &[])
            };
            root_materialized?;
            Ok(state)
        })();
        match &result {
            Ok(_) => {
                if log_db.logging_enabled(Level::Debug) {
                    log_db.log(
                        Level::Debug,
                        format_args!(
                            "Starting a new transaction [writable: {writable}] successfully"
                        ),
                    );
                }
            }
            Err(error) => {
                if log_db.logging_enabled(Level::Error) {
                    log_db.log(
                        Level::Error,
                        format_args!(
                            "Starting a new transaction [writable: {writable}] failed: {error}"
                        ),
                    );
                }
            }
        }
        result
    }

    /// Idempotent close: merge stats, account, release the writer lock.
    fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        self.db.merge_tx_stats(&self.stats.snapshot());
        self.db.tx_closed(self.writable);
        #[cfg(test)]
        if self.writable {
            crate::testing::timing::writer(None);
        }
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

    fn log_bucket_start(&self, action: &str, key: &[u8]) {
        if self.db.logging_enabled(Level::Debug) {
            let quoted = go_quote_bytes(key);
            self.db.log(Level::Debug, format_args!("{action} {quoted}"));
        }
    }

    fn log_bucket_result<T>(&self, action: &str, key: &[u8], result: &crate::Result<T>) {
        match result {
            Ok(_) => {
                if self.db.logging_enabled(Level::Debug) {
                    let quoted = go_quote_bytes(key);
                    self.db
                        .log(Level::Debug, format_args!("{action} {quoted} successfully"));
                }
            }
            Err(error) => {
                if self.db.logging_enabled(Level::Error) {
                    let quoted = go_quote_bytes(key);
                    self.db.log(
                        Level::Error,
                        format_args!("{action} {quoted} failed: {error}"),
                    );
                }
            }
        }
    }

    pub(crate) fn create_bucket(&self, path: &[Vec<u8>]) -> crate::Result<()> {
        let key = path.last().map(Vec::as_slice).unwrap_or(&[]);
        self.log_bucket_start("Creating bucket", key);
        let result = self.create_bucket_inner(path);
        self.log_bucket_result("Creating bucket", key, &result);
        result
    }

    pub(crate) fn create_bucket_if_not_exists(&self, path: &[Vec<u8>]) -> crate::Result<()> {
        let key = path.last().map(Vec::as_slice).unwrap_or(&[]);
        let action = "Creating bucket if not exist";
        self.log_bucket_start(action, key);
        let result = (|| -> crate::Result<()> {
            self.check_open()?;
            if !self.writable {
                return Err(Error::TxNotWritable);
            }
            if self.bucket_exists(path) {
                return Ok(());
            }
            self.create_bucket_inner(path)
        })();
        self.log_bucket_result(action, key, &result);
        result
    }

    fn create_bucket_inner(&self, path: &[Vec<u8>]) -> crate::Result<()> {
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
        if trees
            .insert(
                path.to_vec(),
                RawBucket {
                    dirty: true,
                    ..RawBucket::default()
                },
            )
            .is_some()
        {
            return Err(Error::BucketExists);
        }
        if let Some(tree) = trees.get_mut(parent) {
            tree.dirty = true;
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
        let key = path.last().map(Vec::as_slice).unwrap_or(&[]);
        self.log_bucket_start("Deleting bucket", key);
        let result = self.delete_bucket_inner(path);
        self.log_bucket_result("Deleting bucket", key, &result);
        result
    }

    fn delete_bucket_inner(&self, path: &[Vec<u8>]) -> crate::Result<()> {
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
        let path = parent
            .iter()
            .cloned()
            .chain(std::iter::once(name.clone()))
            .collect::<Vec<_>>();
        // Lock order: trees -> node_arena.
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let parent_root = self.ensure_tree(&mut arena, &mut trees, parent)?;
        let parent_tree = trees.get_mut(parent).ok_or(Error::BucketNotFound)?;
        let (removed_root, root_node) = {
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
            parent_tree.dirty = true;
            (removed, trees.get(&path).and_then(|tree| tree.root_node))
        };
        let txid = self.meta.lock().txid();
        // Nested headers in the mapping predate moves and deletions. Resolve
        // persisted child roots through the live transaction before disk.
        let roots: HashMap<_, _> = trees
            .iter()
            .filter(|(key, tree)| key.starts_with(&path) && tree.root >= FIRST_DATA_PGID)
            .filter_map(|(_, tree)| Some((tree.root, tree.root_node?)))
            .collect();
        self.free_bucket_tree(&arena, root_node, removed_root, txid, &roots)?;
        trees.retain(|cached_path, _| !cached_path.starts_with(&path));
        Ok(())
    }

    pub(crate) fn put(&self, path: &[Vec<u8>], key: &[u8], value: &[u8]) -> crate::Result<()> {
        self.log_bucket_start("Putting key", key);
        let result = self.put_inner(path, key, value);
        self.log_bucket_result("Putting key", key, &result);
        result
    }

    fn put_inner(&self, path: &[Vec<u8>], key: &[u8], value: &[u8]) -> crate::Result<()> {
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
            tree.dirty = true;
        }
        Ok(())
    }

    pub(crate) fn delete(&self, path: &[Vec<u8>], key: &[u8]) -> crate::Result<()> {
        self.log_bucket_start("Deleting key", key);
        let result = self.delete_inner(path, key);
        self.log_bucket_result("Deleting key", key, &result);
        result
    }

    fn delete_inner(&self, path: &[Vec<u8>], key: &[u8]) -> crate::Result<()> {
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
            tree.dirty = true;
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
    pub(crate) fn mapped_bucket_page(&self, path: &[Vec<u8>]) -> Option<MappedPage<'tx>> {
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
                let index = page.leaf_lower_bound(key).ok()?;
                if index >= count {
                    return None;
                }
                let entry = page.leaf_element(index).ok()?;
                return (entry.key().ok()? == key).then_some(entry);
            }
            if count == 0 {
                return None;
            }
            let mut index = page.branch_lower_bound(key).ok()?;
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
        if !path.is_empty()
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
                tree.inline_page = Some(SharedBytes::from(header_value));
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
        let exact = node
            .inodes
            .get(index)
            .is_some_and(|inode| inode.key().as_slice() == name);
        if !exact {
            index = index.saturating_sub(1);
        }
        let index = index.min(node.inodes.len().saturating_sub(1));
        let child_pgid = node.inodes.get(index).ok_or(Error::Invalid)?.pgid();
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
            if arena.contains(id) {
                self.stats.node_deref.fetch_add(1, Ordering::Relaxed);
                return Ok(id);
            }
            cache.remove(&pgid);
        }
        let data = self.load_node(pgid)?;
        let key = parent
            .and_then(|parent_id| {
                arena.node(parent_id).and_then(|parent_node| {
                    parent_node
                        .inodes
                        .iter()
                        .find(|inode| inode.pgid() == pgid)
                        .map(|inode| inode.key().clone())
                })
            })
            .unwrap_or_else(|| {
                data.inodes
                    .first()
                    .map(|entry| entry.key().clone())
                    .unwrap_or_default()
            });
        let id = arena.alloc(data.is_leaf, data.pgid, key, parent);
        if let Some(node) = arena.node_mut(id) {
            node.inodes = data.inodes;
        }
        if let Some(parent) = parent {
            if let Some(parent_node) = arena.node_mut(parent) {
                if !parent_node.children.contains(&id) {
                    parent_node.children.push(id);
                }
            }
        }
        cache.insert(pgid, id);
        self.stats.node_count.fetch_add(1, Ordering::Relaxed);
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
            let exact = node
                .inodes
                .get(index)
                .is_some_and(|inode| inode.key().as_slice() == key);
            if !exact {
                index = index.saturating_sub(1);
            }
            let index = index.min(node.inodes.len().saturating_sub(1));
            let child_pgid = node.inodes.get(index).ok_or(Error::Invalid)?.pgid();
            let parent = current;
            current = self.materialize(arena, cache, child_pgid, Some(parent))?;
        }
    }

    pub(crate) fn fill_percent(&self, path: &[Vec<u8>]) -> f64 {
        if self.check_open().is_err() {
            return DEFAULT_FILL_PERCENT;
        }
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        if self.ensure_tree(&mut arena, &mut trees, path).is_err() {
            return DEFAULT_FILL_PERCENT;
        }
        trees
            .get(path)
            .map(|tree| tree.fill_percent)
            .unwrap_or(DEFAULT_FILL_PERCENT)
    }

    pub(crate) fn set_fill_percent(&self, path: &[Vec<u8>], value: f64) {
        if self.check_open().is_err() || !self.writable {
            return;
        }
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        if self.ensure_tree(&mut arena, &mut trees, path).is_err() {
            return;
        }
        if let Some(tree) = trees.get_mut(path) {
            tree.fill_percent = value;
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
        let tree = trees.get_mut(path).ok_or(Error::BucketNotFound)?;
        tree.sequence = v;
        tree.dirty = true;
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
        tree.dirty = true;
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

    pub(crate) fn bucket_stats(&self, path: &[Vec<u8>]) -> crate::Result<BucketStats> {
        self.check_open()?;
        if !self.writable {
            return self.mapped_bucket_stats(path);
        }
        let (dirty, fill_percent, was_inline) = {
            let mut trees = self.trees.lock();
            let mut arena = self.node_arena.lock();
            self.ensure_tree(&mut arena, &mut trees, path)?;
            let tree = trees.get(path);
            (
                tree.map(|tree| tree.dirty).unwrap_or(false),
                tree.map(|tree| tree.fill_percent)
                    .unwrap_or(DEFAULT_FILL_PERCENT),
                tree.is_some_and(|tree| tree.root == 0 && tree.inline_page.is_some()),
            )
        };
        if !dirty {
            return self.mapped_bucket_stats(path);
        }

        // A writable transaction with staged edits keeps the live-node
        // accounting so staged changes are visible before commit.
        let bucket_payload = self.bucket_inodes(path)?;
        let mut stats =
            Self::local_bucket_stats(&bucket_payload, self.db.page_size(), fill_percent);
        // Account the staged leaf, not the bytes of the pre-edit snapshot.
        // Convert before adding children so their page counts survive.
        if was_inline && Self::inlineable_bucket(&bucket_payload, self.db.page_size()) {
            stats.inline_bucket_n = 1;
            stats.inline_bucket_inuse = stats.leaf_inuse;
            stats.leaf_page_n = 0;
            stats.leaf_overflow_n = 0;
            stats.leaf_alloc = 0;
            stats.leaf_inuse = 0;
        }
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
        Ok(stats)
    }

    /// Resolve a bucket path to its committed page or inline page and walk the
    /// file pages exactly like bbolt `Bucket.Stats` / `Bucket.forEachPage`.
    fn mapped_bucket_stats(&self, path: &[Vec<u8>]) -> crate::Result<BucketStats> {
        if path.is_empty() {
            let root_pgid = self.meta.lock().root_bucket().root_page();
            let page = self.mapped_page(root_pgid)?;
            return self.mapped_stats_for_page(page, false);
        }
        let (name, parent_path) = path.split_last().ok_or(Error::BucketNotFound)?;
        let parent_page = self
            .mapped_bucket_page(parent_path)
            .ok_or(Error::BucketNotFound)?;
        let element = self
            .mapped_find(parent_page, name)
            .ok_or(Error::BucketNotFound)?;
        if !element.is_bucket() {
            return Err(Error::IncompatibleValue);
        }
        let value = element.value()?;
        let header = InBucket::from_value(value)?;
        if header.root_page() != 0 {
            let page = self.mapped_page(header.root_page())?;
            return self.mapped_stats_for_page(page, false);
        }
        let inline_bytes = value.get(BUCKET_HEADER_SIZE..).ok_or(Error::Invalid)?;
        if inline_bytes.is_empty() {
            return Ok(BucketStats {
                bucket_n: 1,
                depth: 1,
                inline_bucket_n: 1,
                ..Default::default()
            });
        }
        let page = MappedPage::from_node_bytes(inline_bytes, 0)?;
        self.mapped_stats_for_page(page, true)
    }

    fn mapped_stats_for_page(
        &self,
        page: MappedPage<'tx>,
        inline_bucket: bool,
    ) -> crate::Result<BucketStats> {
        let ps = self.db.page_size() as i64;
        let mut stats = BucketStats {
            bucket_n: 1,
            ..Default::default()
        };
        if inline_bucket {
            stats.inline_bucket_n = 1;
        }
        let mut child_aggregate = BucketStats::default();
        self.walk_mapped_stats_page(page, inline_bucket, 0, &mut stats, &mut child_aggregate)?;
        stats.depth += child_aggregate.depth;
        stats.add(child_aggregate);
        stats.branch_alloc = (stats.branch_page_n + stats.branch_overflow_n) * ps;
        stats.leaf_alloc = (stats.leaf_page_n + stats.leaf_overflow_n) * ps;
        Ok(stats)
    }

    fn walk_mapped_stats_page(
        &self,
        page: MappedPage<'tx>,
        inline_bucket: bool,
        depth: i64,
        stats: &mut BucketStats,
        child_aggregate: &mut BucketStats,
    ) -> crate::Result<()> {
        let header = page.header();
        let count = header.count() as usize;
        let overflow = header.overflow() as i64;
        if depth + 1 > stats.depth {
            stats.depth = depth + 1;
        }
        if header.is_leaf_page() {
            stats.key_n += count as i64;
            let used = if count == 0 {
                PAGE_HEADER_SIZE as i64
            } else {
                let last = page.leaf_element(count - 1)?;
                (PAGE_HEADER_SIZE
                    + LEAF_PAGE_ELEMENT_SIZE * (count - 1)
                    + last.pos as usize
                    + last.key()?.len()
                    + last.value()?.len()) as i64
            };
            if inline_bucket {
                stats.inline_bucket_inuse += used;
                return Ok(());
            }
            stats.leaf_page_n += 1;
            stats.leaf_overflow_n += overflow;
            stats.leaf_inuse += used;
            for index in 0..count {
                let element = page.leaf_element(index)?;
                if !element.is_bucket() {
                    continue;
                }
                let value = element.value()?;
                let header = InBucket::from_value(value)?;
                let child = if header.root_page() == 0 {
                    let inline_bytes = value.get(BUCKET_HEADER_SIZE..).ok_or(Error::Invalid)?;
                    if inline_bytes.is_empty() {
                        BucketStats {
                            bucket_n: 1,
                            depth: 1,
                            inline_bucket_n: 1,
                            ..Default::default()
                        }
                    } else {
                        let child_page = MappedPage::from_node_bytes(inline_bytes, 0)?;
                        self.mapped_stats_for_page(child_page, true)?
                    }
                } else {
                    let child_page = self.mapped_page(header.root_page())?;
                    self.mapped_stats_for_page(child_page, false)?
                };
                child_aggregate.add(child);
            }
        } else if header.is_branch_page() {
            stats.branch_page_n += 1;
            stats.branch_overflow_n += overflow;
            if count == 0 {
                return Err(Error::Invalid);
            }
            let last = page.branch_element(count - 1)?;
            stats.branch_inuse += (PAGE_HEADER_SIZE
                + BRANCH_PAGE_ELEMENT_SIZE * (count - 1)
                + last.pos() as usize
                + last.key_size() as usize) as i64;
            for index in 0..count {
                let child_pgid = page.branch_element(index)?.pgid();
                let child_page = self.mapped_page(child_pgid)?;
                self.walk_mapped_stats_page(child_page, false, depth + 1, stats, child_aggregate)?;
            }
        } else {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    /// Statistics for one live bucket level without nested subtrees.
    fn local_bucket_stats(
        inodes: &[Inode],
        ps: usize,
        fill_percent: f64,
    ) -> crate::bucket::BucketStats {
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
            let capacity = crate::node::branch_capacity(ps, fill_percent);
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

    pub(crate) fn check_meta(&self, override_meta: Option<&Meta>) -> Meta {
        override_meta.copied().unwrap_or_else(|| *self.meta.lock())
    }

    pub(crate) fn check_free_ids(&self, meta: &Meta) -> crate::Result<Vec<PgId>> {
        if let Some(freelist) = self.db.freelist.get() {
            return Ok(freelist.lock().copy_all());
        }
        self.load_free_ids(meta)
    }

    /// Read the persisted freelist page, falling back to the reachability scan
    /// bbolt uses when no synced freelist is available (T077).
    fn load_free_ids(&self, meta: &Meta) -> crate::Result<Vec<PgId>> {
        let page_size = self.db.page_size();
        let freelist_pgid = meta.freelist();
        if freelist_pgid >= FIRST_DATA_PGID
            && freelist_pgid != crate::common::types::PGID_NO_FREELIST
        {
            let offset = checked_page_offset(freelist_pgid, page_size)?;
            let header = self.read_range(offset, page_size)?;
            let overflow =
                crate::common::page::PageHeader::from_bytes(&header)?.overflow() as usize;
            let span = overflow
                .checked_add(1)
                .and_then(|pages| pages.checked_mul(page_size))
                .ok_or(Error::Invalid)?;
            let buffer = self.read_range(offset, span)?;
            if let Ok(ids) = crate::common::page::decode_freelist_page(&buffer, freelist_pgid) {
                return Ok(ids);
            }
        }
        self.db.scan_freepages(meta)
    }

    pub(crate) fn check_page_bytes(&self, pgid: PgId) -> crate::Result<Vec<u8>> {
        let page_size = self.db.page_size();
        let offset = checked_page_offset(pgid, page_size)?;
        let header = if self.writable {
            self.db.read_file_range(offset, PAGE_HEADER_SIZE)?
        } else {
            self.read_range(offset, PAGE_HEADER_SIZE)?
        };
        let overflow = crate::common::page::PageHeader::from_bytes(&header)?.overflow() as usize;
        let span = overflow
            .checked_add(1)
            .and_then(|pages| pages.checked_mul(page_size))
            .ok_or(Error::Invalid)?;
        if self.writable {
            self.db.read_file_range(offset, span)
        } else {
            self.read_range(offset, span)
        }
    }

    pub(crate) fn check_with_options(
        &self,
        options: CheckOptions,
        override_meta: Option<&Meta>,
    ) -> Vec<CheckError> {
        // bbolt `Tx.check` loads the freelist for a read-only database opened
        // without preloading (`loadFreelist`), so post-check `Tx.Page` and
        // `DB.Stats` observe the same freelist state as the reference.
        let meta = self.check_meta(override_meta);
        if self.db.freelist.get().is_none() {
            if let Ok(ids) = self.load_free_ids(&meta) {
                let mut freelist = crate::freelist::Freelist::new(self.db.freelist_type);
                freelist.init(ids);
                let _ = self.db.freelist.set(Arc::new(Mutex::new(freelist)));
            }
        }
        crate::check::run(self, options, override_meta)
    }

    pub(crate) fn page_info(&self, id: u64) -> crate::Result<Option<PageInfo>> {
        self.check_open()?;
        let high_water = self.meta.lock().pgid();
        if id >= high_water {
            return Ok(None);
        }
        let Some(freelist) = self.db.freelist.get() else {
            return Err(Error::FreePagesNotLoaded);
        };
        let page_size = self.db.page_size();
        let offset = checked_page_offset(id, page_size)?;
        let header_bytes = self.read_range(offset, crate::common::page::PAGE_HEADER_SIZE)?;
        let header = crate::common::page::PageHeader::from_bytes(&header_bytes)?;
        let is_free = freelist.lock().freed(id);
        Ok(Some(PageInfo {
            id,
            r#type: if is_free {
                "free".to_owned()
            } else {
                header.type_label()
            },
            count: header.count() as usize,
            overflow_count: header.overflow(),
        }))
    }

    pub(crate) fn root_page(&self, path: &[Vec<u8>]) -> u64 {
        if self.check_open().is_err() {
            return 0;
        }
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        if self.ensure_tree(&mut arena, &mut trees, path).is_err() {
            return 0;
        }
        trees.get(path).map(|tree| tree.root).unwrap_or(0)
    }

    pub(crate) fn move_bucket_checked(
        source_state: &Arc<Self>,
        child: &[u8],
        source: &[Vec<u8>],
        dest_state: &Arc<Self>,
        dest: &[Vec<u8>],
    ) -> crate::Result<()> {
        let action = "Moving bucket";
        source_state.log_bucket_start(action, child);
        let result = (|| -> crate::Result<()> {
            if source_state.check_open().is_err() || dest_state.check_open().is_err() {
                return Err(Error::TxClosed);
            }
            if !source_state.is_writable() || !dest_state.is_writable() {
                return Err(Error::TxNotWritable);
            }
            if !Arc::ptr_eq(source_state, dest_state) {
                if source_state.db.logging_enabled(Level::Error) {
                    source_state.db.log(
                        Level::Error,
                        format_args!(
                            "The source and target buckets are not in the same db file, source bucket in {} and target bucket in {}",
                            source_state.db.path().display(),
                            dest_state.db.path().display()
                        ),
                    );
                }
                return Err(Error::DifferentDB);
            }
            source_state.move_bucket(child, source, dest)
        })();
        source_state.log_bucket_result(action, child, &result);
        result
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
            EntryKind::Record => {
                if self.db.logging_enabled(Level::Error) {
                    self.db.log(
                        Level::Error,
                        format_args!(
                            "An incompatible key {} exists in the source bucket",
                            String::from_utf8_lossy(child)
                        ),
                    );
                }
                return Err(Error::IncompatibleValue);
            }
            EntryKind::Bucket => {}
        }
        let source_child = source
            .iter()
            .cloned()
            .chain(std::iter::once(child.to_vec()))
            .collect::<Vec<_>>();
        if source == dest || dest.starts_with(&source_child) {
            if self.db.logging_enabled(Level::Error) {
                self.db.log(
                    Level::Error,
                    format_args!(
                        "The source bucket ({:p}) and the target bucket ({:p}) are the same bucket",
                        self as *const RawTx<'_>, self as *const RawTx<'_>
                    ),
                );
            }
            return Err(Error::SameBuckets);
        }
        match self.key_kind(dest, child)? {
            EntryKind::Record => {
                if self.db.logging_enabled(Level::Error) {
                    self.db.log(
                        Level::Error,
                        format_args!(
                            "An incompatible key {} exists in the target bucket",
                            String::from_utf8_lossy(child)
                        ),
                    );
                }
                return Err(Error::IncompatibleValue);
            }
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
            source_tree.dirty = true;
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
            dest_tree.dirty = true;
        }
        let dest_child = dest
            .iter()
            .cloned()
            .chain(std::iter::once(child.to_vec()))
            .collect::<Vec<_>>();
        let moved_header = InBucket::from_value(moved.value())?;
        let mut moved_trees = HashMap::new();
        for (path, tree) in trees.drain() {
            if path.starts_with(&source_child) {
                let suffix = path
                    .get(source_child.len()..)
                    .ok_or(Error::BucketNotFound)?;
                moved_trees.insert(
                    dest_child
                        .iter()
                        .cloned()
                        .chain(suffix.iter().cloned())
                        .collect::<Vec<_>>(),
                    tree,
                );
            } else {
                moved_trees.insert(path, tree);
            }
        }
        moved_trees.entry(dest_child).or_insert_with(|| {
            let inline_page = (moved_header.root_page() == 0)
                .then(|| SharedBytes::copy_from_slice(moved.value()));
            RawBucket {
                root: moved_header.root_page(),
                sequence: moved_header.in_sequence(),
                inline_page,
                ..RawBucket::default()
            }
        });
        *trees = moved_trees;
        Ok(())
    }

    fn free_bucket_tree(
        &self,
        arena: &NodeArena,
        root_node: Option<NodeId>,
        root_pgid: PgId,
        txid: TxId,
        roots: &HashMap<PgId, NodeId>,
    ) -> crate::Result<()> {
        if let Some(root_node) = root_node {
            let mut visited = HashSet::new();
            self.free_live_node_pages(arena, root_node, txid, &mut visited, roots)
        } else {
            self.free_on_disk_tree(arena, txid, root_pgid, roots)
        }
    }

    fn free_live_node_pages(
        &self,
        arena: &NodeArena,
        id: NodeId,
        txid: TxId,
        visited: &mut HashSet<NodeId>,
        roots: &HashMap<PgId, NodeId>,
    ) -> crate::Result<()> {
        if !visited.insert(id) {
            return Ok(());
        }
        let Some(node) = arena.node(id) else {
            return Ok(());
        };
        if node.pgid >= FIRST_DATA_PGID {
            if let Some(fl) = self.db.freelist.get() {
                let overflow = self.page_overflow(node.pgid)?;
                fl.lock().free(txid, node.pgid, overflow)?;
            }
        }
        if node.is_leaf {
            for inode in &node.inodes {
                if inode.flags() & BUCKET_LEAF_FLAG != 0 {
                    let header = InBucket::from_value(inode.value())?;
                    if header.root_page() >= FIRST_DATA_PGID {
                        self.free_on_disk_tree(arena, txid, header.root_page(), roots)?;
                    }
                }
            }
            return Ok(());
        }
        for inode in &node.inodes {
            let materialized = node.children.iter().copied().find(|child| {
                arena
                    .node(*child)
                    .is_some_and(|child_node| child_node.key.as_slice() == inode.key())
            });
            if let Some(child) = materialized {
                self.free_live_node_pages(arena, child, txid, visited, roots)?;
            } else if inode.pgid() >= FIRST_DATA_PGID {
                self.free_on_disk_tree(arena, txid, inode.pgid(), roots)?;
            }
        }
        Ok(())
    }

    fn free_on_disk_tree(
        &self,
        arena: &NodeArena,
        txid: TxId,
        pgid: PgId,
        roots: &HashMap<PgId, NodeId>,
    ) -> crate::Result<()> {
        if pgid < FIRST_DATA_PGID || pgid == crate::common::types::PGID_NO_FREELIST {
            return Ok(());
        }
        if let Some(&id) = roots.get(&pgid) {
            return self.free_live_node_pages(arena, id, txid, &mut HashSet::new(), roots);
        }
        let snapshot = self.mapping_snapshot.as_ref();
        let node = self.db.load_node_from(snapshot, pgid)?;
        let ps = self.db.page_size();
        let overflow = {
            let header = self.db.read_range_from(snapshot, pgid * ps as u64, ps)?;
            crate::common::page::PageHeader::from_bytes(&header)?.overflow()
        };
        if let Some(fl) = self.db.freelist.get() {
            fl.lock().free(txid, pgid, overflow)?;
        }
        if node.is_leaf {
            for inode in &node.inodes {
                if inode.flags() & BUCKET_LEAF_FLAG != 0 {
                    let header = InBucket::from_value(inode.value())?;
                    self.free_on_disk_tree(arena, txid, header.root_page(), roots)?;
                }
            }
        } else {
            for inode in &node.inodes {
                self.free_on_disk_tree(arena, txid, inode.pgid(), roots)?;
            }
        }
        Ok(())
    }

    /// Allocate `count` pages and account them in the tx stats (T074).
    fn alloc(&self, meta: &mut Meta, count: usize) -> crate::Result<PgId> {
        let pid = match self.db.alloc_pgid(meta, count) {
            Ok(pid) => pid,
            Err(error) => {
                self.db.log(
                    Level::Error,
                    format_args!(
                        "allocating failed, txid: {}, count: {}, error: {error}",
                        meta.txid(),
                        count
                    ),
                );
                return Err(error);
            }
        };
        self.stats
            .page_count
            .fetch_add(count as i64, Ordering::Relaxed);
        self.stats
            .page_alloc
            .fetch_add((count * self.db.page_size()) as i64, Ordering::Relaxed);
        Ok(pid)
    }

    /// Write one node, counting a spill and a timed physical write (T074).
    fn write_node_timed(&self, pgid: PgId, node: &NodeData) -> crate::Result<()> {
        #[cfg(any(test, debug_assertions))]
        let corrupted = (self.db.strict_mode.load(Ordering::Acquire)
            && std::env::var("BOLTDB_TEST_STRICT_CORRUPT").as_deref() == Ok("key_order")
            && node.is_leaf
            && node.inodes.len() >= 2
            && !self.db.strict_corrupt_fired.swap(true, Ordering::AcqRel))
        .then(|| {
            // INVARIANT(indexing): guarded by the `inodes.len() >= 2` condition
            // above; a debug-only strict-mode corruption hook.
            let mut copy = node.clone();
            let Some(inode) = copy.inodes.get_mut(1) else {
                return copy;
            };
            let mut key = inode.key().clone();
            if let Some(first) = key.first_mut() {
                *first = 0;
            }
            inode.set_key(key);
            copy
        });
        #[cfg(any(test, debug_assertions))]
        let node = corrupted.as_ref().unwrap_or(node);
        let t = std::time::Instant::now();
        self.db.write_node(pgid, node)?;
        self.stats.spill.fetch_add(1, Ordering::Relaxed);
        self.stats.write.fetch_add(1, Ordering::Relaxed);
        self.stats
            .write_time_ns
            .fetch_add(t.elapsed().as_nanos() as i64, Ordering::Relaxed);
        Ok(())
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
        let header_bytes = value.get_mut(..BUCKET_HEADER_SIZE).ok_or(Error::Invalid)?;
        header_bytes.copy_from_slice(&InBucket::new(0, sequence).to_value());
        let payload = value.get_mut(BUCKET_HEADER_SIZE..).ok_or(Error::Invalid)?;
        data.write_to_buffer(payload, 0, 0)?;
        Ok(value)
    }

    fn dirty_bucket_paths(&self) -> Vec<Vec<Vec<u8>>> {
        let trees = self.trees.lock();
        let mut paths = HashSet::new();
        for (path, tree) in trees.iter() {
            if !tree.dirty {
                continue;
            }
            // INVARIANT(indexing): `len` iterates 0..=path.len(), so every
            // `path[..len]` span is inside the slice.
            for len in 0..=path.len() {
                paths.insert(path.get(..len).unwrap_or_default().to_vec());
            }
        }
        let mut paths: Vec<_> = paths.into_iter().filter(|path| !path.is_empty()).collect();
        paths.sort_by_key(|path| std::cmp::Reverse(path.len()));
        paths
    }

    fn inlineable_bucket_live(&self, path: &[Vec<u8>]) -> crate::Result<Option<(Vec<Inode>, u64)>> {
        let page_size = self.db.page_size();
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let root = self.ensure_tree(&mut arena, &mut trees, path)?;
        let sequence = trees.get(path).map(|tree| tree.sequence).unwrap_or(0);
        let Some(node) = arena.node(root) else {
            return Ok(None);
        };
        if !node.is_leaf || !Self::inlineable_bucket(&node.inodes, page_size) {
            return Ok(None);
        }
        Ok(Some((node.inodes.clone(), sequence)))
    }

    fn update_bucket_header(
        &self,
        parent: &[Vec<u8>],
        name: &[u8],
        value: &[u8],
    ) -> crate::Result<()> {
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let parent_root = self.ensure_tree(&mut arena, &mut trees, parent)?;
        let parent_tree = trees.get_mut(parent).ok_or(Error::BucketNotFound)?;
        let leaf = self.leaf_for_key(&mut arena, &mut parent_tree.nodes, parent_root, name)?;
        if let Some(node) = arena.node_mut(leaf) {
            node.put(name, name, value, 0, BUCKET_LEAF_FLAG);
        }
        parent_tree.dirty = true;
        Ok(())
    }

    fn rebalance_bucket_live(&self, path: &[Vec<u8>], meta: &mut Meta) -> crate::Result<()> {
        let page_size = self.db.page_size();
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let root = self.ensure_tree(&mut arena, &mut trees, path)?;
        let fill_percent = trees
            .get(path)
            .map(|tree| tree.fill_percent)
            .unwrap_or(DEFAULT_FILL_PERCENT);
        let mut cache = trees
            .get_mut(path)
            .map(|tree| std::mem::take(&mut tree.nodes))
            .unwrap_or_default();
        let started = std::time::Instant::now();
        let result = {
            let mut source = TxNodeSource {
                tx: self,
                cache: &mut cache,
            };
            let mut sink = TxSpillSink { tx: self, meta };
            arena.rebalance_all(root, page_size, fill_percent, &mut source, &mut sink)
        };
        if result.is_ok() && self.stats.rebalance.load(Ordering::Relaxed) > 0 {
            self.stats
                .rebalance_time_ns
                .fetch_add(started.elapsed().as_nanos() as i64, Ordering::Relaxed);
        }
        drop(arena);
        if let Some(tree) = trees.get_mut(path) {
            tree.nodes = cache;
        }
        result
    }

    fn spill_bucket_live(&self, path: &[Vec<u8>], meta: &mut Meta) -> crate::Result<PgId> {
        let page_size = self.db.page_size();
        let mut trees = self.trees.lock();
        let mut arena = self.node_arena.lock();
        let root = self.ensure_tree(&mut arena, &mut trees, path)?;
        if arena.node(root).is_some_and(|node| node.pgid == 0) {
            if let Some(node) = arena.node_mut(root) {
                node.spilled = true;
            }
        }
        let fill_percent = trees
            .get(path)
            .map(|tree| tree.fill_percent)
            .unwrap_or(DEFAULT_FILL_PERCENT);
        let mut cache = trees
            .get_mut(path)
            .map(|tree| std::mem::take(&mut tree.nodes))
            .unwrap_or_default();
        let result = {
            let mut source = TxNodeSource {
                tx: self,
                cache: &mut cache,
            };
            let mut sink = TxSpillSink { tx: self, meta };
            arena.rebalance_all(root, page_size, fill_percent, &mut source, &mut sink)?;
            arena.spill(root, page_size, fill_percent, &mut source, &mut sink)
        };
        drop(arena);
        let result = result?;
        if let Some(tree) = trees.get_mut(path) {
            tree.nodes = cache;
            tree.root = result;
            tree.dirty = false;
        }
        Ok(result)
    }

    pub(crate) fn commit(&self) -> crate::Result<()> {
        self.check_open()?;
        let txid = self.meta.lock().txid();
        let log_db = self.db.clone();
        if log_db.logging_enabled(Level::Debug) {
            log_db.log(Level::Debug, format_args!("Committing transaction {txid}"));
        }
        if !self.writable {
            if log_db.logging_enabled(Level::Error) {
                log_db.log(
                    Level::Error,
                    format_args!("Committing transaction failed: {}", Error::TxNotWritable),
                );
            }
            return Err(Error::TxNotWritable);
        }
        match self.commit_write() {
            Ok((_need, _mapping)) => {
                self.close();
                for handler in self.commit_handlers.lock().drain(..) {
                    handler();
                }
                if log_db.logging_enabled(Level::Debug) {
                    log_db.log(
                        Level::Debug,
                        format_args!("Committing transaction {txid} successfully"),
                    );
                }
                Ok(())
            }
            Err(error) => {
                self.node_arena.lock().clear();
                self.trees.lock().clear();
                self.close();
                if log_db.logging_enabled(Level::Error) {
                    log_db.log(
                        Level::Error,
                        format_args!("Committing transaction failed: {error}"),
                    );
                }
                Err(error)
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
        let pre = self.db.freelist.get().map(|f| f.lock().snapshot());
        let r = self.write_committed(&mut meta, txid, old_root, old_fl);
        if r.is_err() {
            if let (Some(fl), Some(snap)) = (self.db.freelist.get(), pre) {
                let mut fl = fl.lock();
                fl.restore(snap);
                // Bucket deletions were staged before the spill snapshot.
                fl.rollback(txid);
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
        let original_pgid = meta.pgid();
        let spill_start = std::time::Instant::now();
        if old_fl >= FIRST_DATA_PGID && old_fl != crate::common::types::PGID_NO_FREELIST {
            let overflow = self.page_overflow(old_fl)?;
            if let Some(fl) = db.freelist.get() {
                fl.lock().free(txid, old_fl, overflow)?;
            }
        }
        let spill_result = (|| -> crate::Result<()> {
            for path in self.dirty_bucket_paths() {
                // bbolt evaluates every child of the database root too.
                self.rebalance_bucket_live(&path, meta)?;
                let inline = self.inlineable_bucket_live(&path)?;
                let (name, parent) = path.split_last().ok_or(Error::Invalid)?;
                if let Some((inodes, sequence)) = inline {
                    let root_node = self.trees.lock().get(&path).and_then(|tree| tree.root_node);
                    if let Some(root_node) = root_node {
                        let trees = self.trees.lock();
                        let arena = self.node_arena.lock();
                        let mut visited = HashSet::new();
                        self.free_live_node_pages(
                            &arena,
                            root_node,
                            txid,
                            &mut visited,
                            &HashMap::new(),
                        )?;
                        drop(arena);
                        drop(trees);
                    }
                    let value = Self::inline_bucket_value(&inodes, sequence)?;
                    self.update_bucket_header(parent, name, &value)?;
                    self.trees.lock().remove(&path);
                } else {
                    let pid = self.spill_bucket_live(&path, meta)?;
                    let sequence = self
                        .trees
                        .lock()
                        .get(&path)
                        .map(|tree| tree.sequence)
                        .unwrap_or(0);
                    let value = InBucket::new(pid, sequence).to_value();
                    self.update_bucket_header(parent, name, &value)?;
                }
            }
            let root_pgid = self.spill_bucket_live(&[], meta)?;
            meta.set_root_bucket(InBucket::new(root_pgid, 0));
            Ok(())
        })();
        if let Err(error) = spill_result {
            db.log(
                Level::Error,
                format_args!("spilling data onto dirty pages failed: {error}"),
            );
            return Err(error);
        }
        self.stats
            .spill_time_ns
            .fetch_add(spill_start.elapsed().as_nanos() as i64, Ordering::Relaxed);
        // Persist the freelist (COW). Pending pages are NOT released here:
        // release happens at the next writable begin, respecting open reader
        // pins (bbolt beginRWTx/ReleasePendingPages model, T069/T070).
        // With no_freelist_sync the page is skipped and the sentinel recorded;
        // reopen reconstructs the free set by scanning (T077).
        let freelist_result = (|| -> crate::Result<()> {
            if db.no_freelist_sync {
                meta.set_freelist(crate::common::types::PGID_NO_FREELIST);
            } else if let Some(fl_arc) = db.freelist.get() {
                let count = fl_arc.lock().estimated_write_page_size().div_ceil(ps);
                let fl_pgid = self.alloc(meta, count)?;
                let mut owned = crate::common::page::OwnedPage::new(count * ps);
                {
                    let fl = fl_arc.lock();
                    fl.write_to_buffer(owned.buf_mut(), fl_pgid, ps)?;
                }
                let t = std::time::Instant::now();
                db.write_bytes_at(checked_page_offset(fl_pgid, ps)?, owned.buf())?;
                self.stats.write.fetch_add(1, Ordering::Relaxed);
                self.stats
                    .write_time_ns
                    .fetch_add(t.elapsed().as_nanos() as i64, Ordering::Relaxed);
                meta.set_freelist(fl_pgid);
            }
            Ok(())
        })();
        if let Err(error) = freelist_result {
            db.log(
                Level::Error,
                format_args!("committing freelist failed: {error}"),
            );
            return Err(error);
        }
        if db.strict_mode.load(Ordering::Acquire) {
            let errors = self.check_with_options(CheckOptions::default(), Some(meta));
            if !errors.is_empty() {
                let joined = errors
                    .iter()
                    .map(|error| error.message.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                return Err(Error::CheckFailed(joined));
            }
        }
        let need =
            usize::try_from(checked_page_offset(meta.pgid(), ps)?).map_err(|_| Error::Invalid)?;
        let current_len = {
            let guard = db.current_mapping.read();
            guard
                .as_ref()
                .map(crate::db::MappingSnapshot::len)
                .unwrap_or(0)
        };
        // bbolt reserves one page beyond a rising high-water mark. An
        // interrupted spill can already have extended the file to exactly
        // `need`. Keep the logical snapshot and published data length unchanged.
        let capacity = if meta.pgid() > original_pgid {
            need.checked_add(ps).ok_or(Error::Invalid)?
        } else {
            need
        };
        let replacement = if current_len < capacity {
            match db.build_mapping(capacity) {
                Ok(mapping) => Some(mapping),
                Err(error) => {
                    db.log(
                        Level::Error,
                        format_args!(
                            "growing db size failed, pgid: {}, pagesize: {ps}, error: {error}",
                            meta.pgid()
                        ),
                    );
                    return Err(error);
                }
            }
        } else {
            None
        };
        if !db.no_sync_enabled() {
            if let Err(error) = db.sync_file() {
                db.log(Level::Error, format_args!("writing data failed: {error}"));
                return Err(error);
            }
        }
        // Metadata and mapping install share one begin boundary; failed meta
        // publication leaves the previous mapping installed (FR-043/FR-046).
        let t = std::time::Instant::now();
        if let Err(error) = db.publish_meta_with_mapping(replacement, meta) {
            db.log(Level::Error, format_args!("writeMeta failed: {error}"));
            return Err(error);
        }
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
            if let Some(fl) = self.db.freelist.get() {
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
    /// Raw re-open flag used by [`Tx::write_to`] and [`Tx::copy_file`]. Zero
    /// reads the pinned snapshot; a non-zero value re-opens the database path
    /// with the raw flag (reference `Tx.WriteFlag`).
    pub fn write_flag(&self) -> i32 {
        self.state.write_flag.load(Ordering::Acquire)
    }
    /// Set the raw re-open flag used by the next [`Tx::write_to`] or
    /// [`Tx::copy_file`] call.
    pub fn set_write_flag(&self, flag: i32) {
        self.state.write_flag.store(flag, Ordering::Release);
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
        let path = vec![name.to_vec()];
        self.state.create_bucket_if_not_exists(&path)?;
        Ok(Bucket::new(self.state.clone(), path))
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
        let src = source.map(|b| b.path().to_vec()).unwrap_or_default();
        let dst = dest.map(|b| b.path().to_vec()).unwrap_or_default();
        let src_state = source.map(Bucket::state).unwrap_or(&self.state);
        let dst_state = dest.map(Bucket::state).unwrap_or(&self.state);
        RawTx::move_bucket_checked(src_state, child, &src, dst_state, &dst)
    }

    /// Run consistency checks and return every finding in encounter order.
    /// Messages are byte-equal to the pinned Go `Tx.Check` output; the default
    /// [`CheckOptions`] checks the whole database from the root with hex
    /// key/value rendering.
    pub fn check(&self, options: CheckOptions) -> Vec<CheckError> {
        self.state.check_with_options(options, None)
    }

    /// Return page information for `id`: `Err(TxClosed)` when closed,
    /// `Ok(None)` when `id` is at or above the high-water mark,
    /// `Err(FreePagesNotLoaded)` when the database has no loaded freelist, and
    /// otherwise the classified page header.
    pub fn page(&self, id: u64) -> crate::Result<Option<PageInfo>> {
        self.state.page_info(id)
    }

    /// Return a recursive structural snapshot of the transaction root bucket;
    /// the root is named `"root"` and nested buckets appear in key order.
    pub fn inspect(&self) -> crate::bucket::BucketStructure {
        crate::bucket::Bucket::new(self.state.clone(), Vec::new()).inspect()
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
    /// txid-1), then the data pages. With reader pinning (T069) and a zero
    /// write flag the snapshot stays byte-stable even if later commits advance
    /// the file; a non-zero write flag re-opens the database path with that raw
    /// flag and streams the data pages from the descriptor.
    pub fn write_to<W: std::io::Write>(&self, mut w: W) -> crate::Result<()> {
        self.state.check_open()?;
        let size = self.size();
        let ps = self.state.db.page_size();
        let mut meta = *self.state.meta.lock();
        // bbolt exports the current snapshot in slot zero for either parity.
        // The physical page ID is outside the checksummed metadata body.
        let mut page = vec![0u8; ps];
        let current = meta.txid();
        for (slot, generation) in [(0, current), (1, current.saturating_sub(1))] {
            meta.set_txid(generation);
            // The snapshot may predate the current open options, especially
            // on a read-only reopen of a NoFreelistSync file.
            let synced = meta.freelist() != crate::common::types::PGID_NO_FREELIST;
            meta.write_to_buffer(&mut page, synced)?;
            put_u64(&mut page, PAGE_ID_OFFSET, slot)?;
            w.write_all(&page)?;
        }
        let meta_bytes = checked_page_offset(META_SLOT_COUNT as PgId, ps)?;
        let data_len = size.saturating_sub(meta_bytes) as usize;
        if data_len > 0 {
            let flag = self.write_flag();
            if flag == 0 {
                let snapshot = self
                    .state
                    .mapping_snapshot
                    .as_ref()
                    .ok_or(Error::InvalidMapping)?;
                let end = usize::try_from(size).map_err(|_| Error::InvalidMapping)?;
                for chunk in snapshot
                    .slice(meta_bytes as usize, end)?
                    .chunks(WRITE_FLAG_BUFFER_LEN)
                {
                    w.write_all(chunk)?;
                }
            } else {
                let chunk_size = ps.min(WRITE_FLAG_BUFFER_LEN);
                #[cfg(not(windows))]
                {
                    let mut file = self.state.db.open_file_for_read(flag)?;
                    stream_file_data(&mut file, &mut w, meta_bytes, data_len, chunk_size)?;
                }
                #[cfg(windows)]
                {
                    // Mandatory Windows locks reject reads from a freshly
                    // opened handle; invoke the opener, then stream through the
                    // database's already-locked handle.
                    let _reopened = self.state.db.open_file_for_read(flag)?;
                    let file = self
                        .state
                        .db
                        .file
                        .as_ref()
                        .ok_or(crate::Error::DatabaseNotOpen)?;
                    let mut guard = file.lock();
                    let locked = guard.as_mut().ok_or(crate::Error::DatabaseNotOpen)?;
                    stream_file_data(locked, &mut w, meta_bytes, data_len, chunk_size)?;
                }
            }
        }
        Ok(())
    }

    /// Deprecated alias of [`Tx::write_to`] retained for reference API
    /// compatibility; writes the same transaction snapshot bytes to `w`.
    #[deprecated(since = "0.0.1", note = "use `Tx::write_to` instead")]
    pub fn copy<W: std::io::Write>(&self, w: W) -> crate::Result<()> {
        self.write_to(w)
    }

    /// Copy the snapshot to `path` (FR-036): rejects the source file and a
    /// symlink at the final destination component, writes a complete temp
    /// file, flushes it, preserves Unix source mode, and atomically replaces
    /// the destination. Before publication, errors preserve the prior destination.
    /// On Unix, directory sync can fail after the new file becomes visible.
    /// As with database creation, use an application-controlled directory.
    pub fn copy_file<P: AsRef<std::path::Path>>(&self, path: P) -> crate::Result<()> {
        self.state.check_open()?;
        let path = path.as_ref();
        let src = self.state.db.path();
        let same = same_file::is_same_file(&src, path).unwrap_or(false)
            || std::fs::canonicalize(path)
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
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        self.write_to(tmp.as_file_mut())?;
        #[cfg(unix)]
        tmp.as_file()
            .set_permissions(std::fs::metadata(&src)?.permissions())?;
        tmp.as_file().sync_all()?;
        tmp.persist(path).map_err(|e| e.error)?;
        #[cfg(unix)]
        std::fs::File::open(parent)?.sync_all()?;
        Ok(())
    }

    /// Register a handler run after a successful commit.
    pub fn on_commit<F: FnOnce() + Send + 'tx>(&self, f: F) {
        self.state.commit_handlers.lock().push(Box::new(f));
    }

    /// Commit the transaction, making all changes durable atomically. Consumes
    /// the handle; live bucket/cursor handles become stale (`TxClosed`).
    pub fn commit(self) -> crate::Result<()> {
        self.state.check_open()?;
        if self.state.managed {
            return Err(Error::TxManaged);
        }
        self.state.commit()
    }
    /// Roll back the transaction, releasing its writer/reader resources.
    /// Returns [`crate::Error::TxClosed`] if the state was already closed.
    pub fn rollback(self) -> crate::Result<()> {
        self.state.check_open()?;
        if self.state.managed {
            return Err(Error::TxManaged);
        }
        self.state.rollback()
    }
}

/// Load a writable transaction state, acquiring the serialized writer lock.
fn load_writable<'tx>(db: Arc<RawDB>) -> crate::Result<RawTx<'tx>> {
    if db.read_only {
        return Err(Error::DatabaseReadOnly);
    }
    #[cfg(test)]
    let waiting = std::time::Instant::now();
    let guard = db.rwlock.clone().lock_arc();
    #[cfg(test)]
    let _held = crate::testing::timing::Held::acquired(waiting);
    // Release pending pages no open reader can still reference (bbolt
    // beginRWTx) while excluding a reader's snapshot-to-pin section. The
    // meta_lock write guard is held across release and transaction load and
    // dropped before the transaction is returned.
    let meta_guard = db.meta_lock.write();
    if let Some(fl) = db.freelist.get() {
        fl.lock().release_pending_pages();
    }
    let state = RawTx::load(db.clone(), true)?;
    drop(meta_guard);
    #[cfg(test)]
    crate::testing::timing::writer(Some(_held));
    *state.writer_guard.lock() = Some(guard);
    Ok(state)
}

/// Managed writable transaction: commit on `Ok`, rollback on `Err`.
pub(crate) fn update<F>(db: Arc<RawDB>, f: F) -> crate::Result<()>
where
    F: FnOnce(&Tx<'_>) -> crate::Result<()>,
{
    let mut raw = load_writable(db)?;
    raw.managed = true;
    let state = Arc::new(raw);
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
    let mut raw = RawTx::load(db, false)?;
    raw.managed = true;
    let state = Arc::new(raw);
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

/// Live per-transaction counters (internal), porting the bbolt v1.4.0
/// `TxStats` counters (`tx.go`). Snapshotted into the public plain-integer
/// [`TxStats`] (api-contract §7, T074).
///
/// `split`, `rebalance`, and `rebalance_time_ns` count the explicit spill,
/// split, and rebalance work like bbolt `TxStats` (`tx.go`).
#[derive(Debug, Default)]
pub(crate) struct TxCounters {
    /// Number of page allocations.
    page_count: AtomicI64,
    /// Total bytes allocated.
    page_alloc: AtomicI64,
    /// Number of cursors created.
    cursor_count: AtomicI64,
    /// Number of node allocations.
    node_count: AtomicI64,
    /// Number of node dereferences.
    node_deref: AtomicI64,
    /// Number of nodes split.
    split: AtomicI64,
    /// Number of nodes rebalanced.
    rebalance: AtomicI64,
    /// Nanoseconds spent rebalancing.
    rebalance_time_ns: AtomicI64,
    /// Number of nodes spilled.
    spill: AtomicI64,
    /// Nanoseconds spent spilling.
    spill_time_ns: AtomicI64,
    /// Number of writes performed.
    write: AtomicI64,
    /// Nanoseconds spent writing to disk.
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
            rebalance: self.rebalance.load(Ordering::Relaxed),
            rebalance_time_ns: self.rebalance_time_ns.load(Ordering::Relaxed),
            split: self.split.load(Ordering::Relaxed),
            spill: self.spill.load(Ordering::Relaxed),
            spill_time_ns: self.spill_time_ns.load(Ordering::Relaxed),
            write: self.write.load(Ordering::Relaxed),
            write_time_ns: self.write_time_ns.load(Ordering::Relaxed),
        }
    }
}

/// Statistics about the actions performed by one transaction (api-contract
/// §7), corresponding to bbolt v1.4.0 `TxStats` (`tx.go`). Plain signed
/// integers; later commits never mutate a returned snapshot.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TxStats {
    /// Number of page allocations.
    pub page_count: i64,
    /// Total bytes allocated.
    pub page_alloc: i64,
    /// Number of cursors created.
    pub cursor_count: i64,
    /// Number of node allocations.
    pub node_count: i64,
    /// Number of node dereferences.
    pub node_deref: i64,
    /// Number of node rebalances.
    pub rebalance: i64,
    /// Nanoseconds spent rebalancing.
    pub rebalance_time_ns: i64,
    /// Number of nodes split.
    pub split: i64,
    /// Number of nodes spilled.
    pub spill: i64,
    /// Nanoseconds spent spilling.
    pub spill_time_ns: i64,
    /// Number of writes performed.
    pub write: i64,
    /// Nanoseconds spent writing to disk.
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

#[cfg(all(test, unix))]
#[path = "../tests/reference/storage.rs"]
mod storage_observations;
