use crate::common::PgId;
use crate::common::inode::Inode;
use crate::common::page::{LEAF_PAGE_ELEMENT_SIZE, PAGE_HEADER_SIZE};
use crate::node::{
    MIN_KEYS_PER_PAGE, Node, NodeArena, NodeData, NodeId, NodeSource, SpillSink, split_node_index,
};

struct KaniSource;

impl NodeSource for KaniSource {
    fn materialize(
        &mut self,
        _arena: &mut NodeArena,
        _parent: NodeId,
        _pgid: PgId,
    ) -> crate::Result<Option<NodeId>> {
        Ok(None)
    }

    fn evict(&mut self, _pgid: PgId) {}
}

struct KaniSink {
    freed: Option<PgId>,
}

impl SpillSink for KaniSink {
    fn allocate(&mut self, _count: usize) -> crate::Result<PgId> {
        Ok(0)
    }

    fn write(&mut self, _pgid: PgId, _data: &NodeData) -> crate::Result<()> {
        Ok(())
    }

    fn free(&mut self, pgid: PgId) -> crate::Result<()> {
        assert!(self.freed.replace(pgid).is_none());
        Ok(())
    }
}

#[kani::proof]
#[kani::unwind(10)]
fn split_index_is_bounded() {
    let count: u8 = kani::any();
    let threshold = usize::from(kani::any::<u8>());
    kani::assume(count <= 7);

    let mut inodes = Vec::new();
    let mut index = 0_u8;
    while index < count {
        inodes.push(Inode::new(0, 0, vec![b'a' + index], vec![b'v' + index]));
        index += 1;
    }
    let node = Node {
        is_leaf: true,
        inodes,
        ..Default::default()
    };
    let split = split_node_index(&node.inodes, node.page_element_size(), threshold);
    let n = usize::from(count);
    let limit = n.saturating_sub(MIN_KEYS_PER_PAGE);
    assert!(split <= limit);
    if n > 2 * MIN_KEYS_PER_PAGE {
        assert!(split >= MIN_KEYS_PER_PAGE);
    }
    // One key byte and one value byte per element. On exhaustion bbolt
    // returns the last index visited, even when the whole prefix fits.
    let fit = threshold.saturating_sub(PAGE_HEADER_SIZE) / (LEAF_PAGE_ELEMENT_SIZE + 2);
    let expected = fit.max(MIN_KEYS_PER_PAGE).min(limit.saturating_sub(1));
    assert!(split == expected);
}

#[kani::proof]
fn stale_handle_is_rejected_after_release() {
    let mut arena = NodeArena::new();
    let first = arena.alloc(true, 10, b"a", None);
    let second = arena.alloc(true, 11, b"b", None);
    assert!(first != second);
    assert!(arena.contains(first));
    let released = arena.release(first);
    assert!(released.is_some());
    core::mem::forget(released);
    assert!(!arena.contains(first));
    assert!(arena.node(first).is_none());
    assert!(arena.node_mut(first).is_none());
    core::mem::forget(arena);
}

#[kani::proof]
fn out_of_bounds_handle_is_rejected() {
    let mut arena = NodeArena::new();
    let live = arena.alloc(true, 10, b"a", None);
    let index: u32 = kani::any();
    kani::assume(index as usize > 0);
    let out_of_bounds = NodeId::from_parts(index, 0);
    assert!(!arena.contains(out_of_bounds));
    assert!(arena.node(out_of_bounds).is_none());
    assert!(arena.node_mut(out_of_bounds).is_none());
    let wrong_generation = NodeId::from_parts(0, 1);
    assert!(!arena.contains(wrong_generation));
    assert!(arena.contains(live));
    core::mem::forget(arena);
}

/// A live branch target plus a lone child is enough for root collapse: the
/// child is released and the target becomes the collapsed root.
#[kani::proof]
#[kani::unwind(4)]
fn live_handle_collapse_releases_child() {
    let mut arena = NodeArena::new();
    let target = arena.alloc(false, 1, Vec::<u8>::new(), None);
    let child = arena.alloc(true, 2, b"a".to_vec(), Some(target));
    if let Some(target_node) = arena.node_mut(target) {
        target_node.inodes = vec![Inode::new(0, 2, b"a".to_vec(), Vec::new())];
        target_node.children = vec![child];
    }
    let value = kani::any::<u8>();
    if let Some(leaf) = arena.node_mut(child) {
        leaf.inodes = vec![Inode::new(0, 0, vec![b'a'], vec![value])];
    }
    let mut source = KaniSource;
    let mut sink = KaniSink { freed: None };

    assert!(arena.collapse_root(target, &mut source, &mut sink).is_ok());

    assert!(arena.contains(target));
    assert!(arena.node(target).is_some_and(|node| {
        node.is_leaf
            && node.children.is_empty()
            && node.inodes.len() == 1
            && node.inodes[0].key().as_slice() == b"a"
            && node.inodes[0].value().as_slice() == [value]
    }));
    assert!(sink.freed == Some(2));
    assert!(!arena.contains(child));
    core::mem::forget(arena);
}
