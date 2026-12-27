//! Node layer: arena-owned live B+tree nodes and the ordered spill payload.
//! Put/get/delete and cursor traversal already use live nodes; the commit
//! spill boundary still consumes staged ordered data until T097-T099 land.

use crate::common::PgId;
use crate::common::bucket::BUCKET_HEADER_SIZE;
use crate::common::inode::Inode;
use crate::errors::{Error, Result};
use std::collections::HashMap;

use crate::common::page::{
    BRANCH_ELEM_KSIZE_OFFSET, BRANCH_ELEM_PGID_OFFSET, BRANCH_ELEM_POS_OFFSET,
    BRANCH_PAGE_ELEMENT_SIZE, BUCKET_LEAF_FLAG, LEAF_ELEM_FLAGS_OFFSET, LEAF_ELEM_KSIZE_OFFSET,
    LEAF_ELEM_POS_OFFSET, LEAF_ELEM_VSIZE_OFFSET, LEAF_PAGE_ELEMENT_SIZE, PAGE_COUNT_OFFSET,
    PAGE_COUNT_SENTINEL, PAGE_FLAGS_OFFSET, PAGE_HEADER_SIZE, PAGE_ID_OFFSET, PAGE_OVERFLOW_OFFSET,
    PageFlags, PageHeader, put_u16, put_u32, put_u64, read_u32, read_u64,
};

pub(crate) use crate::common::types::{
    DEFAULT_FILL_PERCENT, MAX_FILL_PERCENT, MIN_FILL_PERCENT, MIN_KEYS_PER_PAGE,
    REBALANCE_THRESHOLD_DIVISOR,
};

/// Stable handle for a node stored in [`NodeArena`].
///
/// The generation makes stale handles detectable after an arena node is
/// removed by rebalancing or root collapse.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct NodeId {
    /// Index of the slot inside the owning [`NodeArena`].
    index: usize,
    /// Generation stamp for the slot; a different value identifies a stale
    /// handle after the slot is reused.
    generation: u32,
}

impl NodeId {
    /// Construct a handle for Kani/congruence tests that need to exercise
    /// bounds and stale-generation paths without exposing fields publicly.
    #[cfg(any(test, kani))]
    pub(crate) fn from_parts(index: u32, generation: u32) -> Self {
        Self {
            index: index as usize,
            generation,
        }
    }
}

/// One arena slot holding an optional live node and the generation of its
/// last occupant. Reusing a slot bumps the generation to invalidate old
/// handles.
#[derive(Debug)]
struct NodeSlot {
    /// Materialized node currently occupying the slot, or `None` when free.
    node: Option<Node>,
    /// Generation stamp compared against [`NodeId::generation`] to detect
    /// stale handles.
    generation: u32,
}

/// A mutable B+tree node whose parent/children are arena handles, mirroring
/// the fields of bbolt v1.4.0 `node` (`node.go`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Node {
    /// Whether this node holds leaf records (`true`) or branch child entries
    /// (`false`).
    pub is_leaf: bool,
    /// Page id this node is loaded from or will spill to; zero for a newly
    /// allocated node with no page assignment yet.
    pub pgid: PgId,
    /// First/separator key identifying this node to its parent; empty for the
    /// root node.
    pub key: Vec<u8>,
    /// Arena handle of the parent node, or `None` for the tree root.
    pub parent: Option<NodeId>,
    /// Ordered arena handles of child nodes for a branch node; empty for a
    /// leaf node.
    pub children: Vec<NodeId>,
    /// Ordered entries owned by this node: records for a leaf, branch elements
    /// for an internal node.
    pub inodes: Vec<Inode>,
    /// Whether the node is below the rebalance threshold and must be merged
    /// or rebalanced before spilling.
    pub unbalanced: bool,
    /// Whether the node has already been written to a durable page during the
    /// current spill pass.
    pub spilled: bool,
}

/// Generational slab backing a transaction-local B+tree.
#[derive(Debug, Default)]
pub(crate) struct NodeArena {
    /// Slab storage indexed by [`NodeId::index`]; each slot owns an optional
    /// node and generation stamp.
    node_slots: Vec<NodeSlot>,
    /// Reusable free slot indices; reallocation bumps each slot's generation.
    free: Vec<usize>,
}

/// Commit operations required by [`NodeArena::spill`]. The sink owns the page
/// allocator, freelist, and durable-page writer so the tree layer remains
/// independent of transaction/storage state.
pub(crate) trait SpillSink {
    fn allocate(&mut self, count: usize) -> crate::Result<PgId>;
    fn write(&mut self, pgid: PgId, data: &NodeData) -> crate::Result<()>;
    fn free(&mut self, pgid: PgId) -> crate::Result<()>;
    /// Account one split into a right sibling (default no-op for test sinks).
    fn split(&mut self) {}
    /// Account one rebalanced node (default no-op for test sinks).
    fn rebalanced(&mut self) {}
}

pub(crate) trait NodeSource {
    fn materialize(
        &mut self,
        arena: &mut NodeArena,
        parent: NodeId,
        pgid: PgId,
    ) -> crate::Result<Option<NodeId>>;
    fn evict(&mut self, pgid: PgId);
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct TestNodeSource {
    pub(crate) map: HashMap<PgId, NodeId>,
}

#[cfg(test)]
impl NodeSource for TestNodeSource {
    fn materialize(
        &mut self,
        arena: &mut NodeArena,
        _parent: NodeId,
        pgid: PgId,
    ) -> crate::Result<Option<NodeId>> {
        Ok(self
            .map
            .get(&pgid)
            .copied()
            .filter(|id| arena.contains(*id)))
    }

    fn evict(&mut self, pgid: PgId) {
        self.map.remove(&pgid);
    }
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct RecordingSink {
    pub(crate) freed: Vec<PgId>,
    pub(crate) written: Vec<PgId>,
    next: PgId,
}

#[cfg(test)]
impl SpillSink for RecordingSink {
    fn allocate(&mut self, count: usize) -> crate::Result<PgId> {
        if self.next == 0 {
            self.next = 100;
        }
        let pgid = self.next;
        self.next += count as PgId;
        Ok(pgid)
    }

    fn write(&mut self, pgid: PgId, _data: &NodeData) -> crate::Result<()> {
        self.written.push(pgid);
        Ok(())
    }

    fn free(&mut self, pgid: PgId) -> crate::Result<()> {
        self.freed.push(pgid);
        Ok(())
    }
}

impl NodeArena {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    #[allow(dead_code)]
    pub(crate) fn len(&self) -> usize {
        self.node_slots
            .iter()
            .filter(|node_slot| node_slot.node.is_some())
            .count()
    }

    #[allow(dead_code)]
    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Discard every node and cache handle. Rollback uses this to discard all
    /// uncommitted live-tree mutations in one constant-time boundary.
    pub(crate) fn clear(&mut self) {
        self.node_slots.clear();
        self.free.clear();
    }

    pub(crate) fn alloc(
        &mut self,
        is_leaf: bool,
        pgid: PgId,
        key: impl Into<Vec<u8>>,
        parent: Option<NodeId>,
    ) -> NodeId {
        let node = Node {
            is_leaf,
            pgid,
            key: key.into(),
            parent,
            ..Node::default()
        };
        self.insert(node)
    }

    fn insert(&mut self, node: Node) -> NodeId {
        if let Some(index) = self.free.pop() {
            // INVARIANT(indexing): the free list only ever holds indexes
            // released through `release`, which verified `index` in range.
            #[allow(clippy::indexing_slicing)]
            let node_slot = &mut self.node_slots[index];
            let generation = node_slot.generation;
            node_slot.node = Some(node);
            return NodeId { index, generation };
        }

        let index = self.node_slots.len();
        let generation = 0;
        self.node_slots.push(NodeSlot {
            node: Some(node),
            generation,
        });
        NodeId { index, generation }
    }

    #[allow(dead_code)]
    pub(crate) fn contains(&self, id: NodeId) -> bool {
        self.slot(id)
            .map(|node_slot| node_slot.node.is_some())
            .unwrap_or(false)
    }

    fn slot(&self, id: NodeId) -> Option<&NodeSlot> {
        self.node_slots
            .get(id.index)
            .filter(|node_slot| node_slot.generation == id.generation)
    }

    pub(crate) fn node(&self, id: NodeId) -> Option<&Node> {
        self.slot(id).and_then(|node_slot| node_slot.node.as_ref())
    }

    pub(crate) fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        let slot = self.node_slots.get_mut(id.index)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.node.as_mut()
    }

