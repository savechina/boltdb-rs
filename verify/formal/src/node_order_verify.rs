//! Verus proof of the ordering and split-partition invariants used by the
//! B+tree node layer.
//!
//! bbolt stores inodes in ascending lexicographic key order and splits an
//! ordered node into a left prefix and a right suffix. The proof below
//! establishes that the byte comparator is total/reflexive, that splitting an
//! ordered sequence preserves flat order, and that every left key is <= every
//! right key. The production `split_node_index` is pinned to the executable
//! mirror by the plain-cargo tests in `src/formal_pin.rs`.

#![allow(unused_imports)]
#![allow(dead_code)]
use vstd::assert_seqs_equal;
use vstd::prelude::*;

verus! {

/// Lexicographic comparison of byte keys, matching Rust's `[u8]::cmp`.
pub open spec fn bytes_le(a: Seq<u8>, b: Seq<u8>) -> bool
    decreases a.len() + b.len(),
{
    if a.len() == 0 {
        true
    } else if b.len() == 0 {
        false
    } else if a[0] < b[0] {
        true
    } else if b[0] < a[0] {
        false
    } else {
        bytes_le(a.subrange(1, a.len() as int), b.subrange(1, b.len() as int))
    }
}

/// A sequence of keys is sorted when every earlier key is <= every later key.
pub open spec fn sorted_keys(keys: Seq<Seq<u8>>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < keys.len() ==> bytes_le(keys[i], keys[j])
}

/// The left prefix of a node split.
pub open spec fn left_part(keys: Seq<Seq<u8>>, split: int) -> Seq<Seq<u8>> {
    keys.subrange(0, split)
}

/// The right suffix of a node split.
pub open spec fn right_part(keys: Seq<Seq<u8>>, split: int) -> Seq<Seq<u8>> {
    keys.subrange(split, keys.len() as int)
}

/// Lexicographic byte order is reflexive.
pub proof fn lemma_bytes_le_refl(a: Seq<u8>)
    ensures
        bytes_le(a, a),
    decreases a.len(),
{
    if a.len() > 0 {
        lemma_bytes_le_refl(a.subrange(1, a.len() as int));
    }
}

/// Lexicographic byte order is total: for any two keys one is <= the other.
pub proof fn lemma_bytes_le_total(a: Seq<u8>, b: Seq<u8>)
    ensures
        bytes_le(a, b) || bytes_le(b, a),
    decreases a.len() + b.len(),
{
    if a.len() == 0 || b.len() == 0 {
    } else if a[0] < b[0] {
    } else if b[0] < a[0] {
    } else {
        lemma_bytes_le_total(
            a.subrange(1, a.len() as int),
            b.subrange(1, b.len() as int),
        );
    }
}

/// Splitting an ordered key sequence preserves the original flat order.
pub proof fn lemma_partition_flattens(keys: Seq<Seq<u8>>, split: int)
    requires
        0 <= split <= keys.len(),
    ensures
        left_part(keys, split).add(right_part(keys, split)) == keys,
{
    assert_seqs_equal!(left_part(keys, split).add(right_part(keys, split)) == keys);
}

/// Every key in the left prefix is <= every key in the right suffix.
pub proof fn lemma_partition_is_ordered(keys: Seq<Seq<u8>>, split: int)
    requires
        sorted_keys(keys),
        0 <= split <= keys.len(),
    ensures
        forall|i: int, j: int|
            0 <= i < split <= j < keys.len() ==> #[trigger] bytes_le(keys[i], keys[j]),
{
    assert forall|i: int, j: int|
        0 <= i < split <= j < keys.len() implies bytes_le(keys[i], keys[j])
    by {
        assert(0 <= i < j < keys.len());
    }
}

/// A split index cannot leave fewer than `min_keys` entries on the right.
/// This is the pure bound used after production clamps the raw split point.
pub proof fn lemma_split_index_bound(
    split: int,
    key_count: int,
    min_keys: int,
)
    requires
        0 <= split,
        0 <= min_keys,
        min_keys <= key_count,
        split <= key_count - min_keys,
    ensures
        split <= key_count,
{
}

/// The executable split-index mirror used by the production congruence pins.
/// It follows `src/node.rs::split_node_index`: walk the element sizes, stop at
/// the first position at/after `min_keys` whose cumulative size exceeds the
/// threshold, and otherwise return the last inspected position.
pub open spec fn split_index_for_sizes(
    sizes: Seq<int>,
    threshold: int,
    header: int,
    min_keys: int,
) -> int
    decreases sizes.len(),
{
    let limit = if sizes.len() > min_keys {
        sizes.len() - min_keys
    } else {
        0
    };
    split_index_walk(sizes, threshold, header, min_keys, 0, header, limit)
}

pub open spec fn split_index_walk(
    sizes: Seq<int>,
    threshold: int,
    header: int,
    min_keys: int,
    position: int,
    size: int,
    limit: int,
) -> int
    decreases limit - position,
{
    if position >= limit {
        if limit == 0 { 0 } else { limit - 1 }
    } else {
        let element = header + sizes[position];
        if position >= min_keys && size + element > threshold {
            position
        } else {
            split_index_walk(
                sizes,
                threshold,
                header,
                min_keys,
                position + 1,
                size + element,
                limit,
            )
        }
    }
}

/// bbolt calls splitIndex only when there are more than twice the minimum
/// entries. In that case the exhausted-loop index also meets the left bound.
pub proof fn lemma_split_index_for_sizes_bounded(
    sizes: Seq<int>,
    threshold: int,
    header: int,
    min_keys: int,
)
    requires
        min_keys >= 0,
        header >= 0,
        threshold >= 0,
        forall|i: int| 0 <= i < sizes.len() ==> sizes[i] >= 0,
    ensures
        0 <= split_index_for_sizes(sizes, threshold, header, min_keys),
        split_index_for_sizes(sizes, threshold, header, min_keys) <= if sizes.len()
            > min_keys {
            sizes.len() - min_keys
        } else {
            0
        },
        sizes.len() > 2 * min_keys ==>
            min_keys <= split_index_for_sizes(sizes, threshold, header, min_keys),
{
    let limit = if sizes.len() > min_keys {
        sizes.len() - min_keys
    } else {
        0
    };
    lemma_split_index_walk_bounded(sizes, threshold, header, min_keys, 0, header, limit);
}

proof fn lemma_split_index_walk_bounded(
    sizes: Seq<int>,
    threshold: int,
    header: int,
    min_keys: int,
    position: int,
    size: int,
    limit: int,
)
    requires
        0 <= position <= limit,
        limit <= sizes.len(),
        min_keys >= 0,
        header >= 0,
        threshold >= 0,
        forall|i: int| 0 <= i < sizes.len() ==> sizes[i] >= 0,
    ensures
        0 <= split_index_walk(sizes, threshold, header, min_keys, position, size, limit),
        split_index_walk(sizes, threshold, header, min_keys, position, size, limit) <= limit,
        limit > min_keys ==>
            min_keys <= split_index_walk(sizes, threshold, header, min_keys, position, size, limit),
    decreases limit - position,
{
    if position >= limit {
    } else {
        let element = header + sizes[position];
        if position >= min_keys && size + element > threshold {
        } else {
            lemma_split_index_walk_bounded(
                sizes,
                threshold,
                header,
                min_keys,
                position + 1,
                size + element,
                limit,
            );
        }
    }
}

/// Logical inodes of one live B+tree node. Branch children are the page IDs
/// paired with separators, not the sparse, unordered materialization cache.
pub struct NodeModel {
    pub is_leaf: bool,
    pub keys: Seq<Seq<u8>>,
    pub children: Seq<int>,
}

/// A node is well formed when its leaf/branch child shape agrees with its keys.
pub open spec fn node_wf(node: NodeModel) -> bool {
    if node.is_leaf {
        node.children.len() == 0
    } else {
        node.children.len() == node.keys.len()
    }
}

/// A node is ordered when its keys are sorted.
pub open spec fn node_ordered(node: NodeModel) -> bool {
    sorted_keys(node.keys)
}

/// Left and right halves of a split node.
pub open spec fn split_model(node: NodeModel, split: int) -> (NodeModel, NodeModel) {
    (
        NodeModel {
            is_leaf: node.is_leaf,
            keys: node.keys.subrange(0, split),
            children: if node.is_leaf {
                node.children
            } else {
                node.children.subrange(0, split)
            },
        },
        NodeModel {
            is_leaf: node.is_leaf,
            keys: node.keys.subrange(split, node.keys.len() as int),
            children: if node.is_leaf {
                node.children
            } else {
                node.children.subrange(split, node.children.len() as int)
            },
        },
    )
}

/// Merge two adjacent nodes in separator order.
pub open spec fn merge_model(left: NodeModel, right: NodeModel) -> NodeModel {
    NodeModel {
        is_leaf: left.is_leaf,
        keys: left.keys.add(right.keys),
        children: left.children.add(right.children),
    }
}

/// Root collapse: the surviving root takes the only child's payload.
pub open spec fn collapse_model(root: NodeModel, child: NodeModel) -> NodeModel {
    NodeModel {
        is_leaf: child.is_leaf,
        keys: child.keys,
        children: child.children,
    }
}

/// Every subrange of an ordered key sequence is ordered.
pub proof fn lemma_sorted_subrange(
    keys: Seq<Seq<u8>>,
    start: int,
    end: int,
)
    requires
        sorted_keys(keys),
        0 <= start <= end <= keys.len(),
    ensures
        sorted_keys(keys.subrange(start, end)),
{
    assert forall|i: int, j: int|
        0 <= i < j < keys.subrange(start, end).len() implies #[trigger] bytes_le(
            keys.subrange(start, end)[i],
            keys.subrange(start, end)[j],
        )
    by {
        assert(keys.subrange(start, end)[i] == keys[start + i]);
        assert(keys.subrange(start, end)[j] == keys[start + j]);
        assert(0 <= start + i < start + j < keys.len());
    }
}

