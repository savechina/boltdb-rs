//! Plain-`cargo` congruence pins for the Verus-verified mirrors.
//!
//! The `verify/formal/` sidecar proves the model for all inputs; these tests
//! mount the same physical `*_verify.rs` files (anti-stale-copy) and pin the
//! executable mirrors to production page/bucket codecs, mapped-page element
//! boundaries, `NodeArena` split/rebalance, and `DB`/`Tx` lifecycle behavior.
//! They live in-crate because the production implementation is `pub(crate)`.

#[path = "../verify/formal/src/page_verify.rs"]
mod page_verify;

#[path = "../verify/formal/src/bucket_verify.rs"]
mod bucket_verify;

#[path = "../verify/formal/src/page_element_verify.rs"]
mod page_element_verify;

#[path = "../verify/formal/src/node_order_verify.rs"]
mod node_order_verify;

#[path = "../verify/formal/src/tx_state_verify.rs"]
mod tx_state_verify;

#[path = "../verify/formal/src/page_index_verify.rs"]
mod page_index_verify;

#[path = "../verify/formal/src/freelist_verify.rs"]
mod freelist_verify;

#[path = "../verify/formal/src/node_arena_verify.rs"]
mod node_arena_verify;

#[path = "../verify/formal/src/unsafe_boundary_verify.rs"]
mod unsafe_boundary_verify;

use self::bucket_verify::{decode_bucket_exec, encode_bucket_exec};
use self::freelist_verify::{no_overlap_exec, released_by_primary_exec};
use self::node_arena_verify::{advance_generation, slot_valid_exec};
use self::page_element_verify::{key_span_exec, value_span_exec};
use self::page_index_verify::element_header_span_exec;
use self::page_verify::{decode_header_exec, encode_header_exec};
use self::unsafe_boundary_verify::{
    access_within_exec, arena_branding_check, publish_order_exec, snapshot_branding_check,
};
use crate::common::bucket::InBucket;
use crate::common::inode::Inode;
use crate::common::page::{MappedPage, PAGE_HEADER_SIZE, PageFlags, PageHeader};
use crate::node::{
    DEFAULT_FILL_PERCENT, MIN_KEYS_PER_PAGE, Node, NodeArena, NodeId, RecordingSink,
    TestNodeSource, split_node_index,
};
use crate::{Error, testing::TestDb};

fn valid_flags() -> [PageFlags; 4] {
    [
        PageFlags::BRANCH_PAGE,
        PageFlags::LEAF_PAGE,
        PageFlags::META_PAGE,
        PageFlags::FREELIST_PAGE,
    ]
}

#[test]
fn page_header_mirror_is_congruent_with_production() {
    let ids = [
        0u64,
        1,
        0x00ff,
        0x0102_0304_0506_0708,
        u64::MAX - 1,
        u64::MAX,
    ];
    let counts = [0u16, 1, 255, 256, u16::MAX];
    let overflows = [0u32, 1, 0xffff, u32::MAX];
    for &id in &ids {
        for &count in &counts {
            for &overflow in &overflows {
                for &flag in &valid_flags() {
                    let raw = flag.bits();
                    let mut production = [0u8; PAGE_HEADER_SIZE];
                    PageHeader::write_to_buffer(&mut production, id, flag, count, overflow)
                        .expect("production writes a full header");
                    assert_eq!(
                        encode_header_exec(id, raw, count, overflow).as_slice(),
                        &production[..],
                        "mirror encode differs from production"
                    );
                    let decoded = PageHeader::from_bytes(&production).expect("production decodes");
                    assert_eq!(
                        decode_header_exec(&production),
                        Some((decoded.id(), raw, decoded.count(), decoded.overflow())),
                        "mirror decode differs from production"
                    );
                }
            }
        }
    }
}

#[test]
fn page_flag_validity_is_congruent_with_production() {
    let mut bytes = [0u8; PAGE_HEADER_SIZE];
    for raw in 0u16..=u16::MAX {
        bytes[8..10].copy_from_slice(&raw.to_le_bytes());
        assert_eq!(
            decode_header_exec(&bytes).is_some(),
            PageHeader::from_bytes(&bytes).is_ok(),
            "flag validity differs for {raw:#06x}"
        );
    }
}

#[test]
fn short_page_header_is_rejected_by_both() {
    for len in 0..PAGE_HEADER_SIZE {
        let bytes = std::vec![0u8; len];
        assert!(PageHeader::from_bytes(&bytes).is_err());
        assert_eq!(decode_header_exec(&bytes), None);
    }
}