    /// Clear a node's slot and invalidate every previously returned handle.
    pub(crate) fn release(&mut self, id: NodeId) -> Option<Node> {
        let slot = self.node_slots.get_mut(id.index)?;
        if slot.generation != id.generation {
            return None;
        }
        let node = slot.node.take()?;
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(id.index);
        Some(node)
    }
}

impl Node {
    pub(crate) fn min_keys(&self) -> usize {
        if self.is_leaf { 1 } else { MIN_KEYS_PER_PAGE }
    }

    pub(crate) fn page_element_size(&self) -> usize {
        if self.is_leaf {
            LEAF_PAGE_ELEMENT_SIZE
        } else {
            BRANCH_PAGE_ELEMENT_SIZE
        }
    }

    pub(crate) fn size(&self) -> usize {
        let mut size = PAGE_HEADER_SIZE + self.page_element_size() * self.inodes.len();
        for inode in &self.inodes {
            size += inode.key().len() + inode.value().len();
        }
        size
    }

    /// bbolt's short-circuit size test: `false` as soon as the serialized
    /// node reaches `limit`, avoiding a full calculation for large nodes.
    fn size_less_than(&self, entries: &[Inode], limit: usize) -> bool {
        let mut size = PAGE_HEADER_SIZE;
        for inode in entries {
            size += self.page_element_size() + inode.key().len() + inode.value().len();
            if size >= limit {
                return false;
            }
        }
        true
    }

    pub(crate) fn put(
        &mut self,
        old_key: &[u8],
        new_key: &[u8],
        value: &[u8],
        pgid: PgId,
        flags: u32,
    ) {
        debug_assert!(!new_key.is_empty(), "put: zero-length new key");
        let index = self
            .inodes
            .binary_search_by(|inode| inode.key().as_slice().cmp(old_key))
            .unwrap_or_else(|index| index);
        let exact = self
            .inodes
            .get(index)
            .is_some_and(|inode| inode.key().as_slice() == old_key);
        if !exact {
            self.inodes.insert(index, Inode::default());
        }
        let Some(inode) = self.inodes.get_mut(index) else {
            return;
        };
        inode.set_flags(flags);
        inode.set_key(new_key.to_vec());
        inode.set_value(value.to_vec());
        inode.set_pgid(pgid);
        self.spilled = true;
    }

    pub(crate) fn del(&mut self, key: &[u8]) -> bool {
        let Ok(index) = self
            .inodes
            .binary_search_by(|inode| inode.key().as_slice().cmp(key))
        else {
            return false;
        };
        self.inodes.remove(index);
        self.unbalanced = true;
        self.spilled = true;
        true
    }

    pub(crate) fn get(&self, key: &[u8]) -> Option<&Inode> {
        self.inodes
            .binary_search_by(|inode| inode.key().as_slice().cmp(key))
            .ok()
            .and_then(|index| self.inodes.get(index))
    }

    #[allow(dead_code)]
    pub(crate) fn child_at(&self, children: &[NodeId], index: usize) -> Option<NodeId> {
        if self.is_leaf {
            return None;
        }
        children.get(index).copied()
    }

    #[allow(dead_code)]
    pub(crate) fn child_index(&self, child_key: &[u8]) -> usize {
        self.inodes
            .partition_point(|inode| inode.key().as_slice() < child_key)
    }

    #[allow(dead_code)]
    pub(crate) fn num_children(&self) -> usize {
        self.inodes.len()
    }
}

impl NodeArena {
    fn child_at(
        &mut self,
        parent: NodeId,
        index: usize,
        source: &mut impl NodeSource,
    ) -> crate::Result<Option<NodeId>> {
        let (key, pgid) = {
            let node = self.node(parent).ok_or(crate::Error::Invalid)?;
            let inode = node.inodes.get(index).ok_or(crate::Error::Invalid)?;
            (inode.key().clone(), inode.pgid())
        };
        let existing = self.node(parent).and_then(|node| {
            node.children.iter().copied().find(|candidate| {
                self.node(*candidate)
                    .is_some_and(|candidate_node| candidate_node.key == key)
            })
        });
        if let Some(existing) = existing {
            return Ok(Some(existing));
        }
        if pgid == 0 {
            return Ok(None);
        }
        source.materialize(self, parent, pgid)
    }

    pub(crate) fn remove_child(&mut self, parent: NodeId, child: NodeId) -> bool {
        let Some(node) = self.node_mut(parent) else {
            return false;
        };
        if let Some(position) = node
            .children
            .iter()
            .position(|candidate| *candidate == child)
        {
            node.children.remove(position);
            true
        } else {
            false
        }
    }

    #[allow(clippy::expect_used, clippy::panic)]
    // INVARIANT: `split_node_id` only receives live arena handles; every lookup
    // is separated by mutations that never remove `id`.
    fn split_node_id(
        &mut self,
        id: NodeId,
        page_size: usize,
        fill_percent: f64,
        remaining: &mut Option<std::vec::IntoIter<Inode>>,
        on_split: &mut impl FnMut(),
    ) -> (NodeId, Option<NodeId>) {
        let node = self
            .node(id)
            // INVARIANT: `split_node_id` only receives live arena handles (PANIC-ALLOW).
            .unwrap_or_else(|| panic!("split: stale node handle {id:?}"));
        let entries = remaining
            .as_ref()
            .map_or(node.inodes.as_slice(), |it| it.as_slice());
        if entries.len() <= MIN_KEYS_PER_PAGE * 2 || node.size_less_than(entries, page_size) {
            if let Some(tail) = remaining.take() {
                self.node_mut(id).expect("split: stale node").inodes = tail.collect();
            }
            return (id, None);
        }

        let fill = fill_percent.clamp(MIN_FILL_PERCENT, MAX_FILL_PERCENT);
        let threshold = (page_size as f64 * fill) as usize;
        let inode_count = entries.len();
        let split_index = split_node_index(entries, node.page_element_size(), threshold);
        let split_index = split_index.clamp(
            MIN_KEYS_PER_PAGE,
            inode_count.saturating_sub(MIN_KEYS_PER_PAGE),
        );

        let parent = match node.parent {
            Some(parent) => parent,
            None => {
                let root = self.alloc(false, 0, Vec::new(), None);
                if let Some(node) = self.node_mut(id) {
                    node.parent = Some(root);
                }
                if let Some(parent) = self.node_mut(root) {
                    parent.children.push(id);
                    parent.spilled = true;
                }
                root
            }
        };

        let is_leaf = self.node(id).expect("split: stale node").is_leaf;
        let next = self.alloc(is_leaf, 0, Vec::new(), Some(parent));
        // Consume each prefix once. Repeated split_off retains a suffix-sized
        // allocation on every completed page, quadratic in a bulk insert.
        let left = &mut self.node_mut(id).expect("split: stale node").inodes;
        let tail = remaining.get_or_insert_with(|| std::mem::take(left).into_iter());
        *left = tail.by_ref().take(split_index).collect();
        let next_key = tail
            .as_slice()
            .first()
            .map(|inode| inode.key().clone())
            .unwrap_or_default();
        let next_children = if is_leaf {
            Vec::new()
        } else {
            let current = self
                .node(id)
                .map(|node| node.children.clone())
                .unwrap_or_default();
            let mut kept = Vec::new();
            let mut moved = Vec::new();
            for child in current {
                let child_key = self
                    .node(child)
                    .map(|node| node.key.clone())
                    .unwrap_or_default();
                if child_key.as_slice() >= next_key.as_slice() {
                    moved.push(child);
                } else {
                    kept.push(child);
                }
            }
            if let Some(node) = self.node_mut(id) {
                node.children = kept;
            }
            moved
        };
        if let Some(next_node) = self.node_mut(next) {
            next_node.key = next_key;
            next_node.spilled = true;
        }
        if let Some(node) = self.node_mut(id) {
            node.spilled = true;
        }
        for child in next_children {
            if let Some(child_node) = self.node_mut(child) {
                child_node.parent = Some(next);
            }
            if let Some(next_node) = self.node_mut(next) {
                next_node.children.push(child);
            }
        }
        if let Some(parent_node) = self.node_mut(parent) {
            let position = parent_node
                .children
                .iter()
                .rposition(|candidate| *candidate == id)
                .map_or(parent_node.children.len(), |i| i + 1);
            parent_node.children.insert(position, next);
            parent_node.spilled = true;
        }
        on_split();
        (id, Some(next))
    }