/// A split keeps both halves well formed.
pub proof fn lemma_split_wf(
    node: NodeModel,
    split: int,
)
    requires
        node_wf(node),
        0 <= split <= node.keys.len(),
        node.is_leaf || split <= node.children.len(),
    ensures
        node_wf(split_model(node, split).0),
        node_wf(split_model(node, split).1),
{
    if node.is_leaf {
        assert(split_model(node, split).0.children.len() == 0);
        assert(split_model(node, split).1.children.len() == 0);
    } else {
        assert(split_model(node, split).0.keys.len() == split);
        assert(split_model(node, split).1.keys.len() == node.keys.len() - split);
        assert(split_model(node, split).0.children.len() == split);
        assert(split_model(node, split).1.children.len() == node.children.len() - split);
        assert(node.keys.len() == node.children.len());
    }
}

/// A split keeps both halves ordered.
pub proof fn lemma_split_ordered(
    node: NodeModel,
    split: int,
)
    requires
        node_ordered(node),
        0 <= split <= node.keys.len(),
    ensures
        node_ordered(split_model(node, split).0),
        node_ordered(split_model(node, split).1),
{
    lemma_sorted_subrange(node.keys, 0, split);
    lemma_sorted_subrange(node.keys, split, node.keys.len() as int);
}

