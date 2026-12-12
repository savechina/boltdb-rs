//! Node layer: arena-owned live B+tree nodes and the ordered spill payload.
//! Put/get/delete and cursor traversal already use live nodes; the commit
//! spill boundary still consumes staged ordered data until T097-T099 land.

// The arena/split/rebalance API is the Phase-14 spill boundary; its mechanics
// are unit-gated now and integrated by T097-T099.
#![allow(dead_code)]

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

/// bbolt keeps at least two entries on each non-root page after a split.
pub(crate) const MIN_KEYS_PER_PAGE: usize = 2;
pub(crate) const DEFAULT_FILL_PERCENT: f32 = 0.5;
const MIN_FILL_PERCENT: f32 = 0.1;
const MAX_FILL_PERCENT: f32 = 1.0;

/// Stable handle for a node stored in [`NodeArena`].
///
/// The generation makes stale handles detectable after an arena node is
/// removed by rebalancing or root collapse.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct NodeId {
    index: u32,
    generation: u32,
}

impl NodeId {
    /// Construct a handle for Kani/congruence tests that need to exercise
    /// bounds and stale-generation paths without exposing fields publicly.
    #[cfg(any(test, kani))]
    pub(crate) fn from_parts(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }
}

#[derive(Debug)]
struct NodeSlot {
    node: Option<Node>,
    generation: u32,
}

/// A mutable B+tree node whose parent/children are arena handles.
#[derive(Clone, Debug, Default)]
pub(crate) struct Node {
    pub is_leaf: bool,
    pub pgid: PgId,
    pub key: Vec<u8>,
    /// Separator this node occupied in its parent when materialized/split.
    pub parent_key: Vec<u8>,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub inodes: Vec<Inode>,
    pub unbalanced: bool,
    pub spilled: bool,
}

/// Generational slab backing a transaction-local B+tree.
#[derive(Debug, Default)]
pub(crate) struct NodeArena {
    node_slots: Vec<NodeSlot>,
    free: Vec<usize>,
}

/// Commit operations required by [`NodeArena::spill`]. The sink owns the page
/// allocator, freelist, and durable-page writer so the tree layer remains
/// independent of transaction/storage state.
pub(crate) trait SpillSink {
    fn allocate(&mut self, count: usize) -> PgId;
    fn write(&mut self, pgid: PgId, data: &NodeData) -> crate::Result<()>;
    fn free(&mut self, pgid: PgId) -> crate::Result<()>;
}