#[test]
fn bucket_header_mirror_is_congruent_with_production() {
    let roots = [0u64, 1, 3, 255, 0x0102_0304_0506_0708, u64::MAX];
    let sequences = [0u64, 1, 42, u64::MAX];
    for &root in &roots {
        for &sequence in &sequences {
            let production = InBucket::new(root, sequence).to_value();
            assert_eq!(
                encode_bucket_exec(root, sequence),
                production,
                "mirror encode differs from production"
            );
            assert_eq!(decode_bucket_exec(&production), Some((root, sequence)));
            let decoded = InBucket::from_value(&production).expect("production decodes");
            assert_eq!(
                (decoded.root_page(), decoded.in_sequence()),
                (root, sequence)
            );
        }
    }
    for len in 0..16 {
        let short = std::vec![0u8; len];
        assert!(InBucket::from_value(&short).is_err());
        assert_eq!(decode_bucket_exec(&short), None);
    }
}

fn slice_offset(buffer: &[u8], slice: &[u8]) -> usize {
    slice.as_ptr() as usize - buffer.as_ptr() as usize
}

fn leaf_page_with_element(pos: u32, key_size: u32, value_size: u32) -> [u8; 128] {
    let mut buffer = [0u8; 128];
    PageHeader::write_to_buffer(&mut buffer, 9, PageFlags::LEAF_PAGE, 1, 0)
        .expect("leaf header encodes");
    buffer[PAGE_HEADER_SIZE + 4..PAGE_HEADER_SIZE + 8].copy_from_slice(&pos.to_le_bytes());
    buffer[PAGE_HEADER_SIZE + 8..PAGE_HEADER_SIZE + 12].copy_from_slice(&key_size.to_le_bytes());
    buffer[PAGE_HEADER_SIZE + 12..PAGE_HEADER_SIZE + 16].copy_from_slice(&value_size.to_le_bytes());
    buffer
}

fn branch_page_with_element(pos: u32, key_size: u32) -> [u8; 128] {
    let mut buffer = [0u8; 128];
    PageHeader::write_to_buffer(&mut buffer, 3, PageFlags::BRANCH_PAGE, 1, 0)
        .expect("branch header encodes");
    buffer[PAGE_HEADER_SIZE..PAGE_HEADER_SIZE + 4].copy_from_slice(&pos.to_le_bytes());
    buffer[PAGE_HEADER_SIZE + 4..PAGE_HEADER_SIZE + 8].copy_from_slice(&key_size.to_le_bytes());
    buffer[PAGE_HEADER_SIZE + 8..PAGE_HEADER_SIZE + 16].copy_from_slice(&10u64.to_le_bytes());
    buffer
}

#[test]
fn page_element_key_and_value_spans_match_production() {
    let buffer = leaf_page_with_element(16, 3, 2);
    let page =
        MappedPage::from_bytes(&buffer, Some(9), PageFlags::LEAF_PAGE).expect("valid leaf header");
    let element = page.leaf_element(0).expect("leaf element decodes");
    let key = element.key().expect("key span is in page");
    let value = element.value().expect("value span is in page");

    assert_eq!(
        key_span_exec(PAGE_HEADER_SIZE, 16, 3, buffer.len()),
        Some((
            slice_offset(&buffer, key),
            slice_offset(&buffer, key) + key.len()
        ))
    );
    assert_eq!(
        value_span_exec(PAGE_HEADER_SIZE, 16, 3, 2, buffer.len()),
        Some((
            slice_offset(&buffer, value),
            slice_offset(&buffer, value) + value.len()
        ))
    );
}

#[test]
fn branch_key_span_matches_production() {
    let buffer = branch_page_with_element(16, 3);
    let page = MappedPage::from_bytes(&buffer, Some(3), PageFlags::BRANCH_PAGE)
        .expect("valid branch header");
    let element = page.branch_element(0).expect("branch element decodes");
    let key = element.key().expect("branch key span is in page");

    assert_eq!(
        key_span_exec(PAGE_HEADER_SIZE, 16, 3, buffer.len()),
        Some((
            slice_offset(&buffer, key),
            slice_offset(&buffer, key) + key.len()
        ))
    );
}