/// The two halves cover exactly the original keys, in order.
pub proof fn lemma_split_partition(
    node: NodeModel,
    split: int,
)
    requires
        0 <= split <= node.keys.len(),
    ensures
        split_model(node, split).0.keys.add(split_model(node, split).1.keys) == node.keys,
{
    assert_seqs_equal!(
        split_model(node, split).0.keys.add(split_model(node, split).1.keys) == node.keys
    );
}

/// The two halves cover exactly the original children, in order.
pub proof fn lemma_split_children_partition(
    node: NodeModel,
    split: int,
)
    requires
        node_wf(node),
        0 <= split <= node.keys.len(),
        node.is_leaf || split <= node.children.len(),
    ensures
        split_model(node, split).0.children.add(split_model(node, split).1.children)
            == node.children,
{
    if node.is_leaf {
        assert(split_model(node, split).0.children == node.children);
        assert(split_model(node, split).1.children == node.children);
        assert_seqs_equal!(
            split_model(node, split).0.children.add(split_model(node, split).1.children)
                == node.children
        );
    } else {
        assert_seqs_equal!(
            split_model(node, split).0.children.add(split_model(node, split).1.children)
                == node.children
        );
    }
}

/// Every key in the left half is ordered before every key in the right half.
pub proof fn lemma_split_key_order(
    node: NodeModel,
    split: int,
)
    requires
        node_ordered(node),
        0 <= split <= node.keys.len(),
    ensures
        forall|i: int, j: int|
            0 <= i < split <= j < node.keys.len() ==> #[trigger] bytes_le(
                node.keys[i],
                node.keys[j],
            ),
{
    assert forall|i: int, j: int|
        0 <= i < split <= j < node.keys.len() implies #[trigger] bytes_le(node.keys[i], node.keys[j])
    by {
        assert(0 <= i < j < node.keys.len());
    }
}

/// A merge of two well-formed same-kind nodes is well formed.
pub proof fn lemma_merge_wf(left: NodeModel, right: NodeModel)
    requires
        node_wf(left),
        node_wf(right),
        left.is_leaf == right.is_leaf,
    ensures
        node_wf(merge_model(left, right)),
{
    assert(merge_model(left, right).keys.len()
        == left.keys.len() + right.keys.len());
    assert(merge_model(left, right).children.len()
        == left.children.len() + right.children.len());
    if left.is_leaf {
        assert(left.children.len() == 0);
        assert(right.children.len() == 0);
    } else {
        assert(left.children.len() == left.keys.len());
        assert(right.children.len() == right.keys.len());
    }
}

