//! Cursor layer: positioned traversal over arena-backed B+tree pages/nodes.
//! `Entry` exposes a key and an optional value (`None` for nested buckets).

use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::Error;
use crate::bucket::Bucket;
use crate::common::PgId;
use crate::common::page::MappedPage;
use crate::node::{NodeArena, NodeId};
use crate::tx::RawTx;

/// A cursor result pairing a key with an optional value; nested-bucket entries
/// carry `None` as their value. The lifetime `'tx` here is bounded by
/// the cursor borrow. Keep the cursor alive while using the bytes, or
/// copy them to retain them independently.
pub struct Entry<'tx> {
    /// Key bytes borrowed from the transaction arena/mapping for `'tx`.
    key: &'tx [u8],
    /// Record value bytes for `'tx`, or `None` when this entry is a nested bucket.
    value: Option<&'tx [u8]>,
}

impl<'tx> Entry<'tx> {
    /// The entry key, bounded by the cursor borrow (api-contract §6).
    pub fn key(&self) -> &'tx [u8] {
        self.key
    }
    /// The record value, or `None` for a nested-bucket entry.
    pub fn value(&self) -> Option<&'tx [u8]> {
        self.value
    }
}

/// An iterator that traverses all key/value pairs in a bucket in
/// lexicographical order. Cursors see nested buckets with value `None`, can be
/// obtained from a transaction or bucket, and are valid while the transaction
/// is open. Returned keys and values borrow the cursor.
/// Changing data while traversing may invalidate a cursor or yield unexpected
/// entries, so reposition after mutating data. This contract corresponds to
/// bbolt v1.4.0 `Cursor` (`cursor.go`).
pub struct Cursor<'tx> {
    /// Shared storage-backed cursor state; `Arc` keeps cursor operations and
    /// clones tied to one transaction snapshot for the lifetime of the handle.
    state: Arc<RawCursor<'tx>>,
    /// Binds the cursor handle to the transaction arena for `'tx`.
    _lt: PhantomData<&'tx ()>,
}

impl<'tx> Clone for Cursor<'tx> {
    fn clone(&self) -> Self {
        Self {
            state: Arc::new(RawCursor {
                state: self.state.state.clone(),
                path: self.state.path.clone(),
                stack: parking_lot::Mutex::new(self.state.stack.lock().clone()),
                scratch: parking_lot::Mutex::new(self.state.scratch.lock().clone()),
                deleted: AtomicBool::new(self.state.deleted.load(Ordering::Acquire)),
            }),
            _lt: PhantomData,
        }
    }
}

/// Crate-private storage-backed cursor state behind [`Cursor`].
pub(crate) struct RawCursor<'tx> {
    /// Shared transaction state and arena backing cursor reads for `'tx`.
    pub(crate) state: Arc<RawTx<'tx>>,
    /// Ordered bucket path traversed by this cursor, from the root bucket.
    pub(crate) path: Vec<Vec<u8>>,
    /// Cached descent stack for the current position; `None` forces the next
    /// movement to materialize a fresh path from the bucket root.
    pub(crate) stack: parking_lot::Mutex<Option<Vec<ElemRef<'tx>>>>,
    /// Reusable stack storage protected by the same mutex discipline as
    /// `stack`, avoiding repeated allocations during cursor movement.
    scratch: parking_lot::Mutex<Vec<ElemRef<'tx>>>,
    /// Set when the positioned entry was deleted so the next movement resumes
    /// at the correct successor instead of re-reading a removed key.
    deleted: AtomicBool,
}

impl<'tx> Clone for RawCursor<'tx> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            path: self.path.clone(),
            stack: parking_lot::Mutex::new(self.stack.lock().clone()),
            scratch: parking_lot::Mutex::new(self.scratch.lock().clone()),
            deleted: AtomicBool::new(self.deleted.load(Ordering::Acquire)),
        }
    }
}

/// One live-node or mapped-page frame in the cursor's descent stack.
#[derive(Clone, Debug)]
pub(crate) enum ElemRef<'tx> {
    Node { node: NodeId, index: usize },
    Mapped { page: MappedPage<'tx>, index: usize },
}

impl<'tx> Cursor<'tx> {
    pub(crate) fn new(state: Arc<RawTx<'tx>>, path: Vec<Vec<u8>>) -> Self {
        Self {
            state: Arc::new(RawCursor::new(state, path)),
            _lt: PhantomData,
        }
    }

