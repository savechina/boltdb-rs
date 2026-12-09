use crate::common::inode::Inode;
use crate::node::{MIN_KEYS_PER_PAGE, Node, NodeArena, NodeId, split_node_index};

#[kani::proof]
#[kani::unwind(8)]
fn split_index_is_bounded() {
    let count: u8 = kani::any();
    let threshold: usize = kani::any();
    kani::assume(count <= 4);
    kani::assume(threshold <= 128);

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
    let split = split_node_index(&node, threshold);
    assert!(split <= node.inodes.len().saturating_sub(MIN_KEYS_PER_PAGE));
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

/// A live target plus a live child is enough for root collapse: the child is
/// released and the target remains live. Grandchild reparenting is exercised
/// by the node unit tests; the nested-vector path exceeds Kani's memory bound.
#[kani::proof]
#[kani::unwind(4)]
fn live_handle_adopt_releases_child() {
    let mut arena = NodeArena::new();
    let target = arena.alloc(true, 1, Vec::<u8>::new(), None);
    let child = arena.alloc(true, 2, Vec::<u8>::new(), Some(target));

    arena.adopt_fields(target, child);

    assert!(arena.contains(target));
    assert!(!arena.contains(child));
    core::mem::forget(arena);
}