impl NodeArena {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn len(&self) -> usize {
        self.node_slots
            .iter()
            .filter(|node_slot| node_slot.node.is_some())
            .count()
    }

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
            let node_slot = &mut self.node_slots[index];
            let generation = node_slot.generation;
            node_slot.node = Some(node);
            return NodeId {
                index: index as u32,
                generation,
            };
        }

        let index = self.node_slots.len();
        let generation = 0;
        self.node_slots.push(NodeSlot {
            node: Some(node),
            generation,
        });
        NodeId {
            index: index as u32,
            generation,
        }
    }

    pub(crate) fn contains(&self, id: NodeId) -> bool {
        self.slot(id)
            .map(|node_slot| node_slot.node.is_some())
            .unwrap_or(false)
    }

    fn slot(&self, id: NodeId) -> Option<&NodeSlot> {
        self.node_slots
            .get(id.index as usize)
            .filter(|node_slot| node_slot.generation == id.generation)
    }

    pub(crate) fn node(&self, id: NodeId) -> Option<&Node> {
        self.slot(id).and_then(|node_slot| node_slot.node.as_ref())
    }

    pub(crate) fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        let generation = self.node_slots.get(id.index as usize)?.generation;
        if generation != id.generation {
            return None;
        }
        self.node_slots[id.index as usize].node.as_mut()
    }

    /// Clear a node's slot and invalidate every previously returned handle.
    pub(crate) fn release(&mut self, id: NodeId) -> Option<Node> {
        let generation = self.node_slots.get(id.index as usize)?.generation;
        if generation != id.generation {
            return None;
        }
        let node_slot = &mut self.node_slots[id.index as usize];
        let node = node_slot.node.take()?;
        node_slot.generation = node_slot.generation.wrapping_add(1);
        self.free.push(id.index as usize);
        Some(node)
    }

    /// Copy all fields of `child` into `target` and reparent the child's
    /// children. This is the arena equivalent of bbolt's root collapse.
    pub(crate) fn adopt_fields(&mut self, target: NodeId, child: NodeId) {
        let Some(mut child_node) = self.release(child) else {
            return;
        };
        let grandchildren = core::mem::take(&mut child_node.children);
        let child_is_leaf = child_node.is_leaf;
        let child_inodes = core::mem::take(&mut child_node.inodes);

        let Some(node) = self.node_mut(target) else {
            return;
        };
        node.is_leaf = child_is_leaf;
        node.inodes = child_inodes;
        node.children = grandchildren;
        node.unbalanced = false;
        // Collapsing a root changes the durable page payload. Mark it dirty so
        // spill allocates a COW page instead of reusing the stale root.
        node.spilled = true;

        let targets = core::mem::take(&mut node.children);
        for grandchild in &targets {
            if let Some(grandchild_node) = self.node_mut(*grandchild) {
                grandchild_node.parent = Some(target);
            }
        }
        if let Some(node) = self.node_mut(target) {
            node.children = targets;
        }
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
    pub(crate) fn size_less_than(&self, limit: usize) -> bool {
        let mut size = PAGE_HEADER_SIZE;
        for inode in &self.inodes {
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
        debug_assert!(!old_key.is_empty(), "put: zero-length old key");
        debug_assert!(!new_key.is_empty(), "put: zero-length new key");
        let index = self
            .inodes
            .binary_search_by(|inode| inode.key().as_slice().cmp(old_key))
            .unwrap_or_else(|index| index);
        let exact = index < self.inodes.len() && self.inodes[index].key().as_slice() == old_key;
        if !exact {
            self.inodes.insert(index, Inode::default());
        }
        let inode = &mut self.inodes[index];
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
            .map(|index| &self.inodes[index])
    }

    pub(crate) fn child_at(&self, children: &[NodeId], index: usize) -> Option<NodeId> {
        if self.is_leaf {
            return None;
        }
        children.get(index).copied()
    }

    pub(crate) fn child_index(&self, child_key: &[u8]) -> usize {
        self.inodes
            .partition_point(|inode| inode.key().as_slice() < child_key)
    }

    pub(crate) fn num_children(&self) -> usize {
        self.inodes.len()
    }
}

impl NodeArena {
    fn child_position(&self, parent: NodeId, child: NodeId) -> Option<usize> {
        self.node(parent)?
            .children
            .iter()
            .position(|candidate| *candidate == child)
    }

    pub(crate) fn next_sibling(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.node(id)?.parent?;
        let position = self.child_position(parent, id)?;
        let parent_node = self.node(parent)?;
        if position + 1 >= parent_node.children.len() {
            return None;
        }
        Some(parent_node.children[position + 1])
    }

    pub(crate) fn prev_sibling(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.node(id)?.parent?;
        let position = self.child_position(parent, id)?;
        if position == 0 {
            return None;
        }
        Some(self.node(parent)?.children[position - 1])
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
        fill_percent: f32,
    ) -> (NodeId, Option<NodeId>) {
        let node = self
            .node(id)
            .unwrap_or_else(|| panic!("split: stale node handle {id:?}"));
        let min_keys = node.min_keys();
        if node.inodes.len() <= min_keys * 2 || node.size_less_than(page_size) {
            return (id, None);
        }

        let fill = fill_percent.clamp(MIN_FILL_PERCENT, MAX_FILL_PERCENT);
        let threshold = (page_size as f32 * fill) as usize;
        let inode_count = self
            .node(id)
            .expect("split: node disappeared while splitting")
            .inodes
            .len();
        let split_index = split_node_index(
            self.node(id)
                .expect("split: node disappeared while splitting"),
            threshold,
        );
        let minimum = self
            .node(id)
            .map(|node| node.min_keys())
            .unwrap_or(MIN_KEYS_PER_PAGE);
        let split_index = split_index.clamp(minimum, inode_count.saturating_sub(minimum));

        let parent = match self.node(id).expect("split: stale parent").parent {
            Some(parent) => parent,
            None => {
                let root = self.alloc(false, 0, Vec::new(), None);
                if let Some(node) = self.node_mut(id) {
                    node.parent = Some(root);
                }
                let child_key = self
                    .node(id)
                    .map(|node| {
                        if node.key.is_empty() {
                            node.inodes
                                .first()
                                .map(|inode| inode.key().clone())
                                .unwrap_or_default()
                        } else {
                            node.key.clone()
                        }
                    })
                    .unwrap_or_default();
                if let Some(node) = self.node_mut(id) {
                    node.parent_key = child_key.clone();
                }
                if let Some(parent) = self.node_mut(root) {
                    parent.children.push(id);
                    parent.put(&child_key, &child_key, &[], 0, 0);
                }
                root
            }
        };

        let is_leaf = self.node(id).expect("split: stale node").is_leaf;
        let next = self.alloc(is_leaf, 0, Vec::new(), Some(parent));
        let next_inodes = self
            .node_mut(id)
            .expect("split: stale node")
            .inodes
            .split_off(split_index);
        let next_children = if is_leaf {
            Vec::new()
        } else {
            self.node_mut(id)
                .expect("split: stale node")
                .children
                .split_off(split_index)
        };

        let next_key = next_inodes
            .first()
            .map(|inode| inode.key().clone())
            .unwrap_or_default();
        if let Some(next_node) = self.node_mut(next) {
            next_node.inodes = next_inodes;
            next_node.key = next_key.clone();
            next_node.parent_key = next_key.clone();
            next_node.spilled = true;
        }
        if let Some(key) = self.node(next).map(|node| node.key.clone()) {
            if let Some(parent_node) = self.node_mut(parent) {
                parent_node.put(&key, &key, &[], 0, 0);
            }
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
                .position(|candidate| *candidate == id)
                .unwrap_or(parent_node.children.len());
            parent_node.children.insert(position + 1, next);
        }
        (id, Some(next))
    }

    pub(crate) fn split(&mut self, id: NodeId, page_size: usize, fill_percent: f32) -> Vec<NodeId> {
        let mut nodes = Vec::new();
        let mut current = Some(id);
        while let Some(node_id) = current {
            let (left, right) = self.split_node_id(node_id, page_size, fill_percent);
            nodes.push(left);
            current = right;
        }
        if nodes.len() > 1 {
            if let Some(parent) = self.node(id).and_then(|node| node.parent) {
                if let Some(parent_node) = self.node_mut(parent) {
                    parent_node.spilled = true;
                }
            }
        }
        nodes
    }

    #[allow(clippy::expect_used)]
    // INVARIANT: `rebalance` is called with a live parent that still contains
    // the child; the sibling existence check below proves the later `expect`.
    pub(crate) fn rebalance(&mut self, id: NodeId, page_size: usize) {
        if !self.node(id).map(|node| node.unbalanced).unwrap_or(false) {
            return;
        }
        if let Some(node) = self.node_mut(id) {
            node.unbalanced = false;
        }

        let Some(node) = self.node(id) else {
            return;
        };
        let threshold = (page_size as f32 * DEFAULT_FILL_PERCENT / 2.0) as usize;
        if node.size() > threshold && node.inodes.len() > node.min_keys() {
            return;
        }

        let Some(parent) = node.parent else {
            if !node.is_leaf && node.inodes.len() == 1 {
                let child = node.children[0];
                self.adopt_fields(id, child);
            }
            return;
        };

        if node.inodes.is_empty() {
            if let Some(node_key) = self.node(id).map(|node| node.key.clone()) {
                if let Some(parent_node) = self.node_mut(parent) {
                    parent_node.del(&node_key);
                }
            }
            self.remove_child(parent, id);
            self.release(id);
            self.rebalance(parent, page_size);
            return;
        }

        debug_assert!(
            self.node(parent)
                .map(|parent| parent.children.len() > 1)
                .unwrap_or(false),
            "rebalance: parent must have at least two children"
        );

        let position = self
            .child_position(parent, id)
            .expect("rebalance: node missing from parent");
        let sibling = if position == 0 {
            self.next_sibling(id)
        } else {
            self.prev_sibling(id)
        };
        let Some(_) = sibling else {
            return;
        };
        let (left, right) = if position == 0 {
            (id, sibling.expect("checked above"))
        } else {
            (sibling.expect("checked above"), id)
        };

        let right_children = self
            .node(right)
            .map(|node| node.children.clone())
            .unwrap_or_default();
        for child in right_children {
            if let Some(Some(old_parent)) = self.node(child).map(|node| node.parent) {
                self.remove_child(old_parent, child);
            }
            if let Some(child_node) = self.node_mut(child) {
                child_node.parent = Some(left);
            }
            if let Some(left_node) = self.node_mut(left) {
                left_node.children.push(child);
            }
        }

        let right_inodes = self
            .node(right)
            .map(|node| node.inodes.clone())
            .unwrap_or_default();
        // The parent separator is the node's key as read (its original first
        // key), not the post-delete first inode. Deleting by the latter leaves
        // a stale separator pointing at a released sibling.
        let right_key = self.node(right).map(|node| {
            if node.key.is_empty() {
                node.parent_key.clone()
            } else {
                node.key.clone()
            }
        });
        if let Some(left_node) = self.node_mut(left) {
            left_node.inodes.extend(right_inodes);
            left_node.unbalanced = true;
        }
        if let Some(right_key) = right_key {
            if let Some(parent_node) = self.node_mut(parent) {
                parent_node.del(&right_key);
            }
        }
        self.remove_child(parent, right);
        self.release(right);
        self.rebalance(parent, page_size);
    }

    /// Recursively mark a node and its descendants free. Returns every
    /// non-zero page id removed from the arena, without mutating a freelist.
    pub(crate) fn free(&mut self, id: NodeId) -> Vec<PgId> {
        let Some(node) = self.release(id) else {
            return Vec::new();
        };
        let mut freed = Vec::new();
        if node.pgid != 0 {
            freed.push(node.pgid);
        }
        for child in node.children {
            freed.extend(self.free(child));
        }
        freed
    }

    /// Copy key/value bytes out of any page-backed reference. Inodes in this
    /// arena are already owned, so this preserves bbolt's invariant without
    /// depending on mmap lifetime.
    pub(crate) fn dereference(&mut self, id: NodeId) {
        let Some(node) = self.node_mut(id) else {
            return;
        };
        node.key = node.key.clone();
        let mut inodes = node.inodes.clone();
        for inode in &mut inodes {
            inode.set_key(inode.key().clone());
            inode.set_value(inode.value().clone());
        }
        if let Some(node) = self.node_mut(id) {
            node.inodes = inodes;
        }
        let children = self.node(id).map(|node| node.children.clone());
        if let Some(children) = children {
            for child in children {
                self.dereference(child);
            }
        }
    }

    pub(crate) fn parent_map(&self) -> HashMap<NodeId, NodeId> {
        self.node_slots
            .iter()
            .enumerate()
            .filter_map(|(index, node_slot)| {
                let id = NodeId {
                    index: index as u32,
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

    fn set_child_page(
        &mut self,
        parent: NodeId,
        old_key: &[u8],
        new_key: &[u8],
        pgid: PgId,
    ) -> bool {
        let Some(parent_node) = self.node_mut(parent) else {
            return false;
        };
        parent_node.put(old_key, new_key, &[], pgid, 0);
        parent_node.spilled = true;
        true
    }

    fn is_dirty(&self, id: NodeId) -> bool {
        self.node(id).map(|node| node.spilled).unwrap_or(false)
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
            // A split installs a zero-page placeholder in the parent before
            // the child is written. If the same separator appears twice,
            // collapse it onto the live child page.
            let mut unique: Vec<Inode> = Vec::with_capacity(node.inodes.len());
            for inode in node.inodes.drain(..) {
                if let Some(previous) = unique.last_mut() {
                    if previous.key() == inode.key() {
                        if previous.pgid() == 0 && inode.pgid() != 0 {
                            *previous = inode;
                        }
                        continue;
                    }
                }
                unique.push(inode);
            }
            node.inodes = unique;
        }
        let Some(node) = self.node(id) else {
            return Ok(());
        };
        let old_pgid = node.pgid;
        let data = NodeData {
            is_leaf: node.is_leaf,
            pgid: node.pgid,
            inodes: node.inodes.clone(),
        };

        let new_pgid = sink.allocate(data.page_count(page_size));
        if old_pgid != 0 && old_pgid != new_pgid {
            sink.free(old_pgid)?;
        }
        if let Some(node) = self.node_mut(id) {
            node.pgid = new_pgid;
            node.spilled = false;
        }
        sink.write(new_pgid, &data)?;

        if let Some(parent) = self.node(id).and_then(|node| node.parent) {
            let (old_key, new_key) = self
                .node(id)
                .map(|node| {
                    let first = node
                        .inodes
                        .first()
                        .map(|inode| inode.key().clone())
                        .unwrap_or_default();
                    let old = if node.parent_key.is_empty() {
                        first.clone()
                    } else {
                        node.parent_key.clone()
                    };
                    // An emptied leaf has no new separator; keep the parent's
                    // existing key instead of writing a zero-length key.
                    let new = if first.is_empty() { old.clone() } else { first };
                    (old, new)
                })
                .unwrap_or_default();
            self.set_child_page(parent, &old_key, &new_key, new_pgid);
            if let Some(node) = self.node_mut(id) {
                node.key = new_key.clone();
                node.parent_key = new_key;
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
        fill_percent: f32,
        sink: &mut impl SpillSink,
    ) -> crate::Result<PgId> {
        self.spill_node(root, page_size, fill_percent, sink)?;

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
    pub(crate) fn rebalance_all(&mut self, id: NodeId, page_size: usize) {
        let children = match self.node(id) {
            Some(node) => node.children.clone(),
            None => return,
        };
        for child in children {
            if self.node(child).is_some() {
                self.rebalance_all(child, page_size);
            }
        }
        if self.node(id).is_some() {
            self.rebalance(id, page_size);
        }
    }

    fn spill_node(
        &mut self,
        id: NodeId,
        page_size: usize,
        fill_percent: f32,
        sink: &mut impl SpillSink,
    ) -> crate::Result<()> {
        let children = self
            .node(id)
            .map(|node| node.children.clone())
            .unwrap_or_default();
        for child in children {
            self.spill_node(child, page_size, fill_percent, sink)?;
        }

        // Deletions mark leaves unbalanced; resolve merges/removals before
        // deciding whether this node still exists and needs writing.
        if self.node(id).map(|node| node.unbalanced).unwrap_or(false) {
            self.rebalance(id, page_size);
            if self.node(id).is_none() {
                return Ok(());
            }
        }

        if self.is_dirty(id) {
            let had_parent = self
                .node(id)
                .map(|node| node.parent.is_some())
                .unwrap_or(false);
            let split_ids = self.split(id, page_size, fill_percent);
            for split_id in split_ids {
                self.write_dirty_node(split_id, sink, page_size)?;
            }

            // A root split creates its branch parent while splitting the old
            // root. Spill it through the normal path so it can itself split
            // into multiple branch pages and create a deeper root.
            if !had_parent {
                if let Some(parent) = self.node(id).and_then(|node| node.parent) {
                    self.spill_node(parent, page_size, fill_percent, sink)?;
                }
            }
        }
        Ok(())
    }

    /// Build a fresh multi-level tree from page-sized leaf payloads. Nodes stay
    /// dirty so the normal spill path allocates and writes every page.
    #[allow(clippy::expect_used)]
    // INVARIANT: callers pass at least one leaf, so every level is non-empty.
    pub(crate) fn build_tree(
        &mut self,
        leaves: Vec<NodeData>,
        page_size: usize,
        fill_percent: f32,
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

pub(crate) fn branch_capacity(page_size: usize, fill_percent: f32) -> usize {
    let fill = fill_percent.clamp(MIN_FILL_PERCENT, MAX_FILL_PERCENT);
    let threshold = (page_size as f32 * fill) as usize;
    (threshold.saturating_sub(PAGE_HEADER_SIZE) / BRANCH_PAGE_ELEMENT_SIZE).max(MIN_KEYS_PER_PAGE)
}

pub(crate) fn split_node_index(node: &Node, threshold: usize) -> usize {
    let mut index = 0;
    let mut size = PAGE_HEADER_SIZE;
    let element_size = node.page_element_size();
    for position in 0..node.inodes.len().saturating_sub(MIN_KEYS_PER_PAGE) {
        index = position;
        let inode = &node.inodes[position];
        let element = element_size + inode.key().len() + inode.value().len();
        if position >= MIN_KEYS_PER_PAGE && size + element > threshold {
            break;
        }
        size += element;
    }
    index
}

/// Owned in-memory node payload (data-model.md): leaf/branch flag, page id,
/// and ordered inodes. Structure (parent/child) lives in the tx staging map.
#[derive(Clone, Debug, Default)]
pub(crate) struct NodeData {
    pub is_leaf: bool,
    pub pgid: PgId,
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
        let exact = index < self.inodes.len() && self.inodes[index].key().as_slice() == old_key;
        if !exact {
            self.inodes.insert(index, Inode::default());
        }
        let inode = &mut self.inodes[index];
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
            .map(|i| &self.inodes[i])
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
        let mut inodes = Vec::with_capacity(count);

        for index in 0..count {
            let base = PAGE_HEADER_SIZE
                .checked_add(index.checked_mul(element_size).ok_or(Error::Invalid)?)
                .ok_or(Error::Invalid)?;
            let element_end = base.checked_add(element_size).ok_or(Error::Invalid)?;
            if element_end > buffer.len() {
                return Err(Error::Invalid);
            }
            // Leaf layout is {flags,pos,ksize,vsize}; branch layout is
            // {pos,ksize,pgid}, so the first two field offsets differ.
            let (pos, ksize) = if is_leaf {
                (
                    read_u32(buffer, base + LEAF_ELEM_POS_OFFSET)? as usize,
                    read_u32(buffer, base + LEAF_ELEM_KSIZE_OFFSET)? as usize,
                )
            } else {
                (
                    read_u32(buffer, base + BRANCH_ELEM_POS_OFFSET)? as usize,
                    read_u32(buffer, base + BRANCH_ELEM_KSIZE_OFFSET)? as usize,
                )
            };
            let data_start = base.checked_add(pos).ok_or(Error::Invalid)?;
            if data_start < cursor || data_start < element_end {
                return Err(Error::Invalid);
            }
            let key_end = data_start.checked_add(ksize).ok_or(Error::Invalid)?;
            if key_end > buffer.len() || ksize == 0 {
                return Err(Error::Invalid);
            }

            if is_leaf {
                let flags = read_u32(buffer, base)?;
                let vsize = read_u32(buffer, base + LEAF_ELEM_VSIZE_OFFSET)? as usize;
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
                let pgid = read_u64(buffer, base + BRANCH_ELEM_PGID_OFFSET)?;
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
        if value.len() < BUCKET_HEADER_SIZE || header.root_page() != 0 {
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
        let data = Self::from_page_bytes(&value[BUCKET_HEADER_SIZE..], Some(0))?;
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
        let size = self.serialized_size();
        if size > page_size {
            size.div_ceil(page_size)
        } else {
            1
        }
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
            if base.checked_add(elemsize).ok_or(Error::Invalid)? > buffer.len() {
                return Err(Error::Invalid);
            }
            if self.is_leaf {
                put_u32(buffer, base + LEAF_ELEM_FLAGS_OFFSET, item.flags())?;
                put_u32(buffer, base + LEAF_ELEM_POS_OFFSET, pos)?;
                put_u32(
                    buffer,
                    base + LEAF_ELEM_KSIZE_OFFSET,
                    u32::try_from(item.key().len()).map_err(|_| Error::Invalid)?,
                )?;
                put_u32(
                    buffer,
                    base + LEAF_ELEM_VSIZE_OFFSET,
                    u32::try_from(item.value().len()).map_err(|_| Error::Invalid)?,
                )?;
            } else {
                put_u32(buffer, base + BRANCH_ELEM_POS_OFFSET, pos)?;
                put_u32(
                    buffer,
                    base + BRANCH_ELEM_KSIZE_OFFSET,
                    u32::try_from(item.key().len()).map_err(|_| Error::Invalid)?,
                )?;
                put_u64(buffer, base + BRANCH_ELEM_PGID_OFFSET, item.pgid())?;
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

        let last_parent_key = parent_node
            .inodes
            .last()
            .map(|inode| inode.key().clone())
            .expect("split parent has sibling keys");
        let sibling = *nodes
            .iter()
            .find(|node_id| {
                arena
                    .node(**node_id)
                    .map(|node| node.key == last_parent_key)
                    .unwrap_or(false)
            })
            .expect("parent points to a split sibling");
        let sibling_node = arena.node(sibling).expect("sibling node");
        assert_eq!(sibling_node.parent, Some(parent));
        assert!(
            original.inodes[0].key() < sibling_node.inodes[0].key(),
            "split preserves entry order"
        );
        assert_eq!(
            parent_node.inodes.last().map(|inode| inode.key().clone()),
            Some(sibling_node.key.clone())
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
        arena.rebalance(left, 512);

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
        arena.rebalance(right, 512);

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
        arena.dereference(reader);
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