    /// The bucket this cursor traverses (api-contract §6).
    pub fn bucket(&self) -> Bucket<'tx> {
        self.state.bucket()
    }

    /// Fallible traversal of a pinned read snapshot. Only exhaustion is EOF.
    /// Keep the legacy Option adapter outside bulk reads and compaction.
    pub(crate) fn scan_mapped(
        &self,
        mut visit: impl FnMut(&[u8], Option<&[u8]>) -> crate::Result<()>,
    ) -> crate::Result<()> {
        self.state.state.check_open()?;
        let mut entry = self.state.mapped_edge(false)?;
        let mut previous = None;
        while let Some(item) = entry {
            if previous.is_some_and(|key| key >= item.key) {
                return Err(Error::Invalid);
            }
            previous = Some(item.key);
            visit(item.key, item.value)?;
            self.state.state.check_open()?;
            entry = self.state.mapped_advance(false)?;
        }
        Ok(())
    }

    /// Move to the first entry in byte order.
    pub fn first(&self) -> Option<Entry<'_>> {
        self.state.first()
    }

    /// Move to the last entry in byte order.
    pub fn last(&self) -> Option<Entry<'_>> {
        self.state.last()
    }

    /// Move to the next entry, or return `None` at the end.
    pub fn next(&self) -> Option<Entry<'_>> {
        self.state.next()
    }

    /// Move to the previous entry, or return `None` before the start.
    pub fn prev(&self) -> Option<Entry<'_>> {
        self.state.prev()
    }

    /// Seek to the nearest key greater than or equal to `key`.
    pub fn seek(&self, key: &[u8]) -> Option<Entry<'_>> {
        self.state.seek(key)
    }

    /// Delete the positioned record. Nested-bucket entries and read-only transactions are rejected.
    pub fn delete(&self) -> crate::Result<()> {
        self.state.delete()
    }
}

impl<'tx> RawCursor<'tx> {
    pub(crate) fn new(state: Arc<RawTx<'tx>>, path: Vec<Vec<u8>>) -> Self {
        state.inc_cursor_count();
        Self {
            state,
            path,
            stack: parking_lot::Mutex::new(None),
            scratch: parking_lot::Mutex::new(Vec::with_capacity(8)),
            deleted: AtomicBool::new(false),
        }
    }