    fn split_with_hook(
        &mut self,
        id: NodeId,
        page_size: usize,
        fill_percent: f64,
        on_split: &mut impl FnMut(),
    ) -> Vec<NodeId> {
        let mut nodes = Vec::new();
        let mut current = Some(id);
        let mut remaining = None;
        while let Some(node_id) = current {
            let (left, right) =
                self.split_node_id(node_id, page_size, fill_percent, &mut remaining, on_split);
            nodes.push(left);
            current = right;
        }
        nodes
    }

    #[cfg(test)]
    pub(crate) fn split(&mut self, id: NodeId, page_size: usize, fill_percent: f64) -> Vec<NodeId> {
        self.split_with_hook(id, page_size, fill_percent, &mut || {})
    }

    fn split_with_sink(
        &mut self,
        id: NodeId,
        page_size: usize,
        fill_percent: f64,
        sink: &mut impl SpillSink,
    ) -> Vec<NodeId> {
        self.split_with_hook(id, page_size, fill_percent, &mut || sink.split())
    }

    pub(crate) fn rebalance(
        &mut self,
        id: NodeId,
        page_size: usize,
        fill_percent: f64,
        source: &mut impl NodeSource,
        sink: &mut impl SpillSink,
    ) -> crate::Result<()> {
        if !self.node(id).map(|node| node.unbalanced).unwrap_or(false) {
            return Ok(());
        }
        if let Some(node) = self.node_mut(id) {
            node.unbalanced = false;
        }
        sink.rebalanced();

        let Some(node) = self.node(id) else {
            return Ok(());
        };
        let fill = fill_percent.clamp(MIN_FILL_PERCENT, MAX_FILL_PERCENT);
        let threshold = (page_size as f64 * fill / REBALANCE_THRESHOLD_DIVISOR) as usize;
        if node.size() > threshold && node.inodes.len() > node.min_keys() {
            return Ok(());
        }

        let Some(parent) = node.parent else {
            if !node.is_leaf && node.inodes.len() == 1 {
                self.collapse_root(id, source, sink)?;
            }
            return Ok(());
        };

        if node.inodes.is_empty() {
            self.remove_node(id, source, sink)?;
            return self.rebalance(parent, page_size, fill_percent, source, sink);
        }

        let child_key = node.key.clone();
        let parent_node = self.node(parent).ok_or(crate::Error::Invalid)?;
        let child_index = parent_node.child_index(&child_key);
        let use_next_sibling = child_index == 0;
        let sibling_index = if use_next_sibling {
            child_index + 1
        } else {
            child_index.saturating_sub(1)
        };
        if sibling_index >= parent_node.inodes.len() {
            return Ok(());
        }
        let Some(sibling) = self.child_at(parent, sibling_index, source)? else {
            return Ok(());
        };
        let (left, right) = if use_next_sibling {
            (id, sibling)
        } else {
            (sibling, id)
        };
        self.merge_into(left, right, source, sink)?;
        self.rebalance(parent, page_size, fill_percent, source, sink)
    }

    pub(crate) fn merge_into(
        &mut self,
        left: NodeId,
        right: NodeId,
        source: &mut impl NodeSource,
        sink: &mut impl SpillSink,
    ) -> crate::Result<()> {
        if left == right {
            return Ok(());
        }
        let Some(right_node) = self.node(right) else {
            return Ok(());
        };
        let parent = right_node.parent.ok_or(crate::Error::Invalid)?;
        let right_key = right_node.key.clone();
        let right_pgid = right_node.pgid;
        let right_inodes = right_node.inodes.clone();
        let right_children = right_node.children.clone();

        for child in right_children {
            if let Some(child_node) = self.node_mut(child) {
                child_node.parent = Some(left);
            }
            if let Some(left_node) = self.node_mut(left) {
                if !left_node.children.contains(&child) {
                    left_node.children.push(child);
                }
            }
        }
        if let Some(left_node) = self.node_mut(left) {
            left_node.inodes.extend(right_inodes);
            left_node.spilled = true;
        }
        if let Some(parent_node) = self.node_mut(parent) {
            parent_node.del(&right_key);
            parent_node.spilled = true;
        }
        self.remove_child(parent, right);
        self.release(right);
        if right_pgid != 0 {
            source.evict(right_pgid);
            sink.free(right_pgid)?;
        }
        Ok(())
    }

    pub(crate) fn remove_node(
        &mut self,
        id: NodeId,
        source: &mut impl NodeSource,
        sink: &mut impl SpillSink,
    ) -> crate::Result<()> {
        let Some(node) = self.node(id) else {
            return Ok(());
        };
        let parent = node.parent.ok_or(crate::Error::Invalid)?;
        let key = node.key.clone();
        let pgid = node.pgid;
        if let Some(parent_node) = self.node_mut(parent) {
            parent_node.del(&key);
            parent_node.spilled = true;
        }
        self.remove_child(parent, id);
        self.release(id);
        if pgid != 0 {
            source.evict(pgid);
            sink.free(pgid)?;
        }
        Ok(())
    }