/// Prove ordering from the two input ranges, without assuming it of the result.
pub proof fn lemma_merge_ordered(left: NodeModel, right: NodeModel)
    requires
        left.is_leaf == right.is_leaf,
        node_ordered(left),
        node_ordered(right),
        forall|i: int, j: int|
            0 <= i < left.keys.len() && 0 <= j < right.keys.len() ==>
                bytes_le(left.keys[i], right.keys[j]) && left.keys[i] != right.keys[j],
    ensures
        node_ordered(merge_model(left, right)),
{
    let keys = merge_model(left, right).keys;
    let n = left.keys.len() as int;
    assert forall|i: int, j: int|
        0 <= i < j < keys.len() implies #[trigger] bytes_le(keys[i], keys[j])
    by {
        if j < n {
            assert(keys[i] == left.keys[i] && keys[j] == left.keys[j]);
        } else if i < n {
            assert(keys[i] == left.keys[i] && keys[j] == right.keys[j - n]);
        } else {
            assert(keys[i] == right.keys[i - n] && keys[j] == right.keys[j - n]);
        }
    }
}

/// A merge's key sequence is exactly the concatenation of its inputs.
pub proof fn lemma_merge_keys(left: NodeModel, right: NodeModel)
    ensures
        merge_model(left, right).keys == left.keys.add(right.keys),
{
}

/// A merge's child sequence is exactly the concatenation of its inputs.
pub proof fn lemma_merge_children(left: NodeModel, right: NodeModel)
    ensures
        merge_model(left, right).children == left.children.add(right.children),
{
}

/// Root collapse preserves the child's shape and order; the parent's old
/// payload is discarded, matching `NodeArena::adopt_fields`.
pub proof fn lemma_collapse_wf(root: NodeModel, child: NodeModel)
    requires
        node_wf(child),
    ensures
        node_wf(collapse_model(root, child)),
        node_ordered(child) ==> node_ordered(collapse_model(root, child)),
{
    assert(collapse_model(root, child).keys == child.keys);
    assert(collapse_model(root, child).children == child.children);
}

/// First index of `key` in an ordered key sequence, or -1 when absent.
pub open spec fn index_of(keys: Seq<Seq<u8>>, key: Seq<u8>) -> int
    decreases keys.len(),
{
    if keys.len() == 0 {
        -1
    } else if keys[0] == key {
        0
    } else {
        let rest = index_of(keys.subrange(1, keys.len() as int), key);
        if rest < 0 { -1 } else { rest + 1 }
    }
}

/// Remove the first occurrence of `key`, preserving the relative order of the
/// remaining keys. `NodeArena::rebalance` uses this for the parent separator
/// after merging a sibling.
pub open spec fn remove_key(keys: Seq<Seq<u8>>, key: Seq<u8>) -> Seq<Seq<u8>> {
    let index = index_of(keys, key);
    if 0 <= index < keys.len() {
        keys.subrange(0, index).add(keys.subrange(index + 1, keys.len() as int))
    } else {
        keys
    }
}

proof fn lemma_index_of_sound(keys: Seq<Seq<u8>>, key: Seq<u8>)
    ensures
        index_of(keys, key) == -1 || (0 <= index_of(keys, key) < keys.len()
            && keys[index_of(keys, key)] == key),
    decreases keys.len(),
{
    if keys.len() == 0 {
    } else if keys[0] == key {
    } else {
        lemma_index_of_sound(keys.subrange(1, keys.len() as int), key);
        let rest = index_of(keys.subrange(1, keys.len() as int), key);
        if rest >= 0 {
            assert(keys.subrange(1, keys.len() as int)[rest] == keys[rest + 1]);
        }
    }
}

/// Removing an element from an ordered sequence keeps it ordered.
pub proof fn lemma_remove_key_ordered(keys: Seq<Seq<u8>>, key: Seq<u8>)
    requires
        sorted_keys(keys),
    ensures
        sorted_keys(remove_key(keys, key)),
{
    let index = index_of(keys, key);
    if index < 0 || index >= keys.len() {
        assert(remove_key(keys, key) == keys);
    } else {
        lemma_index_of_sound(keys, key);
        lemma_sorted_subrange(keys, 0, index);
        lemma_sorted_subrange(keys, index + 1, keys.len() as int);
        let removed = remove_key(keys, key);
        assert forall|i: int, j: int|
            0 <= i < j < removed.len() implies #[trigger] bytes_le(removed[i], removed[j])
        by {
            if i < index {
                if j < index {
                    assert(removed[i] == keys[i]);
                    assert(removed[j] == keys[j]);
                } else {
                    assert(removed[i] == keys[i]);
                    assert(removed[j] == keys[j + 1]);
                    assert(0 <= i < j + 1 < keys.len());
                }
            } else {
                assert(removed[i] == keys[i + 1]);
                assert(removed[j] == keys[j + 1]);
                assert(0 <= i + 1 < j + 1 < keys.len());
            }
        }
    }
}