    pub(crate) fn bucket(&self) -> Bucket<'tx> {
        Bucket::new(self.state.clone(), self.path.clone())
    }

    /// Resolve the bucket's live root, materializing pages on first touch.
    fn with_root<T>(
        &self,
        f: impl FnOnce(
            &mut NodeArena,
            &mut std::collections::HashMap<PgId, NodeId>,
            NodeId,
        ) -> Option<T>,
    ) -> Option<T> {
        let mut trees = self.state.trees.lock();
        let mut arena = self.state.node_arena.lock();
        let root = self
            .state
            .ensure_tree(&mut arena, &mut trees, &self.path)
            .ok()?;
        let tree = trees.get_mut(&self.path)?;
        f(&mut arena, &mut tree.nodes, root)
    }

    fn materialize_child(
        arena: &mut NodeArena,
        cache: &mut HashMap<PgId, NodeId>,
        state: &RawTx<'tx>,
        parent: NodeId,
        pgid: PgId,
    ) -> Option<NodeId> {
        state.materialize(arena, cache, pgid, Some(parent)).ok()
    }

    /// Follow the leftmost (or rightmost) child chain from `current`.
    fn descend_edge(
        arena: &mut NodeArena,
        cache: &mut HashMap<PgId, NodeId>,
        state: &RawTx<'tx>,
        stack: &mut Vec<ElemRef<'tx>>,
        current: NodeId,
        last: bool,
    ) -> Option<()> {
        let mut current = current;
        loop {
            let (is_leaf, count, child_pgid) = {
                let node = arena.node(current)?;
                (
                    node.is_leaf,
                    node.inodes.len(),
                    node.inodes.first().map(|i| i.pgid()),
                )
            };
            let index = if count == 0 {
                0
            } else if last {
                count - 1
            } else {
                0
            };
            stack.push(ElemRef::Node {
                node: current,
                index,
            });
            if is_leaf {
                return Some(());
            }
            let pgid = if last {
                arena.node(current)?.inodes.last()?.pgid()
            } else {
                child_pgid?
            };
            current = Self::materialize_child(arena, cache, state, current, pgid)?;
        }
    }

    fn inode_at(&self, stack: &[ElemRef<'tx>]) -> Option<Entry<'tx>> {
        let top = stack.last()?;
        let arena = self.state.node_arena.lock();
        let ElemRef::Node { node, index } = top else {
            return None;
        };
        let node = arena.node(*node)?;
        let inode = node.inodes.get(*index)?;
        let key = self.state.alloc_bytes(inode.key());
        let bucket = inode.flags() & crate::common::page::BUCKET_LEAF_FLAG != 0;
        let value = if bucket {
            None
        } else {
            Some(self.state.alloc_bytes(inode.value()))
        };
        Some(Entry { key, value })
    }

    pub(crate) fn first(&self) -> Option<Entry<'tx>> {
        self.state.check_open().ok()?;
        self.deleted.store(false, Ordering::Release);
        if !self.state.is_writable() {
            return self.mapped_edge(false).ok().flatten();
        }
        let stack = self.with_root(|arena, cache, root| {
            let mut stack = Vec::new();
            Self::descend_edge(arena, cache, &self.state, &mut stack, root, false)?;
            Some(stack)
        })?;
        let entry = self.inode_at(&stack);
        *self.stack.lock() = Some(stack);
        if entry.is_none() { self.next() } else { entry }
    }

    pub(crate) fn last(&self) -> Option<Entry<'tx>> {
        self.state.check_open().ok()?;
        self.deleted.store(false, Ordering::Release);
        if !self.state.is_writable() {
            return self.mapped_edge(true).ok().flatten();
        }
        let stack = self.with_root(|arena, cache, root| {
            let mut stack = Vec::new();
            Self::descend_edge(arena, cache, &self.state, &mut stack, root, true)?;
            Some(stack)
        })?;
        let entry = self.inode_at(&stack);
        *self.stack.lock() = Some(stack);
        if entry.is_none() { self.prev() } else { entry }
    }

    pub(crate) fn next(&self) -> Option<Entry<'tx>> {
        self.state.check_open().ok()?;
        if !self.state.is_writable() {
            return self.mapped_advance(false).ok().flatten();
        }
        let deleted = self.deleted.swap(false, Ordering::AcqRel);
        if self.stack.lock().is_none() {
            return self.first();
        }
        if deleted {
            let stack = self.stack.lock().clone()?;
            if let Some(entry) = self.inode_at(&stack) {
                *self.stack.lock() = Some(stack);
                return Some(entry);
            }
        }
        let stack = self.with_root(|arena, cache, _root| {
            let mut stack = self.stack.lock().clone()?;
            loop {
                let top = stack.last_mut()?;
                let ElemRef::Node { node, index } = top else {
                    return None;
                };
                let count = arena.node(*node)?.inodes.len();
                if *index + 1 < count {
                    *index += 1;
                    if arena.node(*node)?.is_leaf {
                        return Some(stack);
                    }
                    let pgid = arena.node(*node)?.inodes.get(*index)?.pgid();
                    let parent = *node;
                    let child = Self::materialize_child(arena, cache, &self.state, parent, pgid)?;
                    Self::descend_edge(arena, cache, &self.state, &mut stack, child, false)?;
                    if stack.last().is_some_and(|top| match top {
                        ElemRef::Node { node, .. } => arena
                            .node(*node)
                            .is_some_and(|node| node.is_leaf && !node.inodes.is_empty()),
                        ElemRef::Mapped { .. } => false,
                    }) {
                        return Some(stack);
                    }
                    continue;
                }
                stack.pop();
            }
        })?;
        let entry = self.inode_at(&stack);
        *self.stack.lock() = Some(stack);
        entry
    }

    pub(crate) fn prev(&self) -> Option<Entry<'tx>> {
        self.state.check_open().ok()?;
        if !self.state.is_writable() {
            return self.mapped_advance(true).ok().flatten();
        }
        self.deleted.store(false, Ordering::Release);
        if self.stack.lock().is_none() {
            return self.last();
        }
        let stack = self.with_root(|arena, cache, _root| {
            let mut stack = self.stack.lock().clone()?;
            loop {
                let top = stack.last_mut()?;
                let ElemRef::Node { node, index } = top else {
                    return None;
                };
                if *index > 0 {
                    *index -= 1;
                    if arena.node(*node)?.is_leaf {
                        return Some(stack);
                    }
                    let pgid = arena.node(*node)?.inodes.get(*index)?.pgid();
                    let parent = *node;
                    let child = Self::materialize_child(arena, cache, &self.state, parent, pgid)?;
                    Self::descend_edge(arena, cache, &self.state, &mut stack, child, true)?;
                    if stack.last().is_some_and(|top| match top {
                        ElemRef::Node { node, .. } => arena
                            .node(*node)
                            .is_some_and(|node| node.is_leaf && !node.inodes.is_empty()),
                        ElemRef::Mapped { .. } => false,
                    }) {
                        return Some(stack);
                    }
                    continue;
                }
                stack.pop();
            }
        })?;
        let entry = self.inode_at(&stack);
        *self.stack.lock() = Some(stack);
        entry
    }

    pub(crate) fn seek(&self, key: &[u8]) -> Option<Entry<'tx>> {
        self.state.check_open().ok()?;
        self.deleted.store(false, Ordering::Release);
        if !self.state.is_writable() {
            return self.mapped_seek(key);
        }
        let stack = self.with_root(|arena, cache, root| {
            let mut stack = Vec::new();
            let mut current = root;
            loop {
                let node = arena.node(current)?;
                let mut index = node
                    .inodes
                    .partition_point(|inode| inode.key().as_slice() < key);
                if !node.is_leaf {
                    let exact = node
                        .inodes
                        .get(index)
                        .is_some_and(|inode| inode.key().as_slice() == key);
                    if !exact {
                        index = index.saturating_sub(1);
                    }
                    index = index.min(node.inodes.len().saturating_sub(1));
                    let pgid = node.inodes.get(index)?.pgid();
                    stack.push(ElemRef::Node {
                        node: current,
                        index,
                    });
                    current = Self::materialize_child(arena, cache, &self.state, current, pgid)?;
                } else {
                    index = index.min(node.inodes.len());
                    stack.push(ElemRef::Node {
                        node: current,
                        index,
                    });
                    return Some(stack);
                }
            }
        })?;
        let entry = self.inode_at(&stack);
        *self.stack.lock() = Some(stack);
        if entry.is_none() { self.next() } else { entry }
    }
    /// Delete the positioned record. Rejects a positioned nested bucket and
    /// read-only transactions, and keeps the stack positioned at the deleted
    /// slot so traversal resumes at the reference's next/previous entry.
    pub(crate) fn delete(&self) -> crate::Result<()> {
        self.state.check_open()?;
        if !self.state.is_writable() {
            return Err(crate::errors::Error::TxNotWritable);
        }
        let stack = self
            .stack
            .lock()
            .clone()
            .ok_or(crate::errors::Error::IncompatibleValue)?;
        let top = stack
            .last()
            .ok_or(crate::errors::Error::IncompatibleValue)?;
        let (key, is_bucket) = {
            let arena = self.state.node_arena.lock();
            let ElemRef::Node { node, index } = top else {
                return Err(crate::errors::Error::TxNotWritable);
            };
            let node = arena
                .node(*node)
                .ok_or(crate::errors::Error::IncompatibleValue)?;
            let inode = node
                .inodes
                .get(*index)
                .ok_or(crate::errors::Error::IncompatibleValue)?;
            (
                inode.key().clone(),
                inode.flags() & crate::common::page::BUCKET_LEAF_FLAG != 0,
            )
        };
        if is_bucket {
            return Err(crate::errors::Error::IncompatibleValue);
        }
        let result = self.state.delete(&self.path, &key);
        self.deleted.store(result.is_ok(), Ordering::Release);
        result
    }

    /// Resolve this bucket's mapped read root without touching the record path
    /// or the arena. Buckets decode directly from the transaction's mapping
    /// snapshot: durable roots map their page, inline buckets borrow the
    /// payload slice in place (FR-033 zero-copy, no per-root allocation).
    fn mapped_root(&self) -> Option<MappedPage<'tx>> {
        if self.state.is_writable() {
            return None;
        }
        self.state.mapped_bucket_page(&self.path)
    }

    fn mapped_child(page: &MappedPage<'tx>, index: usize) -> crate::Result<PgId> {
        let element = page.branch_element(index)?;
        if element.key()?.is_empty() {
            return Err(Error::Invalid);
        }
        Ok(element.pgid())
    }

    fn mapped_descend_edge(
        &self,
        mut current: MappedPage<'tx>,
        last: bool,
        stack: &mut Vec<ElemRef<'tx>>,
    ) -> crate::Result<()> {
        loop {
            if stack.iter().any(|frame| matches!(frame, ElemRef::Mapped { page, .. } if page.header().id() == current.header().id())) {
                return Err(Error::Invalid);
            }
            let count = usize::from(current.header().count());
            let index = if last { count.saturating_sub(1) } else { 0 };
            stack.push(ElemRef::Mapped {
                page: current,
                index,
            });
            if current.header().is_leaf_page() {
                return Ok(());
            }
            current = self
                .state
                .mapped_page(Self::mapped_child(&current, index)?)?;
        }
    }

    fn mapped_edge(&self, last: bool) -> crate::Result<Option<Entry<'tx>>> {
        let mut guard = self.stack.lock();
        let stack = guard.get_or_insert_with(|| Vec::with_capacity(8));
        stack.clear();
        let root = self.mapped_root().ok_or(Error::Invalid)?;
        self.mapped_descend_edge(root, last, stack)?;
        let entry = self.mapped_inode_at(stack)?;
        if entry.is_none() {
            drop(guard);
            return self.mapped_advance(last);
        }
        Ok(entry)
    }

    fn mapped_advance(&self, last: bool) -> crate::Result<Option<Entry<'tx>>> {
        #[cfg(test)]
        let waiting = std::time::Instant::now();
        let mut guard = self.stack.lock();
        #[cfg(test)]
        let _held = crate::testing::timing::Held::acquired(waiting);
        let Some(stack) = guard.as_mut() else {
            drop(guard);
            #[cfg(test)]
            drop(_held);
            return self.mapped_edge(last);
        };
        // A leaf-local step cannot exhaust the tree. Only crossing a page
        // boundary can pop frames that need restoring at the end of a scan.
        if let Some(ElemRef::Mapped { page, index }) = stack.last_mut() {
            let header = page.header();
            if header.is_leaf_page() {
                let adjacent = if last {
                    index.checked_sub(1)
                } else {
                    (*index + 1 < usize::from(header.count())).then_some(*index + 1)
                };
                if let Some(next) = adjacent {
                    *index = next;
                    return self.mapped_inode_at(stack);
                }
            }
        }
        let mut scratch = self.scratch.lock();
        scratch.clear();
        scratch.extend_from_slice(stack);
        loop {
            let Some(top) = stack.last_mut() else {
                stack.clear();
                stack.extend_from_slice(&scratch);
                return Ok(None);
            };
            let ElemRef::Mapped { page, index } = top else {
                return Err(Error::Invalid);
            };
            let count = page.header().count() as usize;
            if !last && *index + 1 < count {
                *index += 1;
                if page.header().is_leaf_page() {
                    break;
                }
                let pgid = Self::mapped_child(page, *index)?;
                let child = self.state.mapped_page(pgid)?;
                self.mapped_descend_edge(child, false, stack)?;
                if stack.last().is_some_and(
                    |top| matches!(top, ElemRef::Mapped { page, .. } if page.header().count() > 0),
                ) {
                    break;
                }
                continue;
            }
            if last && *index > 0 {
                *index -= 1;
                if page.header().is_leaf_page() {
                    break;
                }
                let pgid = Self::mapped_child(page, *index)?;
                let child = self.state.mapped_page(pgid)?;
                self.mapped_descend_edge(child, true, stack)?;
                if stack.last().is_some_and(
                    |top| matches!(top, ElemRef::Mapped { page, .. } if page.header().count() > 0),
                ) {
                    break;
                }
                continue;
            }
            stack.pop();
        }
        let entry = self.mapped_inode_at(stack);
        drop(guard);
        entry
    }

    fn mapped_seek(&self, key: &[u8]) -> Option<Entry<'tx>> {
        // Reuse the stored descent stack so positioned reads allocate nothing
        // after the first frame buffer exists (FR-033 zero-copy read path).
        let mut guard = self.stack.lock();
        let stack = guard.get_or_insert_with(|| Vec::with_capacity(8));
        stack.clear();
        let mut current = self.mapped_root()?;
        loop {
            let count = current.header().count() as usize;
            if current.header().is_branch_page() {
                let mut index = current.branch_lower_bound(key).ok()?;
                let exact = index < count && current.branch_element(index).ok()?.key().ok()? == key;
                if !exact {
                    index = index.saturating_sub(1);
                }
                index = index.min(count.saturating_sub(1));
                let pgid = Self::mapped_child(&current, index).ok()?;
                stack.push(ElemRef::Mapped {
                    page: current,
                    index,
                });
                current = self.state.mapped_page(pgid).ok()?;
            } else {
                let index = current.leaf_lower_bound(key).ok()?;
                stack.push(ElemRef::Mapped {
                    page: current,
                    index,
                });
                break;
            }
        }
        let entry = self.mapped_inode_at(stack).ok()?;
        if entry.is_none() {
            drop(guard);
            return self.mapped_advance(false).ok().flatten();
        }
        entry
    }

    fn mapped_inode_at(&self, stack: &[ElemRef<'tx>]) -> crate::Result<Option<Entry<'tx>>> {
        let Some(ElemRef::Mapped { page, index }) = stack.last() else {
            return Err(Error::Invalid);
        };
        if *index == usize::from(page.header().count()) {
            return Ok(None);
        }
        let element = page.leaf_element(*index)?;
        let key = element.key()?;
        if key.is_empty() {
            return Err(Error::Invalid);
        }
        let bytes = element.value()?;
        let value = if element.is_bucket() {
            crate::common::bucket::InBucket::from_value(bytes)?;
            None
        } else {
            Some(bytes)
        };
        Ok(Some(Entry { key, value }))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mapped_leaf_steps_preserve_path_without_backups() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::DB::open(dir.path().join("steps.db")).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"b")?;
            for key in [b"a", b"b", b"c"] {
                b.put(key, key)?;
            }
            Ok(())
        })
        .unwrap();
        db.view(|tx| {
            let bucket = tx.bucket(b"b").unwrap();
            let c = bucket.cursor();
            assert_eq!(c.next().unwrap().key(), b"a");
            assert_eq!(c.next().unwrap().key(), b"b");
            assert_eq!(c.prev().unwrap().key(), b"a");
            assert!(c.state.scratch.lock().is_empty());
            assert!(c.prev().is_none());
            assert_eq!(c.next().unwrap().key(), b"b");
            let reverse = bucket.cursor();
            assert_eq!(reverse.prev().unwrap().key(), b"c");
            assert!(reverse.next().is_none());
            assert_eq!(reverse.prev().unwrap().key(), b"b");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn mutation_guard_cursor_adjacent_keys_make_progress() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::DB::open_with(
            dir.path().join("steps"),
            crate::Options::default().page_size(4096),
        )
        .unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"data")?;
            for key in 0..64u8 {
                b.put(&[key], &[key; 256])?;
            }
            let cursor = b.cursor();
            assert_eq!(cursor.first().unwrap().key(), &[0]);
            assert_eq!(cursor.next().unwrap().key(), &[1]);
            Ok(())
        })
        .unwrap();
        db.view(|tx| {
            let b = tx.bucket(b"data").unwrap();
            let cursor = b.cursor();
            // Exact separators descend directly, without backing up a previous leaf.
            assert!(
                cursor
                    .state
                    .mapped_root()
                    .unwrap()
                    .header()
                    .is_branch_page()
            );
            for key in 0..64u8 {
                assert_eq!(cursor.seek(&[key]).unwrap().key(), &[key]);
                assert!(cursor.state.scratch.lock().is_empty());
            }
            // Exercise every forward branch transition with a fixed bound.
            assert_eq!(cursor.first().unwrap().key(), &[0]);
            for key in 1..64u8 {
                assert_eq!(cursor.next().unwrap().key(), &[key]);
            }
            assert!(cursor.next().is_none());
            assert_eq!(cursor.last().unwrap().key(), &[63]);
            for key in (0..63u8).rev() {
                assert_eq!(cursor.prev().unwrap().key(), &[key]);
            }
            assert!(cursor.seek(&[64]).is_none());
            Ok(())
        })
        .unwrap();
    }
}