    pub(crate) fn collapse_root(
        &mut self,
        root: NodeId,
        source: &mut impl NodeSource,
        sink: &mut impl SpillSink,
    ) -> crate::Result<()> {
        let Some(root_node) = self.node(root) else {
            return Ok(());
        };
        if root_node.is_leaf || root_node.inodes.len() != 1 {
            return Ok(());
        }
        // INVARIANT(indexing): the `len() != 1` guard above proves exactly one
        // element exists; `first()` is used to stay panic-free.
        let Some(only_child) = root_node.inodes.first() else {
            return Ok(());
        };
        let child_pgid = only_child.pgid();
        let existing = root_node
            .children
            .iter()
            .copied()
            .find(|candidate| self.contains(*candidate))
            .filter(|candidate| {
                self.node(*candidate)
                    .is_some_and(|node| only_child.key() == node.key.as_slice())
            });
        let child = match existing {
            Some(child) => child,
            None => source
                .materialize(self, root, child_pgid)?
                .ok_or(crate::Error::Invalid)?,
        };
        let Some(mut child_node) = self.release(child) else {
            return Ok(());
        };
        let child_page = child_node.pgid;
        let grandchildren = core::mem::take(&mut child_node.children);
        let child_is_leaf = child_node.is_leaf;
        let child_inodes = core::mem::take(&mut child_node.inodes);

        let Some(root_node) = self.node_mut(root) else {
            return Ok(());
        };
        root_node.is_leaf = child_is_leaf;
        root_node.inodes = child_inodes;
        root_node.children = grandchildren;
        root_node.unbalanced = false;
        root_node.spilled = true;
        root_node.key.clear();
        let targets = root_node.children.clone();
        for grandchild in targets {
            if let Some(grandchild_node) = self.node_mut(grandchild) {
                grandchild_node.parent = Some(root);
            }
        }
        if child_page != 0 {
            source.evict(child_page);
            sink.free(child_page)?;
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub(crate) fn parent_map(&self) -> HashMap<NodeId, NodeId> {
        self.node_slots
            .iter()
            .enumerate()
            .filter_map(|(index, node_slot)| {
                let id = NodeId {
                    index,
                    generation: node_slot.generation,
                };
                node_slot
                    .node
                    .as_ref()
                    .and_then(|node| node.parent)
                    .map(|parent| (id, parent))
            })
            .collect()
    }

    fn is_dirty(&self, id: NodeId) -> bool {
        self.node(id).map(|node| node.spilled).unwrap_or(false)
    }

    fn first_key(&self, id: NodeId) -> Vec<u8> {
        self.node(id)
            .map(|node| {
                node.inodes
                    .first()
                    .map(|inode| inode.key().clone())
                    .unwrap_or_else(|| node.key.clone())
            })
            .unwrap_or_default()
    }

    fn write_dirty_node(
        &mut self,
        id: NodeId,
        sink: &mut impl SpillSink,
        page_size: usize,
    ) -> crate::Result<()> {
        if let Some(node) = self.node_mut(id) {
            node.inodes
                .sort_by(|left, right| left.key().cmp(right.key()));
        }
        let Some(node) = self.node(id) else {
            return Ok(());
        };
        let old_pgid = node.pgid;
        let old_key = node.key.clone();
        let first = node
            .inodes
            .first()
            .map(|inode| inode.key().clone())
            .unwrap_or_default();
        let new_key = if first.is_empty() {
            old_key.clone()
        } else {
            first
        };
        let mut data = NodeData {
            is_leaf: node.is_leaf,
            pgid: node.pgid,
            inodes: node.inodes.clone(),
        };
        if old_pgid != 0 {
            sink.free(old_pgid)?;
        }
        let new_pgid = sink.allocate(data.page_count(page_size))?;
        data.pgid = new_pgid;
        if let Some(node) = self.node_mut(id) {
            node.pgid = new_pgid;
            node.spilled = false;
        }
        sink.write(new_pgid, &data)?;
        if let Some(parent) = self.node(id).and_then(|node| node.parent) {
            if let Some(parent_node) = self.node_mut(parent) {
                parent_node.put(&old_key, &new_key, &[], new_pgid, 0);
                parent_node.spilled = true;
            }
            if let Some(node) = self.node_mut(id) {
                node.key = new_key;
            }
        }
        Ok(())
    }

    /// Recursively spill dirty nodes children-first. Clean nodes retain their
    /// existing page identity; changing a child page dirties its parent.
    pub(crate) fn spill(
        &mut self,
        root: NodeId,
        page_size: usize,
        fill_percent: f64,
        source: &mut impl NodeSource,
        sink: &mut impl SpillSink,
    ) -> crate::Result<PgId> {
        self.spill_node(root, page_size, fill_percent, source, sink)?;

        // A root split can create one or more ancestors. The durable bucket
        // header must point to the topmost node after spill, not the original
        // root's new page.
        let mut current = root;
        while let Some(parent) = self.node(current).and_then(|node| node.parent) {
            current = parent;
        }
        self.node(current)
            .map(|node| node.pgid)
            .ok_or(crate::Error::Invalid)
    }

    /// Rebalance every live node bottom-up, matching bbolt's
    /// `tx.root.rebalance()` pass before spill.
    pub(crate) fn rebalance_all(
        &mut self,
        id: NodeId,
        page_size: usize,
        fill_percent: f64,
        source: &mut impl NodeSource,
        sink: &mut impl SpillSink,
    ) -> crate::Result<()> {
        // A merge can move an unvisited subtree into a sibling that was
        // already visited. Snapshot live handles before mutating ownership.
        // Generation checks discard handles released by earlier merges.
        let mut pending = vec![id];
        let mut order = Vec::new();
        while let Some(current) = pending.pop() {
            if let Some(node) = self.node(current) {
                order.push(current);
                pending.extend(node.children.iter().copied());
            }
        }
        for current in order.into_iter().rev() {
            if self.contains(current) {
                self.rebalance(current, page_size, fill_percent, source, sink)?;
            }
        }
        Ok(())
    }

    fn spill_node(
        &mut self,
        id: NodeId,
        page_size: usize,
        fill_percent: f64,
        source: &mut impl NodeSource,
        sink: &mut impl SpillSink,
    ) -> crate::Result<()> {
        let mut children = self
            .node(id)
            .map(|node| node.children.clone())
            .unwrap_or_default();
        children.sort_by_key(|child| self.first_key(*child));
        for child in children {
            if self.node(child).is_some() {
                self.spill_node(child, page_size, fill_percent, source, sink)?;
            }
        }

        // Deletions mark leaves unbalanced; resolve merges/removals before
        // deciding whether this node still exists and needs writing.
        if self.node(id).map(|node| node.unbalanced).unwrap_or(false) {
            self.rebalance(id, page_size, fill_percent, source, sink)?;
            if self.node(id).is_none() {
                return Ok(());
            }
        }

        if self.is_dirty(id) {
            let had_parent = self
                .node(id)
                .map(|node| node.parent.is_some())
                .unwrap_or(false);
            let split_ids = self.split_with_sink(id, page_size, fill_percent, sink);
            for split_id in split_ids {
                self.write_dirty_node(split_id, sink, page_size)?;
            }

            // A root split creates its branch parent while splitting the old
            // root. Spill it through the normal path so it can itself split
            // into multiple branch pages and create a deeper root.
            if !had_parent {
                if let Some(parent) = self.node(id).and_then(|node| node.parent) {
                    self.spill_node(parent, page_size, fill_percent, source, sink)?;
                }
            }
        }
        Ok(())
    }

    /// Build a fresh multi-level tree from page-sized leaf payloads. Nodes stay
    /// dirty so the normal spill path allocates and writes every page.
    #[allow(clippy::expect_used, dead_code)]
    // INVARIANT: callers pass at least one leaf, so every level is non-empty.
    pub(crate) fn build_tree(
        &mut self,
        leaves: Vec<NodeData>,
        page_size: usize,
        fill_percent: f64,
    ) -> NodeId {
        let mut level = leaves
            .into_iter()
            .map(|leaf| {
                let key = leaf
                    .inodes
                    .first()
                    .map(|inode| inode.key().clone())
                    .unwrap_or_default();
                let id = self.alloc(leaf.is_leaf, 0, key, None);
                if let Some(node) = self.node_mut(id) {
                    node.inodes = leaf.inodes;
                    node.spilled = true;
                }
                id
            })
            .collect::<Vec<_>>();

        while level.len() > 1 {
            let capacity = branch_capacity(page_size, fill_percent);
            let mut parents = Vec::new();
            for children in level.chunks(capacity) {
                let parent = self.alloc(false, 0, Vec::new(), None);
                let mut first_keys = Vec::with_capacity(children.len());
                for child in children {
                    if let Some(child_node) = self.node_mut(*child) {
                        child_node.parent = Some(parent);
                        first_keys.push(child_node.key.clone());
                    }
                }
                if let Some(parent_node) = self.node_mut(parent) {
                    if let Some(first) = first_keys.first() {
                        parent_node.key.clone_from(first);
                    }
                    parent_node.children = children.to_vec();
                    for key in first_keys {
                        parent_node.put(&key, &key, &[], 0, 0);
                    }
                }
                parents.push(parent);
            }
            level = parents;
        }

        level.first().copied().expect("build_tree produces a root")
    }
}

pub(crate) fn branch_capacity(page_size: usize, fill_percent: f64) -> usize {
    let fill = fill_percent.clamp(MIN_FILL_PERCENT, MAX_FILL_PERCENT);
    let threshold = (page_size as f64 * fill) as usize;
    (threshold.saturating_sub(PAGE_HEADER_SIZE) / BRANCH_PAGE_ELEMENT_SIZE).max(MIN_KEYS_PER_PAGE)
}

pub(crate) fn split_node_index(entries: &[Inode], element_size: usize, threshold: usize) -> usize {
    let mut index = 0;
    let mut size = PAGE_HEADER_SIZE;
    for position in 0..entries.len().saturating_sub(MIN_KEYS_PER_PAGE) {
        index = position;
        let Some(inode) = entries.get(position) else {
            break;
        };
        let element = element_size + inode.key().len() + inode.value().len();
        if position >= MIN_KEYS_PER_PAGE && size + element > threshold {
            break;
        }
        size += element;
    }
    index
}

/// Owned in-memory node payload (data-model.md): leaf/branch flag, page id,
/// and ordered inodes, mirroring bbolt v1.4.0 `node` payload fields (`node.go`).
/// Structure (parent/child) lives in the tx staging map.
#[derive(Clone, Debug, Default)]
pub(crate) struct NodeData {
    /// Whether the payload is a leaf node (`true`) or branch node (`false`).
    pub is_leaf: bool,
    /// Page id of the page containing this payload; zero when not yet spilled.
    pub pgid: PgId,
    /// Ordered leaf records or branch child entries serialized for this node.
    pub inodes: Vec<Inode>,
}

impl NodeData {
    /// Pack sorted inodes into leaf groups that each fit within `page_size`.
    /// This is the statistics-only projection of the live-node split rule;
    /// commit itself calls `NodeArena::split` on real arena nodes.
    pub(crate) fn leaf_groups(inodes: &[Inode], page_size: usize) -> Vec<Vec<Inode>> {
        let mut groups: Vec<Vec<Inode>> = Vec::new();
        let mut cur: Vec<Inode> = Vec::new();
        let mut cur_size = PAGE_HEADER_SIZE;
        for inode in inodes {
            let elem = LEAF_PAGE_ELEMENT_SIZE + inode.key().len() + inode.value().len();
            if !cur.is_empty() && cur_size + elem > page_size {
                groups.push(std::mem::take(&mut cur));
                cur_size = PAGE_HEADER_SIZE;
            }
            cur.push(inode.clone());
            cur_size += elem;
        }
        if !cur.is_empty() {
            groups.push(cur);
        }
        if groups.is_empty() {
            groups.push(Vec::new());
        }
        groups
    }

    /// Insert or replace an inode keyed by `old_key` (bbolt `node.put`).
    pub(crate) fn put(
        &mut self,
        old_key: &[u8],
        new_key: &[u8],
        value: &[u8],
        pgid: PgId,
        flags: u32,
    ) {
        debug_assert!(!old_key.is_empty(), "put: zero-length old key");
        debug_assert!(!new_key.is_empty(), "put: zero-length new key");
        let index = self
            .inodes
            .binary_search_by(|i| i.key().as_slice().cmp(old_key))
            .unwrap_or_else(|e| e);
        let exact = self
            .inodes
            .get(index)
            .is_some_and(|inode| inode.key().as_slice() == old_key);
        if !exact {
            self.inodes.insert(index, Inode::default());
        }
        let Some(inode) = self.inodes.get_mut(index) else {
            return;
        };
        inode.set_flags(flags);
        inode.set_key(new_key.to_vec());
        inode.set_value(value.to_vec());
        inode.set_pgid(pgid);
    }

    /// Remove an inode by key; absent key is a no-op (bbolt `node.del`).
    #[allow(dead_code)] // exercised by node codec reference tests
    pub(crate) fn del(&mut self, key: &[u8]) {
        if let Ok(index) = self
            .inodes
            .binary_search_by(|i| i.key().as_slice().cmp(key))
        {
            self.inodes.remove(index);
        }
    }

    /// Look up an inode by exact key.
    #[allow(dead_code)] // exercised by node codec reference tests
    pub(crate) fn get(&self, key: &[u8]) -> Option<&Inode> {
        self.inodes
            .binary_search_by(|i| i.key().as_slice().cmp(key))
            .ok()
            .and_then(|i| self.inodes.get(i))
    }

    /// Checked, alignment-safe decoder for every page read from a database
    /// file. `expected_id` anchors page identity and all relative offsets are
    /// verified against the complete overflow-span buffer.
    pub(crate) fn from_page_bytes(buffer: &[u8], expected_id: Option<PgId>) -> Result<NodeData> {
        let header = PageHeader::from_bytes(buffer)?;
        if let Some(expected_id) = expected_id {
            if header.id() != expected_id {
                return Err(Error::Invalid);
            }
        }
        if header.count() == PAGE_COUNT_SENTINEL {
            return Err(Error::Invalid);
        }
        let is_leaf = header.is_leaf_page();
        if !is_leaf && !header.is_branch_page() {
            return Err(Error::Invalid);
        }
        let count = header.count() as usize;
        if !is_leaf && count == 0 {
            return Err(Error::Invalid);
        }
        let element_size = if is_leaf {
            LEAF_PAGE_ELEMENT_SIZE
        } else {
            BRANCH_PAGE_ELEMENT_SIZE
        };
        let mut cursor = PAGE_HEADER_SIZE
            .checked_add(count.checked_mul(element_size).ok_or(Error::Invalid)?)
            .ok_or(Error::Invalid)?;
        // Check the entire element table before reserving decoded entries.
        let table = buffer.get(PAGE_HEADER_SIZE..cursor).ok_or(Error::Invalid)?;
        let mut inodes = Vec::with_capacity(count);

        for (index, fields) in table.chunks_exact(element_size).enumerate() {
            let base = PAGE_HEADER_SIZE
                .checked_add(index.checked_mul(element_size).ok_or(Error::Invalid)?)
                .ok_or(Error::Invalid)?;
            // Leaf layout is {flags,pos,ksize,vsize}; branch layout is
            // {pos,ksize,pgid}, so the first two field offsets differ.
            let (pos, ksize) = if is_leaf {
                (
                    read_u32(fields, LEAF_ELEM_POS_OFFSET)? as usize,
                    read_u32(fields, LEAF_ELEM_KSIZE_OFFSET)? as usize,
                )
            } else {
                (
                    read_u32(fields, BRANCH_ELEM_POS_OFFSET)? as usize,
                    read_u32(fields, BRANCH_ELEM_KSIZE_OFFSET)? as usize,
                )
            };
            let data_start = base.checked_add(pos).ok_or(Error::Invalid)?;
            // The cursor starts after all elements and advances past each record.
            if data_start < cursor {
                return Err(Error::Invalid);
            }
            let key_end = data_start.checked_add(ksize).ok_or(Error::Invalid)?;
            if key_end > buffer.len() || ksize == 0 {
                return Err(Error::Invalid);
            }

            if is_leaf {
                let flags = read_u32(fields, LEAF_ELEM_FLAGS_OFFSET)?;
                let vsize = read_u32(fields, LEAF_ELEM_VSIZE_OFFSET)? as usize;
                if flags & !BUCKET_LEAF_FLAG != 0 {
                    return Err(Error::Invalid);
                }
                let value_end = key_end.checked_add(vsize).ok_or(Error::Invalid)?;
                if value_end > buffer.len() {
                    return Err(Error::Invalid);
                }
                inodes.push(Inode::new(
                    flags,
                    0,
                    buffer
                        .get(data_start..key_end)
                        .ok_or(Error::Invalid)?
                        .to_vec(),
                    buffer
                        .get(key_end..value_end)
                        .ok_or(Error::Invalid)?
                        .to_vec(),
                ));
                cursor = value_end;
            } else {
                let pgid = read_u64(fields, BRANCH_ELEM_PGID_OFFSET)?;
                if pgid == 0 {
                    return Err(Error::Invalid);
                }
                inodes.push(Inode::new(
                    0,
                    pgid,
                    buffer
                        .get(data_start..key_end)
                        .ok_or(Error::Invalid)?
                        .to_vec(),
                    Vec::new(),
                ));
                cursor = key_end;
            }
        }

        Ok(NodeData {
            is_leaf,
            pgid: header.id(),
            inodes,
        })
    }

    /// Decode an inline bucket value (`InBucket` header followed by a leaf
    /// page with page id zero).
    pub(crate) fn from_inline_page(value: &[u8]) -> Result<NodeData> {
        let header = crate::common::bucket::InBucket::from_value(value)?;
        if header.root_page() != 0 {
            return Err(Error::Invalid);
        }
        // bbolt writes an empty inline bucket as the bucket header only; there
        // is no serialized node payload to decode.
        if value.len() == BUCKET_HEADER_SIZE {
            return Ok(Self {
                is_leaf: true,
                pgid: 0,
                inodes: Vec::new(),
            });
        }
        let payload = value.get(BUCKET_HEADER_SIZE..).ok_or(Error::Invalid)?;
        let data = Self::from_page_bytes(payload, Some(0))?;
        if !data.is_leaf {
            return Err(Error::Invalid);
        }
        Ok(data)
    }

    /// Serialize the node into a page (bbolt `node.write`); `pos` is relative to
    /// each element's base. Page must be empty (count 0, flags 0).
    /// Total serialized byte size (header + elements + key/value bytes).
    pub(crate) fn serialized_size(&self) -> usize {
        let elemsize = if self.is_leaf {
            LEAF_PAGE_ELEMENT_SIZE
        } else {
            BRANCH_PAGE_ELEMENT_SIZE
        };
        let mut sz = PAGE_HEADER_SIZE + elemsize * self.inodes.len();
        for i in &self.inodes {
            sz += i.key().len() + i.value().len();
        }
        sz
    }

    /// Number of physical pages needed (1 + overflow).
    pub(crate) fn page_count(&self, page_size: usize) -> usize {
        // Even an empty node includes a page header.
        self.serialized_size().div_ceil(page_size)
    }

    /// Encode a complete page image with checked bounds (bbolt `node.write`).
    pub(crate) fn write_to_buffer(
        &self,
        buffer: &mut [u8],
        page_id: PgId,
        overflow: u32,
    ) -> Result<()> {
        let flags = if self.is_leaf {
            PageFlags::LEAF_PAGE
        } else {
            PageFlags::BRANCH_PAGE
        };
        put_u64(buffer, PAGE_ID_OFFSET, page_id)?;
        put_u16(buffer, PAGE_FLAGS_OFFSET, flags.bits())?;
        let n = self.inodes.len();
        if n >= PAGE_COUNT_SENTINEL as usize {
            return Err(Error::Invalid);
        }
        put_u16(buffer, PAGE_COUNT_OFFSET, n as u16)?;
        put_u32(buffer, PAGE_OVERFLOW_OFFSET, overflow)?;
        let n = self.inodes.len();
        if n == 0 {
            return Ok(());
        }
        let elemsize = if self.is_leaf {
            LEAF_PAGE_ELEMENT_SIZE
        } else {
            BRANCH_PAGE_ELEMENT_SIZE
        };
        // Page data begins after the page header, and every element `pos` is
        // relative to that element's base (bbolt's `node.write` layout).
        let mut off = PAGE_HEADER_SIZE
            .checked_add(n.checked_mul(elemsize).ok_or(Error::Invalid)?)
            .ok_or(Error::Invalid)?;
        for (i, item) in self.inodes.iter().enumerate() {
            let base = PAGE_HEADER_SIZE
                .checked_add(i.checked_mul(elemsize).ok_or(Error::Invalid)?)
                .ok_or(Error::Invalid)?;
            let pos = u32::try_from(off.checked_sub(base).ok_or(Error::Invalid)?)
                .map_err(|_| Error::Invalid)?;
            let end = base.checked_add(elemsize).ok_or(Error::Invalid)?;
            let fields = buffer.get_mut(base..end).ok_or(Error::Invalid)?;
            if self.is_leaf {
                put_u32(fields, LEAF_ELEM_FLAGS_OFFSET, item.flags())?;
                put_u32(fields, LEAF_ELEM_POS_OFFSET, pos)?;
                put_u32(
                    fields,
                    LEAF_ELEM_KSIZE_OFFSET,
                    u32::try_from(item.key().len()).map_err(|_| Error::Invalid)?,
                )?;
                put_u32(
                    fields,
                    LEAF_ELEM_VSIZE_OFFSET,
                    u32::try_from(item.value().len()).map_err(|_| Error::Invalid)?,
                )?;
            } else {
                put_u32(fields, BRANCH_ELEM_POS_OFFSET, pos)?;
                put_u32(
                    fields,
                    BRANCH_ELEM_KSIZE_OFFSET,
                    u32::try_from(item.key().len()).map_err(|_| Error::Invalid)?,
                )?;
                put_u64(fields, BRANCH_ELEM_PGID_OFFSET, item.pgid())?;
            }
            let data_off = off;
            let key_end = data_off
                .checked_add(item.key().len())
                .ok_or(Error::Invalid)?;
            buffer
                .get_mut(data_off..key_end)
                .ok_or(Error::Invalid)?
                .copy_from_slice(item.key());
            off = key_end;
            let value_end = off.checked_add(item.value().len()).ok_or(Error::Invalid)?;
            buffer
                .get_mut(off..value_end)
                .ok_or(Error::Invalid)?
                .copy_from_slice(item.value());
            off = value_end;
        }
        if off > buffer.len() {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

#[cfg(test)]
mod engine_tests {
    use super::*;

    fn inode(key: &[u8], value: &[u8]) -> Inode {
        Inode::new(0, 0, key.to_vec(), value.to_vec())
    }

    fn branch_inode(key: &[u8], pgid: PgId) -> Inode {
        Inode::new(0, pgid, key.to_vec(), Vec::new())
    }

    fn large_leaf(arena: &mut NodeArena, parent: Option<NodeId>, count: usize) -> NodeId {
        let id = arena.alloc(true, 7, Vec::new(), parent);
        let node = arena.node_mut(id).expect("allocated node");
        node.inodes = (0..count)
            .map(|index| {
                let key = format!("key-{index:03}");
                inode(key.as_bytes(), &[b'v'; 64])
            })
            .collect();
        id
    }

    #[test]
    fn arena_release_invalidates_stale_handles() {
        let mut arena = NodeArena::new();
        let first = arena.alloc(true, 10, b"a", None);
        let second = arena.alloc(true, 11, b"b", None);
        assert!(arena.contains(first));
        assert!(arena.contains(second));
        arena.release(first);
        assert!(!arena.contains(first));
        assert!(arena.node(first).is_none());
        assert!(arena.node_mut(first).is_none());
        let replacement = arena.alloc(false, 12, b"c", None);
        assert_ne!(first, replacement);
        assert_ne!(first.generation, replacement.generation);
    }

    #[test]
    fn leaf_split_creates_parent_and_ordered_siblings() {
        let mut arena = NodeArena::new();
        let root = large_leaf(&mut arena, None, 10);
        let nodes = arena.split(root, 256, DEFAULT_FILL_PERCENT);
        assert!(nodes.len() >= 2, "small page should force a split");

        let original = arena.node(root).expect("original node");
        let parent = original.parent.expect("root split creates a parent");
        let parent_node = arena.node(parent).expect("created parent");
        assert!(!parent_node.is_leaf);
        assert_eq!(parent_node.children.first(), Some(&root));
        assert_eq!(parent_node.children.len(), nodes.len());
        assert!(!original.inodes.is_empty());
        assert_eq!(parent_node.children, nodes);
        assert!(
            parent_node.inodes.is_empty(),
            "separators are inserted only after each split part is written"
        );
        let sibling = *nodes.last().expect("at least one split sibling");
        let sibling_node = arena.node(sibling).expect("sibling node");
        assert_eq!(sibling_node.parent, Some(parent));
        assert!(
            original.inodes[0].key() < sibling_node.inodes[0].key(),
            "split preserves entry order"
        );
    }

    #[test]
    fn single_page_split_returns_one_leaf() {
        let mut arena = NodeArena::new();
        let root = large_leaf(&mut arena, None, 5);
        let nodes = arena.split(root, 4096, DEFAULT_FILL_PERCENT);
        assert_eq!(nodes, vec![root], "a page-sized leaf must not split");
        let node = arena.node(root).expect("original leaf");
        assert!(
            node.parent.is_none(),
            "single page must not create a parent"
        );
        assert_eq!(node.inodes.len(), 5);
    }

    #[test]
    fn branch_split_moves_children_with_branch_inodes() {
        let mut arena = NodeArena::new();
        let root = arena.alloc(false, 20, Vec::new(), None);
        let leaves: Vec<_> = (0..6)
            .map(|index| {
                let leaf = arena.alloc(true, 30 + index as PgId, Vec::new(), Some(root));
                let node = arena.node_mut(leaf).expect("leaf");
                let key = format!("branch-key-{index:02}");
                node.inodes = vec![inode(key.as_bytes(), b"leaf")];
                leaf
            })
            .collect();
        let root_node = arena.node_mut(root).expect("branch");
        root_node.inodes = (0..6)
            .map(|index| {
                let key = format!("branch-key-{index:02}");
                branch_inode(key.as_bytes(), 30 + index as PgId)
            })
            .collect();
        root_node.children = leaves;
        let nodes = arena.split(root, 160, DEFAULT_FILL_PERCENT);
        assert!(nodes.len() >= 2);
        let parent = arena.node(root).expect("branch").parent.unwrap();
        assert!(arena.node(parent).expect("parent").children.len() >= 2);

        for child in &arena.node(root).expect("branch").children {
            assert_eq!(arena.node(*child).expect("leaf").parent, Some(root));
        }
    }

    #[test]
    fn rebalance_merges_sibling_then_collapses_root() {
        let mut arena = NodeArena::new();
        let root = arena.alloc(false, 0, Vec::new(), None);
        let left = arena.alloc(true, 40, b"a", Some(root));
        let right = arena.alloc(true, 41, b"z", Some(root));
        arena.node_mut(left).unwrap().inodes = vec![inode(b"a", b"1")];
        arena.node_mut(right).unwrap().inodes = vec![inode(b"z", b"2")];
        let branch = arena.node_mut(root).expect("root");
        branch.inodes = vec![branch_inode(b"a", 40), branch_inode(b"z", 41)];
        branch.children = vec![left, right];

        arena.node_mut(left).unwrap().unbalanced = true;
        let mut source = TestNodeSource::default();
        let mut sink = RecordingSink::default();
        arena
            .rebalance(left, 512, DEFAULT_FILL_PERCENT, &mut source, &mut sink)
            .unwrap();

        assert!(!arena.contains(left));
        assert!(!arena.contains(right));
        let collapsed = arena.node(root).expect("collapsed root");
        assert!(collapsed.is_leaf);
        assert_eq!(collapsed.inodes.len(), 2);
        assert!(collapsed.children.is_empty());
        assert!(!arena.contains(left));
    }

    #[test]
    fn empty_non_root_rebalance_removes_node_and_repairs_parent() {
        let mut arena = NodeArena::new();
        let root = arena.alloc(false, 0, Vec::new(), None);
        let left = arena.alloc(true, 50, b"a", Some(root));
        let right = arena.alloc(true, 51, b"z", Some(root));
        arena.node_mut(root).unwrap().children = vec![left, right];
        arena.node_mut(root).unwrap().inodes = vec![branch_inode(b"a", 50), branch_inode(b"z", 51)];
        arena.node_mut(left).unwrap().inodes = vec![inode(b"a", b"1")];
        arena.node_mut(right).unwrap().inodes = vec![inode(b"z", b"2")];

        arena.node_mut(right).unwrap().unbalanced = true;
        arena.node_mut(right).unwrap().inodes.clear();
        let mut source = TestNodeSource::default();
        let mut sink = RecordingSink::default();
        arena
            .rebalance(right, 512, DEFAULT_FILL_PERCENT, &mut source, &mut sink)
            .unwrap();

        assert!(!arena.contains(right));
        let root_node = arena.node(root).expect("root");
        assert!(root_node.is_leaf);
        assert_eq!(root_node.inodes, vec![inode(b"a", b"1")]);
        assert!(root_node.children.is_empty());
    }

    #[test]
    fn arena_read_write_round_trips_page() {
        let mut arena = NodeArena::new();
        let id = arena.alloc(true, 60, b"apple", None);
        arena.node_mut(id).unwrap().inodes =
            vec![inode(b"apple", b"red"), inode(b"banana", b"yellow")];
        let node = arena.node(id).unwrap();
        let data = NodeData {
            is_leaf: node.is_leaf,
            pgid: node.pgid,
            inodes: node.inodes.clone(),
        };
        let mut bytes = vec![0_u8; 512];
        data.write_to_buffer(&mut bytes, 60, 0).unwrap();
        let decoded = NodeData::from_page_bytes(&bytes, Some(60)).unwrap();
        assert_eq!(decoded.inodes.len(), 2);
        let key = decoded
            .inodes
            .first()
            .map(|inode| inode.key().clone())
            .unwrap_or_default();
        let reader = arena.alloc(true, 0, Vec::new(), None);
        if let Some(node) = arena.node_mut(reader) {
            node.is_leaf = decoded.is_leaf;
            node.pgid = decoded.pgid;
            node.inodes = decoded.inodes;
            node.key = key;
        }
        let node = arena.node(reader).expect("read node");
        assert_eq!(node.pgid, 60);
        assert_eq!(node.key, b"apple");
        assert_eq!(node.get(b"banana").expect("banana").value(), b"yellow");
    }

    #[test]
    fn arena_state_queries_and_parent_map_track_live_nodes() {
        let mut arena = NodeArena::new();
        assert!(arena.is_empty());
        assert_eq!(arena.len(), 0);
        let root = arena.alloc(false, 0, Vec::new(), None);
        let leaf_a = arena.alloc(true, 0, b"a".to_vec(), Some(root));
        let leaf_b = arena.alloc(true, 0, b"b".to_vec(), Some(root));
        assert_eq!(arena.len(), 3);
        assert!(!arena.is_empty());
        let parents = arena.parent_map();
        assert_eq!(parents.get(&leaf_a), Some(&root));
        assert_eq!(parents.get(&leaf_b), Some(&root));
        assert!(!parents.contains_key(&root));
        assert_eq!(arena.first_key(leaf_a), b"a".to_vec());
        if let Some(node) = arena.node_mut(leaf_a) {
            node.inodes = vec![inode(b"k1", b"v1"), inode(b"k2", b"v2")];
        }
        assert_eq!(arena.first_key(leaf_a), b"k1".to_vec());
        arena.clear();
        assert!(arena.is_empty());
        assert_eq!(arena.len(), 0);
        assert!(arena.parent_map().is_empty());
        assert!(arena.node(root).is_none());
    }

    #[test]
    fn node_geometry_helpers_follow_the_node_kind_and_children() {
        let leaf = Node {
            is_leaf: true,
            inodes: vec![inode(b"a", b"1"), inode(b"b", b"2")],
            ..Node::default()
        };
        assert_eq!(leaf.min_keys(), 1);
        assert_eq!(leaf.num_children(), 2);
        let branch = Node {
            is_leaf: false,
            inodes: vec![inode(b"a", b""), inode(b"b", b""), inode(b"c", b"")],
            ..Node::default()
        };
        assert_eq!(branch.min_keys(), MIN_KEYS_PER_PAGE);
        assert_eq!(branch.num_children(), 3);
        let children = vec![
            NodeId::from_parts(0, 0),
            NodeId::from_parts(1, 0),
            NodeId::from_parts(2, 0),
        ];
        assert_eq!(leaf.child_at(&children, 0), None);
        assert_eq!(branch.child_at(&children, 1), Some(children[1]));
        assert_eq!(branch.child_at(&children, 3), None);
    }

    #[test]
    fn branch_capacity_and_leaf_groups_use_exact_page_budgets() {
        assert_eq!(branch_capacity(4096, 0.5), 127);
        assert_eq!(branch_capacity(4096, 1.0), 255);
        let inodes = vec![inode(b"k", b"v"); 4];
        let groups = NodeData::leaf_groups(&inodes, 64);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].len(), 2);
        assert_eq!(groups[1].len(), 2);
    }
}

#[cfg(test)]
mod remediation_tests {
    use super::*;

    fn leaf(arena: &mut NodeArena, pgid: PgId, keys: &[&[u8]]) -> NodeId {
        let id = arena.alloc(
            true,
            pgid,
            keys.first().copied().unwrap_or(&[]).to_vec(),
            None,
        );
        arena.node_mut(id).unwrap().inodes = keys
            .iter()
            .map(|key| Inode::new(0, 0, key.to_vec(), vec![b'v'; 16]))
            .collect();
        id
    }

    fn branch(arena: &mut NodeArena, children: &[NodeId]) -> NodeId {
        let root = arena.alloc(false, 1, Vec::new(), None);
        let mut entries: Vec<_> = children
            .iter()
            .map(|child| {
                let node = arena.node(*child).unwrap();
                let key = node
                    .inodes
                    .first()
                    .map(|inode| inode.key().to_vec())
                    .unwrap_or_else(|| node.key.clone());
                Inode::new(0, node.pgid, key, Vec::new())
            })
            .collect();
        entries.sort_by(|left, right| left.key().cmp(right.key()));
        let root_node = arena.node_mut(root).unwrap();
        root_node.inodes = entries;
        root_node.children = children.to_vec();
        for child in children {
            arena.node_mut(*child).unwrap().parent = Some(root);
        }
        root
    }

    #[test]
    fn merge_selects_key_adjacent_sibling_after_out_of_order_materialization() {
        let mut arena = NodeArena::new();
        let left = leaf(&mut arena, 40, &[b"a", b"b"]);
        let middle = leaf(&mut arena, 41, &[b"c", b"d"]);
        let right = leaf(&mut arena, 42, &[b"e", b"f"]);
        let root = branch(&mut arena, &[right, middle, left]);
        arena.node_mut(left).unwrap().key = b"a".to_vec();
        arena.node_mut(middle).unwrap().key = b"c".to_vec();
        arena.node_mut(right).unwrap().key = b"e".to_vec();
        arena.node_mut(middle).unwrap().unbalanced = true;
        let mut source = TestNodeSource::default();
        let mut sink = RecordingSink::default();
        arena
            .rebalance(middle, 512, DEFAULT_FILL_PERCENT, &mut source, &mut sink)
            .unwrap();
        assert!(!arena.contains(middle));
        assert!(arena.contains(left));
        assert!(arena.contains(right));
        assert_eq!(
            arena
                .node(left)
                .unwrap()
                .inodes
                .iter()
                .map(|i| i.key().to_vec())
                .collect::<Vec<_>>(),
            vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec(), b"d".to_vec()]
        );
        let parent = arena.node(root).unwrap();
        assert_eq!(
            parent
                .inodes
                .iter()
                .map(|i| i.key().to_vec())
                .collect::<Vec<_>>(),
            vec![b"a".to_vec(), b"e".to_vec()]
        );
    }

    #[test]
    fn merge_survivor_is_marked_for_rewrite_and_removed_page_returned_once() {
        let mut arena = NodeArena::new();
        let left = leaf(&mut arena, 40, &[b"a"]);
        let right = leaf(&mut arena, 41, &[b"c"]);
        let third = leaf(&mut arena, 42, &[b"e"]);
        let root = branch(&mut arena, &[left, right, third]);
        arena.node_mut(left).unwrap().key = b"a".to_vec();
        arena.node_mut(right).unwrap().key = b"c".to_vec();
        arena.node_mut(third).unwrap().key = b"e".to_vec();
        arena.node_mut(left).unwrap().spilled = false;
        arena.node_mut(left).unwrap().unbalanced = true;
        let mut source = TestNodeSource::default();
        let mut sink = RecordingSink::default();
        arena
            .rebalance(left, 1024, DEFAULT_FILL_PERCENT, &mut source, &mut sink)
            .unwrap();
        assert!(arena.node(left).unwrap().spilled);
        assert_eq!(sink.freed, vec![41]);
        assert!(!arena.contains(right));
        assert!(arena.contains(root));
    }

    #[test]
    fn root_collapse_returns_child_page_and_materializes_unsaved_child() {
        let mut arena = NodeArena::new();
        let root = arena.alloc(false, 30, Vec::new(), None);
        let child = leaf(&mut arena, 31, &[b"a"]);
        arena.node_mut(root).unwrap().inodes = vec![Inode::new(0, 31, b"a".to_vec(), Vec::new())];
        let mut source = TestNodeSource::default();
        source.map.insert(31, child);
        let mut sink = RecordingSink::default();
        arena.collapse_root(root, &mut source, &mut sink).unwrap();
        assert!(arena.node(root).unwrap().is_leaf);
        assert_eq!(arena.node(root).unwrap().key, Vec::<u8>::new());
        assert_eq!(sink.freed, vec![31]);
        assert!(!source.map.contains_key(&31));
        assert!(!arena.contains(child));
    }

    #[test]
    fn split_retains_linear_inode_capacity_and_order() {
        let mut arena = NodeArena::new();
        let id = arena.alloc(true, 7, Vec::new(), None);
        let n = 1024u32;
        arena.node_mut(id).unwrap().inodes = (0..n)
            .map(|i| Inode::new(0, 0, i.to_be_bytes().to_vec(), vec![i as u8; 500]))
            .collect();
        let mut splits = 0;
        let parts = arena.split_with_hook(id, 4096, 0.5, &mut || splits += 1);
        assert_eq!(parts[0], id);
        assert_eq!(splits + 1, parts.len());
        let parent = arena.node(id).unwrap().parent.unwrap();
        assert_eq!(arena.node(parent).unwrap().children, parts);
        let mut slots = 0;
        let mut index = 0u32;
        for part in parts {
            let node = arena.node(part).unwrap();
            assert_eq!(node.parent, Some(parent));
            if part != id {
                assert_eq!(node.key, index.to_be_bytes());
            }
            slots += node.inodes.capacity();
            for inode in &node.inodes {
                assert_eq!(inode.key().as_slice(), index.to_be_bytes());
                assert_eq!(inode.value().as_slice(), [index as u8; 500]);
                index += 1;
            }
        }
        assert_eq!(index, n);
        assert!(slots <= 2 * n as usize, "{slots} slots for {n} entries");
    }

    #[test]
    fn split_leaves_no_page_zero_separator_and_thresholds_match_fill() {
        let mut arena = NodeArena::new();
        let root = arena.alloc(true, 7, Vec::new(), None);
        arena.node_mut(root).unwrap().inodes = (0..10)
            .map(|index| Inode::new(0, 0, format!("key-{index:03}").into_bytes(), vec![b'v'; 64]))
            .collect();
        let ids = arena.split(root, 256, DEFAULT_FILL_PERCENT);
        assert!(ids.len() >= 2);
        let mut sink = RecordingSink::default();
        for id in &ids {
            arena.write_dirty_node(*id, &mut sink, 256).unwrap();
        }
        let parent = arena.node(root).unwrap().parent.unwrap();
        let parent_node = arena.node(parent).unwrap();
        assert!(!parent_node.inodes.is_empty());
        for inode in &parent_node.inodes {
            assert_ne!(inode.pgid(), 0);
        }

        let four = leaf(&mut arena, 60, &[b"a", b"b", b"c", b"d"]);
        assert_eq!(arena.split(four, 1024, DEFAULT_FILL_PERCENT), vec![four]);

        let make_case = |fill: f64| {
            let mut arena = NodeArena::new();
            let left = leaf(&mut arena, 40, &[b"a"]);
            let right = leaf(&mut arena, 41, &[b"z"]);
            let left_inodes = (0..12)
                .map(|index| Inode::new(0, 0, format!("k{index:02}").into_bytes(), vec![b'v'; 20]))
                .collect::<Vec<_>>();
            arena.node_mut(left).unwrap().inodes = left_inodes;
            let root = branch(&mut arena, &[left, right]);
            arena.node_mut(left).unwrap().key = b"k00".to_vec();
            arena.node_mut(left).unwrap().unbalanced = true;
            let mut source = TestNodeSource::default();
            let mut sink = RecordingSink::default();
            arena
                .rebalance(left, 1024, fill, &mut source, &mut sink)
                .unwrap();
            (
                arena.contains(right),
                arena.contains(left),
                arena.contains(root),
            )
        };
        let (low_right_survives, _, _) = make_case(0.1);
        let (high_right_survives, _, root_still) = make_case(1.0);
        assert!(low_right_survives);
        assert!(!high_right_survives);
        assert!(root_still);
    }
}

#[cfg(test)]
mod nodedata_tests {
    use super::*;

    #[test]
    fn put_get_del_ordered() {
        let mut n = NodeData {
            is_leaf: true,
            pgid: 3,
            ..Default::default()
        };
        n.put(b"b", b"b", b"2", 0, 0);
        n.put(b"a", b"a", b"1", 0, 0);
        n.put(b"c", b"c", b"3", 0, 0);
        assert_eq!(n.get(b"a").unwrap().value(), b"1");
        // replace
        n.put(b"a", b"a", b"9", 0, 0);
        assert_eq!(n.get(b"a").unwrap().value(), b"9");
        assert_eq!(n.inodes.len(), 3);
        // ordered
        let keys: Vec<&[u8]> = n.inodes.iter().map(|i| i.key().as_slice()).collect();
        assert_eq!(
            keys,
            vec![b"a".as_slice(), b"b".as_slice(), b"c".as_slice()]
        );
        // delete present + absent
        n.del(b"b");
        assert!(n.get(b"b").is_none());
        n.del(b"zz"); // no-op
        assert_eq!(n.inodes.len(), 2);
    }

    #[test]
    fn leaf_page_write_read_roundtrip() {
        let mut n = NodeData {
            is_leaf: true,
            pgid: 3,
            ..Default::default()
        };
        n.put(b"apple", b"apple", b"red", 0, 0);
        n.put(b"banana", b"banana", b"yellow", 0, 0);
        n.put(b"cherry", b"cherry", b"darkred", 0, 1); // bucket flag
        let mut buf = vec![0u8; 4096];
        n.write_to_buffer(&mut buf, 3, 0).unwrap();
        let checked = NodeData::from_page_bytes(&buf, Some(3)).unwrap();
        assert_eq!(checked.inodes.len(), 3);
        assert_eq!(checked.get(b"banana").unwrap().value(), b"yellow");
        assert_eq!(checked.get(b"cherry").unwrap().flags(), 1);
        assert_eq!(checked.get(b"apple").unwrap().value(), b"red");
    }

    #[test]
    fn branch_page_write_read_roundtrip() {
        let mut n = NodeData {
            is_leaf: false,
            pgid: 5,
            ..Default::default()
        };
        n.put(b"m", b"m", b"", 10, 0);
        n.put(b"t", b"t", b"", 20, 0);
        let mut buf = vec![0u8; 4096];
        n.write_to_buffer(&mut buf, 5, 0).unwrap();
        let checked = NodeData::from_page_bytes(&buf, Some(5)).unwrap();
        assert_eq!(checked.get(b"m").unwrap().pgid(), 10);
        assert_eq!(checked.get(b"t").unwrap().pgid(), 20);
    }

    #[test]
    fn checked_page_decoder_survives_deterministic_fuzz_mutations() {
        let mut page_data = NodeData {
            is_leaf: true,
            pgid: 3,
            ..Default::default()
        };
        page_data.put(b"apple", b"apple", b"red", 0, 0);
        page_data.put(b"banana", b"banana", b"yellow", 0, 1);
        let mut buf = vec![0u8; 4096];
        page_data.write_to_buffer(&mut buf, 3, 0).unwrap();

        let mut seed = 0x5eed_1234u32;
        for _ in 0..2_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let offset = (seed >> 8) as usize % buf.len();
            let mut corrupt = buf.clone();
            corrupt[offset] ^= 0xa5;
            // The important contract is panic-free rejection/acceptance on
            // bounded input; malformed results must be an explicit error.
            let _ = NodeData::from_page_bytes(&corrupt, Some(3));
        }
    }
}

#[cfg(test)]
#[path = "../tests/reference/node.rs"]
mod node_observations;