/// Node::del removes the complete inode. The two projections must use
/// exactly the same index, even when only some children are materialized.
pub open spec fn parent_after_remove(parent: NodeModel, right_key: Seq<u8>) -> NodeModel {
    let k = index_of(parent.keys, right_key);
    NodeModel {
        is_leaf: parent.is_leaf,
        keys: remove_key(parent.keys, right_key),
        children: if 0 <= k < parent.children.len() {
            parent.children.subrange(0, k).add(
                parent.children.subrange(k + 1, parent.children.len() as int))
        } else {
            parent.children
        },
    }
}

/// A lookup cannot silently miss a separator known to occur at position pos.
proof fn lemma_index_of_present(keys: Seq<Seq<u8>>, pos: int)
    requires 0 <= pos < keys.len(),
    ensures 0 <= index_of(keys, keys[pos]) <= pos,
    decreases pos,
{
    if pos > 0 && keys[0] != keys[pos] {
        let tail = keys.subrange(1, keys.len() as int);
        assert(tail[pos - 1] == keys[pos]);
        lemma_index_of_present(tail, pos - 1);
    }
}

/// Removing a child preserves every remaining separator/page pair.
/// Missing keys leave both projections unchanged.
pub proof fn lemma_parent_after_remove_pairs(parent: NodeModel, key: Seq<u8>)
    requires !parent.is_leaf, node_wf(parent),
    ensures
        node_wf(parent_after_remove(parent, key)),
        index_of(parent.keys, key) == -1 ==> parent_after_remove(parent, key) == parent,
        index_of(parent.keys, key) >= 0 ==> {
            let after = parent_after_remove(parent, key);
            let k = index_of(parent.keys, key);
            &&& after.keys.len() + 1 == parent.keys.len()
            &&& forall|i: int| 0 <= i < after.keys.len() ==> {
                let old = if i < k { i } else { i + 1 };
                &&& #[trigger] after.keys[i] == parent.keys[old]
                &&& #[trigger] after.children[i] == parent.children[old]
            }
        },
{
    lemma_index_of_sound(parent.keys, key);
    let k = index_of(parent.keys, key);
    let after = parent_after_remove(parent, key);
    if k >= 0 {
        assert(after.keys.len() + 1 == parent.keys.len());
        assert(after.keys.len() == after.children.len());
        assert forall|i: int| 0 <= i < after.keys.len() implies {
            let old = if i < k { i } else { i + 1 };
            &&& #[trigger] after.keys[i] == parent.keys[old]
            &&& #[trigger] after.children[i] == parent.children[old]
        } by {
            if i < k {
                assert(after.keys[i] == parent.keys[i]);
                assert(after.children[i] == parent.children[i]);
            } else {
                assert(after.keys[i] == parent.keys[i + 1]);
                assert(after.children[i] == parent.children[i + 1]);
            }
        }
    }
}

/// With distinct separators, the erased pair is exactly the selected child.
pub proof fn lemma_remove_selected_child(parent: NodeModel, pos: int)
    requires
        !parent.is_leaf, node_wf(parent),
        0 <= pos < parent.keys.len(),
        forall|i: int| 0 <= i < pos ==> parent.keys[i] != parent.keys[pos],
    ensures
        index_of(parent.keys, parent.keys[pos]) == pos,
        node_wf(parent_after_remove(parent, parent.keys[pos])),
        parent_after_remove(parent, parent.keys[pos]).children.len() + 1 == parent.children.len(),
{
    lemma_index_of_present(parent.keys, pos);
    lemma_index_of_sound(parent.keys, parent.keys[pos]);
    lemma_parent_after_remove_pairs(parent, parent.keys[pos]);
}

pub proof fn lemma_parent_after_remove_ordered(parent: NodeModel, right_key: Seq<u8>)
    requires
        node_ordered(parent),
    ensures
        node_ordered(parent_after_remove(parent, right_key)),
{
    lemma_remove_key_ordered(parent.keys, right_key);
}

} // verus!