#[test]
fn page_element_span_overflow_is_rejected_by_both() {
    let buffer = leaf_page_with_element(u32::MAX, 2, 2);
    let page =
        MappedPage::from_bytes(&buffer, Some(9), PageFlags::LEAF_PAGE).expect("valid leaf header");
    let element = page.leaf_element(0).expect("element header decodes");
    assert!(element.key().is_err());
    assert_eq!(
        key_span_exec(PAGE_HEADER_SIZE, u32::MAX, 2, buffer.len()),
        None
    );

    let buffer = leaf_page_with_element(120, 16, 2);
    let page =
        MappedPage::from_bytes(&buffer, Some(9), PageFlags::LEAF_PAGE).expect("valid leaf header");
    let element = page.leaf_element(0).expect("element header decodes");
    assert!(element.key().is_err());
    assert_eq!(key_span_exec(PAGE_HEADER_SIZE, 120, 16, buffer.len()), None);
}

#[test]
fn page_element_value_key_sum_overflow_is_rejected_by_both() {
    let buffer = leaf_page_with_element(16, u32::MAX, 0);
    let page =
        MappedPage::from_bytes(&buffer, Some(9), PageFlags::LEAF_PAGE).expect("valid leaf header");
    let element = page.leaf_element(0).expect("element header decodes");
    assert!(element.value().is_err());
    assert_eq!(
        value_span_exec(PAGE_HEADER_SIZE, 16, u32::MAX, 0, buffer.len()),
        None
    );
}

#[test]
fn page_element_value_span_overflow_is_rejected_by_both() {
    let buffer = leaf_page_with_element(16, 100, u32::MAX);
    let page =
        MappedPage::from_bytes(&buffer, Some(9), PageFlags::LEAF_PAGE).expect("valid leaf header");
    let element = page.leaf_element(0).expect("element header decodes");
    assert!(element.value().is_err());
    assert_eq!(
        value_span_exec(PAGE_HEADER_SIZE, 16, 100, u32::MAX, buffer.len()),
        None
    );
}

fn split_index_mirror(node: &Node, threshold: usize) -> usize {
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

#[test]
fn split_index_mirror_matches_production() {
    for &is_leaf in &[true, false] {
        for count in 0..=8 {
            for threshold in [32usize, 64, 96, 128, 256, 512] {
                for value_len in [0usize, 1, 4, 16] {
                    let inodes = (0..count)
                        .map(|index| {
                            let key = std::vec![b'a' + (index as u8 % 26)];
                            let value = std::vec![b'v'; if is_leaf { value_len } else { 0 }];
                            Inode::new(0, if is_leaf { 0 } else { index as u64 + 2 }, key, value)
                        })
                        .collect();
                    let node = Node {
                        is_leaf,
                        inodes,
                        ..Default::default()
                    };
                    assert_eq!(
                        split_index_mirror(&node, threshold),
                        split_node_index(&node.inodes, node.page_element_size(), threshold),
                        "leaf={is_leaf} count={count} threshold={threshold} value_len={value_len}"
                    );
                }
            }
        }
    }
}

fn node_keys(node: &Node) -> Vec<Vec<u8>> {
    node.inodes
        .iter()
        .map(|inode| inode.key().clone())
        .collect()
}

fn split_keys_mirror(keys: &[Vec<u8>], split: usize) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    (keys[..split].to_vec(), keys[split..].to_vec())
}

fn merge_keys_mirror(left: &[Vec<u8>], right: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut merged = Vec::with_capacity(left.len() + right.len());
    merged.extend_from_slice(left);
    merged.extend_from_slice(right);
    merged
}

fn remove_key_mirror(keys: &[Vec<u8>], key: &[u8]) -> Vec<Vec<u8>> {
    let mut result = Vec::with_capacity(keys.len());
    let mut removed = false;
    for candidate in keys {
        if !removed && candidate.as_slice() == key {
            removed = true;
        } else {
            result.push(candidate.clone());
        }
    }
    result
}

#[test]
fn btree_split_mirror_matches_production_leaf_partition() {
    for &key_count in &[8usize, 10, 12] {
        let mut arena = NodeArena::new();
        let root = arena.alloc(true, 7, Vec::new(), None);
        let original: Vec<Vec<u8>> = (0..key_count)
            .map(|index| std::vec![b'a' + (index as u8 % 26)])
            .collect();
        {
            let node = arena.node_mut(root).expect("live root");
            node.inodes = original
                .iter()
                .map(|key| Inode::new(0, 0, key.clone(), std::vec![b'v']))
                .collect();
        }

        let ids = arena.split(root, 128, DEFAULT_FILL_PERCENT);
        assert!(ids.len() >= 2, "key_count={key_count}");
        let left = node_keys(arena.node(ids[0]).expect("left split node"));
        let mut right = Vec::new();
        for id in &ids[1..] {
            right.extend(node_keys(arena.node(*id).expect("right split node")));
        }
        let split = left.len();

        assert_eq!(
            split_keys_mirror(&original, split),
            (left.clone(), right.clone())
        );
        assert_eq!(left, original[..split].to_vec());
        assert_eq!(right, original[split..].to_vec());
        assert_eq!(
            left.last().map(|key| key.as_slice()),
            original.get(split - 1).map(|key| key.as_slice())
        );
    }
}

#[test]
fn btree_merge_mirror_matches_production_rebalance() {
    let mut arena = NodeArena::new();
    let root = arena.alloc(false, 0, Vec::new(), None);
    let left = arena.alloc(true, 40, b"a".to_vec(), Some(root));
    let right = arena.alloc(true, 41, b"c".to_vec(), Some(root));
    let left_keys = std::vec![b"a".to_vec(), b"b".to_vec()];
    let right_keys = std::vec![b"c".to_vec(), b"d".to_vec()];

    arena.node_mut(left).expect("left leaf").inodes = left_keys
        .iter()
        .map(|key| Inode::new(0, 0, key.clone(), std::vec![b'v']))
        .collect();
    arena.node_mut(right).expect("right leaf").inodes = right_keys
        .iter()
        .map(|key| Inode::new(0, 0, key.clone(), std::vec![b'v']))
        .collect();
    {
        let branch = arena.node_mut(root).expect("root branch");
        branch.inodes = std::vec![
            Inode::new(0, 40, b"a".to_vec(), Vec::new()),
            Inode::new(0, 41, b"c".to_vec(), Vec::new()),
        ];
        branch.children = std::vec![left, right];
    }
    arena.node_mut(left).expect("left leaf").unbalanced = true;
    let mut source = TestNodeSource::default();
    let mut sink = RecordingSink::default();
    arena
        .rebalance(left, 512, DEFAULT_FILL_PERCENT, &mut source, &mut sink)
        .expect("rebalance");

    assert!(!arena.contains(right), "merged sibling must be released");
    let actual = arena
        .node(root)
        .filter(|node| node.is_leaf)
        .map(node_keys)
        .or_else(|| arena.node(left).map(node_keys))
        .expect("merged node survives");
    assert_eq!(actual, merge_keys_mirror(&left_keys, &right_keys));
}

#[test]
fn tx_state_mirror_matches_production_lifecycle() {
    let db = TestDb::new().expect("temp db");

    db.update(|tx| {
        assert!(tx.is_writable());
        tx.create_bucket(b"state")?.put(b"k", b"v")?;
        Ok(())
    })
    .expect("writable commit");

    db.view(|tx| {
        assert!(!tx.is_writable());
        assert_eq!(
            tx.bucket(b"state")
                .and_then(|bucket| bucket.get(b"k").map(ToOwned::to_owned)),
            Some(b"v".to_vec())
        );
        Ok(())
    })
    .expect("read-only view");

    let read_only_write = db.view(|tx| {
        tx.create_bucket(b"rejected")?;
        Ok(())
    });
    assert!(matches!(read_only_write, Err(Error::TxNotWritable)));

    let rollback = db.update(|tx| {
        tx.create_bucket(b"rolled-back")?;
        Err(Error::Invalid)
    });
    assert!(matches!(rollback, Err(Error::Invalid)));
    db.view(|tx| {
        assert!(tx.bucket(b"rolled-back").is_none());
        Ok(())
    })
    .expect("rollback visible");

    let read_id = std::cell::Cell::new(0);
    db.view(|tx| {
        read_id.set(tx.id());
        Ok(())
    })
    .expect("read txid");
    let write_tx = db.begin_writable().expect("write tx");
    assert_eq!(write_tx.id(), read_id.get() + 1);
    write_tx.rollback().expect("rollback write");

    let read_tx = db.begin().expect("read tx");
    assert!(matches!(read_tx.commit(), Err(Error::TxNotWritable)));

    let write_tx = db.begin_writable().expect("write tx");
    let bucket = write_tx.create_bucket(b"manual").expect("manual bucket");
    write_tx.commit().expect("manual commit");
    assert!(matches!(
        bucket.put(b"stale", b"value"),
        Err(Error::TxClosed)
    ));
}

fn page_with_count(count: u16, len: usize, flags: PageFlags) -> [u8; 64] {
    let mut buffer = [0u8; 64];
    PageHeader::write_to_buffer(&mut buffer[..len], 9, flags, count, 0)
        .expect("page header encodes");
    buffer
}

#[test]
fn page_element_index_mirror_matches_production() {
    for &(count, len) in &[(3u16, 64usize), (3, 48), (0, 64)] {
        let buffer = page_with_count(count, len, PageFlags::LEAF_PAGE);
        let page = MappedPage::from_bytes(&buffer[..len], Some(9), PageFlags::LEAF_PAGE)
            .expect("valid leaf header");
        for index in 0..6 {
            assert_eq!(
                page.leaf_element(index).is_ok(),
                element_header_span_exec(PAGE_HEADER_SIZE, index, count as usize, 16, len)
                    .is_some(),
                "leaf count={count} len={len} index={index}"
            );
        }
    }

    let buffer = page_with_count(3, 64, PageFlags::BRANCH_PAGE);
    let page = MappedPage::from_bytes(&buffer, Some(9), PageFlags::BRANCH_PAGE)
        .expect("valid branch header");
    for index in 0..6 {
        assert_eq!(
            page.branch_element(index).is_ok(),
            element_header_span_exec(PAGE_HEADER_SIZE, index, 3, 16, buffer.len()).is_some(),
            "branch index={index}"
        );
    }
}

#[test]
fn btree_merge_parent_separator_matches_production_rebalance() {
    let mut arena = NodeArena::new();
    let root = arena.alloc(false, 0, Vec::new(), None);
    let left = arena.alloc(true, 40, b"a".to_vec(), Some(root));
    let middle = arena.alloc(true, 41, b"c".to_vec(), Some(root));
    let right = arena.alloc(true, 42, b"e".to_vec(), Some(root));
    let leaves = [
        (left, std::vec![b"a".to_vec(), b"b".to_vec()]),
        (middle, std::vec![b"c".to_vec(), b"d".to_vec()]),
        (right, std::vec![b"e".to_vec(), b"f".to_vec()]),
    ];
    for (id, keys) in leaves {
        arena.node_mut(id).expect("leaf").inodes = keys
            .iter()
            .map(|key| Inode::new(0, 0, key.clone(), std::vec![b'v']))
            .collect();
    }
    {
        let branch = arena.node_mut(root).expect("root branch");
        branch.inodes = std::vec![
            Inode::new(0, 40, b"a".to_vec(), Vec::new()),
            Inode::new(0, 41, b"c".to_vec(), Vec::new()),
            Inode::new(0, 42, b"e".to_vec(), Vec::new()),
        ];
        branch.children = std::vec![left, middle, right];
    }
    arena.node_mut(middle).expect("middle leaf").unbalanced = true;
    let mut source = TestNodeSource::default();
    let mut sink = RecordingSink::default();
    arena
        .rebalance(middle, 512, DEFAULT_FILL_PERCENT, &mut source, &mut sink)
        .expect("rebalance");

    assert!(!arena.contains(middle), "merged sibling must be released");
    let root_node = arena.node(root).expect("root survives");
    assert!(!root_node.is_leaf);
    assert_eq!(
        node_keys(root_node),
        remove_key_mirror(
            &std::vec![b"a".to_vec(), b"c".to_vec(), b"e".to_vec()],
            b"c"
        )
    );
    assert_eq!(root_node.children, std::vec![left, right]);
    assert_eq!(
        node_keys(arena.node(left).expect("left merged")),
        merge_keys_mirror(
            &std::vec![b"a".to_vec(), b"b".to_vec()],
            &std::vec![b"c".to_vec(), b"d".to_vec()],
        )
    );
}

#[test]
fn btree_split_mirror_matches_production_branch_partition() {
    let mut arena = NodeArena::new();
    let root = arena.alloc(false, 20, Vec::new(), None);
    let mut child_keys = Vec::new();
    let mut leaves = Vec::new();
    for index in 0..6 {
        let key = std::vec![b'k', b'0' + index as u8];
        child_keys.push(key.clone());
        let leaf = arena.alloc(true, 30 + index as u64, key.clone(), Some(root));
        arena.node_mut(leaf).expect("leaf").inodes =
            std::vec![Inode::new(0, 0, key, std::vec![b'v'])];
        leaves.push(leaf);
    }
    {
        let branch = arena.node_mut(root).expect("branch");
        branch.inodes = child_keys
            .iter()
            .enumerate()
            .map(|(index, key)| Inode::new(0, 30 + index as u64, key.clone(), Vec::new()))
            .collect();
        branch.children = leaves;
    }

    let ids = arena.split(root, 64, DEFAULT_FILL_PERCENT);
    assert!(ids.len() >= 2);
    let original = child_keys.clone();
    let mut flattened = Vec::new();
    for id in &ids {
        let node = arena.node(*id).expect("split branch");
        flattened.extend(node_keys(node));
        for child in &node.children {
            assert_eq!(
                arena.node(*child).expect("child leaf").parent,
                Some(*id),
                "split child must be reparented"
            );
        }
    }
    assert_eq!(flattened, original);
}

#[test]
fn freelist_reader_pin_mirror_matches_release_threshold() {
    assert!(released_by_primary_exec(5, &[]));
    assert!(released_by_primary_exec(5, &[6, 7, 10]));
    assert!(!released_by_primary_exec(5, &[3, 7]));
    assert!(!released_by_primary_exec(5, &[5]));
    assert!(!released_by_primary_exec(0, &[0]));
    assert!(released_by_primary_exec(0, &[1]));

    let readers = std::vec![3u64, 7];
    assert!(
        !released_by_primary_exec(3, &readers),
        "reader at txid 3 blocks release of pages freed at txid 3"
    );
    assert!(
        !released_by_primary_exec(5, &readers),
        "reader at txid 3 blocks release of pages freed at txid 5"
    );
    assert!(
        released_by_primary_exec(2, &readers),
        "all readers began after txid 2, so pages freed at txid 2 are releaseable"
    );
}

#[test]
fn freelist_no_overlap_mirror_detects_disjoint_categories() {
    assert!(no_overlap_exec(&[2, 3], &[4, 5], &[6, 7]));
    assert!(no_overlap_exec(&[], &[], &[]));
    assert!(!no_overlap_exec(&[2, 3], &[3, 4], &[]));
    assert!(!no_overlap_exec(&[2], &[], &[2]));
    assert!(!no_overlap_exec(&[], &[5], &[5]));
}

#[test]
fn node_arena_slot_valid_mirror_matches_production_contains() {
    let mut arena = NodeArena::new();
    let id = arena.alloc(true, 10, b"k".to_vec(), None);
    assert!(arena.contains(id));
    assert!(slot_valid_exec(true, 0, 0));
    assert!(!slot_valid_exec(false, 0, 0));
    assert!(!slot_valid_exec(true, 0, 1));

    let stale = NodeId::from_parts(999, 0);
    assert!(!arena.contains(stale));

    arena.release(id);
    assert!(!arena.contains(id));
    let new_id = arena.alloc(true, 11, b"k2".to_vec(), None);
    assert!(arena.contains(new_id));
    assert!(!arena.contains(id));
    assert!(!arena.contains(stale));
}

#[test]
fn node_arena_generation_advance_matches_wrapping_add() {
    for current in [0u32, 1, 42, u32::MAX - 1, u32::MAX] {
        assert_eq!(advance_generation(current), current.wrapping_add(1));
    }
}

#[test]
fn unsafe_boundary_access_within_mirror_matches_bounds_check() {
    assert!(access_within_exec(0, 16, 64));
    assert!(access_within_exec(0, 0, 0));
    assert!(access_within_exec(64, 64, 64));
    assert!(!access_within_exec(0, 65, 64));
    assert!(!access_within_exec(10, 5, 64));
}

#[test]
fn unsafe_boundary_publish_order_mirror_requires_mapping_before_metadata() {
    assert!(publish_order_exec(true, true));
    assert!(publish_order_exec(true, false));
    assert!(publish_order_exec(false, false));
    assert!(!publish_order_exec(false, true));
}

#[test]
fn unsafe_boundary_snapshot_branding_mirror_checks_all_preconditions() {
    assert!(snapshot_branding_check(true, true, true, false));
    assert!(!snapshot_branding_check(false, true, true, false));
    assert!(!snapshot_branding_check(true, false, true, false));
    assert!(!snapshot_branding_check(true, true, false, false));
    assert!(!snapshot_branding_check(true, true, true, true));
}

#[test]
fn unsafe_boundary_arena_branding_mirror_checks_all_preconditions() {
    assert!(arena_branding_check(true, true, true, false));
    assert!(!arena_branding_check(false, true, true, false));
    assert!(!arena_branding_check(true, false, true, false));
    assert!(!arena_branding_check(true, true, false, false));
    assert!(!arena_branding_check(true, true, true, true));
}
