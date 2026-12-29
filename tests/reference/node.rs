//! Exercise the same private node operations as bbolt's node_test.go.
use super::*;
use serde_json::{Value, json};

fn records(items: &[Inode]) -> Vec<Value> {
    items
        .iter()
        .map(|i| {
            json!([
                std::str::from_utf8(i.key()).unwrap(),
                std::str::from_utf8(i.value()).unwrap(),
                i.flags()
            ])
        })
        .collect()
}

fn split(count: usize, size: usize) -> Value {
    let mut arena = NodeArena::new();
    let root = arena.alloc(false, 0, vec![], None);
    for i in 1..=count {
        let key = format!("{i:08}");
        arena.node_mut(root).unwrap().put(
            key.as_bytes(),
            key.as_bytes(),
            b"0123456701234567",
            0,
            0,
        );
    }
    let ids = arena.split(root, size, DEFAULT_FILL_PERCENT);
    let parent = arena.node(root).unwrap().parent;
    if let Some(id) = parent {
        assert_eq!(arena.node(id).unwrap().children, ids);
    }
    let groups: Vec<_> = ids
        .iter()
        .map(|id| records(&arena.node(*id).unwrap().inodes))
        .collect();
    json!({"parent":parent.is_some(),"groups":groups})
}

#[test]
fn paired() {
    let mut node = NodeData::default();
    for (k, v, f) in [
        ("baz", "2", 0),
        ("foo", "0", 0),
        ("bar", "1", 0),
        ("foo", "3", u32::from(PageFlags::LEAF_PAGE.bits())),
    ] {
        node.put(k.as_bytes(), k.as_bytes(), v.as_bytes(), 0, f);
    }
    // Construct the input separately from the production writer.
    let mut page = vec![0u8; 4096];
    page[8..12].copy_from_slice(&[2, 0, 2, 0]);
    for (i, n) in [0u32, 32, 3, 4, 0, 23, 10, 3].iter().enumerate() {
        page[16 + i * 4..20 + i * 4].copy_from_slice(&n.to_le_bytes());
    }
    page[48..68].copy_from_slice(b"barfoozhelloworldbye");
    let read = NodeData::from_page_bytes(&page, Some(0)).unwrap();
    let mut leaf = NodeData {
        is_leaf: true,
        ..Default::default()
    };
    for (k, v) in [("susy", "que"), ("ricki", "lake"), ("john", "johnson")] {
        leaf.put(k.as_bytes(), k.as_bytes(), v.as_bytes(), 0, 0);
    }
    let mut written = vec![0u8; 4096];
    leaf.write_to_buffer(&mut written, 0, 0).unwrap();
    let decoded = NodeData::from_page_bytes(&written, Some(0)).unwrap();
    let output = json!({
        "TestNode_put":records(&node.inodes),
        "TestNode_read_LeafPage":{"leaf":read.is_leaf,"records":records(&read.inodes)},
        "TestNode_write_LeafPage":{"leaf":decoded.is_leaf,"records":records(&decoded.inodes),"page":written},
        "TestNode_split":split(5,100),
        "TestNode_split_MinKeys":split(2,20),
        "TestNode_split_SinglePage":split(5,4096)
    });
    assert_eq!(
        output["TestNode_split"]["groups"][0]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    if let Some(path) = std::env::var_os("BOLTDB_NODE_OUTPUT") {
        std::fs::write(path, serde_json::to_vec(&output).unwrap()).unwrap();
    }
}

fn item(k: u8, value_len: usize) -> Inode {
    Inode::new(0, 0, vec![k], vec![1; value_len])
}

#[test]
fn mutation_guard_node_split_reserves_minimum_on_both_sides() {
    // bbolt splitTwo keeps four entries on an oversized node. Five
    // entries are the first case that can create two siblings.
    for count in 0..=5u8 {
        let mut arena = NodeArena::new();
        let root = arena.alloc(true, 4, vec![], None);
        arena.node_mut(root).unwrap().inodes = (0..count).map(|k| item(k, 80)).collect();
        let parts = arena.split(root, 64, DEFAULT_FILL_PERCENT);
        let sizes: Vec<_> = parts
            .iter()
            .map(|&id| arena.node(id).unwrap().inodes.len())
            .collect();
        if count < 5 {
            assert_eq!(parts, [root]);
            assert_eq!(sizes, [usize::from(count)]);
            assert!(arena.node(root).unwrap().parent.is_none());
        } else {
            assert_eq!(sizes, [2, 3]);
        }
    }
}

#[test]
fn mutation_guard_node_root_rebalance_requires_one_resolvable_child() {
    for (leaf, count) in [(true, 0), (true, 1), (false, 0), (false, 1), (false, 2)] {
        let mut arena = NodeArena::new();
        let root = arena.alloc(leaf, 4, vec![], None);
        let node = arena.node_mut(root).unwrap();
        node.unbalanced = true;
        node.inodes = (0..count)
            .map(|k| Inode::new(0, 10 + u64::from(k), vec![k], vec![]))
            .collect();
        let mut sink = RecordingSink::default();
        let result = arena.rebalance(root, 4096, 0.5, &mut TestNodeSource::default(), &mut sink);
        if !leaf && count == 1 {
            assert!(matches!(result, Err(Error::Invalid)));
        } else {
            result.unwrap();
        }
        let node = arena.node(root).unwrap();
        assert_eq!(node.is_leaf, leaf);
        assert_eq!(node.inodes.len(), usize::from(count));
        assert!(sink.freed.is_empty());
    }
}

#[test]
fn mutation_guard_node_sizes_and_exact_split_boundary() {
    let entries: Vec<_> = (0..7).map(|key| item(key, 3)).collect();
    let leaf = NodeData {
        is_leaf: true,
        pgid: 0,
        inodes: entries.clone(),
    };
    // Each record has 16 bytes of metadata and four bytes of payload.
    let size = PAGE_HEADER_SIZE + 7 * 20;
    assert_eq!(
        Node {
            is_leaf: true,
            inodes: entries.clone(),
            ..Default::default()
        }
        .size(),
        size
    );
    assert_eq!(leaf.page_count(size), 1);
    assert_eq!(leaf.page_count(size - 1), 2);
    for (capacity, index, counts) in [(75, 2, vec![2, 2, 2, 1]), (76, 3, vec![3, 3, 1])] {
        assert_eq!(
            split_node_index(&entries, LEAF_PAGE_ELEMENT_SIZE, capacity),
            index
        );
        let groups = NodeData::leaf_groups(&entries, capacity);
        assert_eq!(groups.iter().map(Vec::len).collect::<Vec<_>>(), counts);
    }
}

#[test]
fn mutation_guard_node_split_preserves_every_separator_and_child() {
    let mut arena = NodeArena::new();
    let root = arena.alloc(false, 4, vec![], None);
    let mut expected = Vec::new();
    for key in 1u8..=8 {
        let pgid = 10 + u64::from(key);
        let child = arena.alloc(true, pgid, vec![key], Some(root));
        expected.push(child);
        let branch = arena.node_mut(root).unwrap();
        branch.children.push(child);
        branch.inodes.push(Inode::new(0, pgid, vec![key], vec![]));
    }
    let parts = arena.split(root, 96, DEFAULT_FILL_PERCENT);
    assert!(parts.len() > 1);
    let mut actual = Vec::new();
    for part in parts {
        let branch = arena.node(part).unwrap();
        assert_eq!(branch.children.len(), branch.inodes.len());
        for (&id, separator) in branch.children.iter().zip(&branch.inodes) {
            let child = arena.node(id).unwrap();
            assert_eq!(child.parent, Some(part));
            assert_eq!(child.pgid, separator.pgid());
            assert_eq!(&child.key, separator.key());
            actual.push(id);
        }
    }
    assert_eq!(actual, expected);
}

#[test]
fn mutation_guard_node_rebalance_at_size_and_key_thresholds() {
    for (count, padding, fill, merge) in [
        (2, 7, 0.5, true),
        (2, 8, 0.5, false),
        (1, 40, 0.5, true),
        (2, 50, 1.0, false),
        (2, 50, 1.5, true),
    ] {
        let mut arena = NodeArena::new();
        let parent = arena.alloc(false, 0, vec![], None);
        let left = arena.alloc(true, 4, vec![1], Some(parent));
        let right = arena.alloc(true, 5, vec![9], Some(parent));
        let node = arena.node_mut(left).unwrap();
        node.inodes = (1..=count).map(|k| item(k, padding)).collect();
        node.unbalanced = true;
        arena.node_mut(right).unwrap().inodes = vec![item(9, 1)];
        let root = arena.node_mut(parent).unwrap();
        root.children = vec![left, right];
        root.inodes = vec![
            Inode::new(0, 4, vec![1], vec![]),
            Inode::new(0, 5, vec![9], vec![]),
        ];
        let mut source = TestNodeSource::default();
        let mut sink = RecordingSink::default();
        arena.collapse_root(parent, &mut source, &mut sink).unwrap();
        assert_eq!(arena.node(parent).unwrap().children, vec![left, right]);
        // 256 * 0.5 / 2 = 64 bytes. A single key also forces a merge.
        arena
            .rebalance(left, 256, fill, &mut source, &mut sink)
            .unwrap();
        assert_eq!(
            arena.node(parent).unwrap().is_leaf,
            merge,
            "{count} keys, {padding} bytes, fill {fill}"
        );
        assert_eq!(arena.contains(right), !merge);
    }
    let mut arena = NodeArena::new();
    let root = arena.alloc(true, 4, vec![], None);
    let leaf = arena.node_mut(root).unwrap();
    leaf.unbalanced = true;
    leaf.inodes = vec![item(1, 1)];
    arena
        .rebalance(
            root,
            256,
            0.5,
            &mut TestNodeSource::default(),
            &mut RecordingSink::default(),
        )
        .unwrap();
    assert_eq!(arena.node(root).unwrap().inodes.len(), 1);
}

#[test]
fn mutation_guard_node_inline_header_and_record_bounds() {
    let mut empty = [0; BUCKET_HEADER_SIZE];
    assert!(
        NodeData::from_inline_page(&empty)
            .unwrap()
            .inodes
            .is_empty()
    );
    empty[0] = 4;
    assert!(matches!(
        NodeData::from_inline_page(&empty),
        Err(Error::Invalid)
    ));
    let leaf = NodeData {
        is_leaf: true,
        pgid: 0,
        inodes: vec![item(1, 1), item(2, 1)],
    };
    let mut bytes = vec![0; leaf.serialized_size()];
    leaf.write_to_buffer(&mut bytes, 0, 0).unwrap();
    let mut gap = bytes.clone();
    gap.insert(50, 0);
    // Second payload begins at 51, relative to its own slot at 32.
    put_u32(&mut gap, 36, 19).unwrap();
    assert_eq!(
        NodeData::from_page_bytes(&gap, Some(0)).unwrap().inodes[1].key(),
        &[2]
    );
    for (at, word) in [(36, 17), (40, 0), (40, u32::MAX)] {
        let mut invalid = bytes.clone();
        put_u32(&mut invalid, at, word).unwrap();
        assert!(matches!(
            NodeData::from_page_bytes(&invalid, Some(0)),
            Err(Error::Invalid)
        ));
    }
    for len in [16, 31, 32, 47, 48, bytes.len() - 1] {
        assert!(matches!(
            NodeData::from_page_bytes(&bytes[..len], Some(0)),
            Err(Error::Invalid)
        ));
        assert!(matches!(
            leaf.write_to_buffer(&mut vec![0; len], 0, 0),
            Err(Error::Invalid)
        ));
    }
}

#[test]
fn mutation_guard_node_build_tree_makes_progress() {
    // A broken termination condition can keep allocating one-child roots.
    // Start the deadline only after the worker is scheduled.
    let (ready, start) = std::sync::mpsc::sync_channel(0);
    let (send, done) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let leaves = (1..=4)
            .map(|key| NodeData {
                is_leaf: true,
                pgid: 0,
                inodes: vec![item(key, 1)],
            })
            .collect();
        let mut arena = NodeArena::new();
        ready.send(()).unwrap();
        let id = arena.build_tree(leaves, 96, DEFAULT_FILL_PERCENT);
        send.send((arena, id)).unwrap();
    });
    start.recv().unwrap();
    let (arena, id) = done
        .recv_timeout(std::time::Duration::from_millis(500))
        .expect("four leaves must converge to one root");
    worker.join().unwrap();
    let root = arena.node(id).unwrap();
    assert!(root.parent.is_none());
    assert_eq!(root.children.len(), 2);
    for (separator, &child) in root.inodes.iter().zip(&root.children) {
        let branch = arena.node(child).unwrap();
        assert_eq!(separator.key(), branch.inodes[0].key());
        assert_eq!(&branch.key, separator.key());
        assert_eq!(branch.parent, Some(id));
        assert_eq!(branch.children.len(), 2);
    }
}

#[test]
fn mutation_guard_node_branch_offsets_and_child_ids() {
    let branch = NodeData {
        is_leaf: false,
        pgid: 4,
        inodes: vec![
            Inode::new(0, 5, b"a".to_vec(), vec![]),
            Inode::new(0, 6, b"bc".to_vec(), vec![]),
        ],
    };
    let second = PAGE_HEADER_SIZE + BRANCH_PAGE_ELEMENT_SIZE;
    let mut bytes = vec![0; second + BRANCH_PAGE_ELEMENT_SIZE + 3];
    branch.write_to_buffer(&mut bytes, 4, 0).unwrap();
    assert_eq!(
        read_u32(&bytes, second + BRANCH_ELEM_POS_OFFSET).unwrap() as usize,
        BRANCH_PAGE_ELEMENT_SIZE + 1
    );
    assert_eq!(
        read_u32(&bytes, second + BRANCH_ELEM_KSIZE_OFFSET).unwrap(),
        2
    );
    assert_eq!(
        read_u64(&bytes, second + BRANCH_ELEM_PGID_OFFSET).unwrap(),
        6
    );
    let page = NodeData::from_page_bytes(&bytes, Some(4)).unwrap();
    assert_eq!(page.inodes.len(), 2);
    assert_eq!(page.inodes[0].pgid(), 5);
    assert_eq!(page.inodes[1].key(), b"bc");
    assert_eq!(page.inodes[1].pgid(), 6);
    put_u64(&mut bytes, second + BRANCH_ELEM_PGID_OFFSET, 0).unwrap();
    assert!(matches!(
        NodeData::from_page_bytes(&bytes, Some(4)),
        Err(Error::Invalid)
    ));
}

// Replay the six cache orders of BoltBranch against the production arena.
// Keep a separate oracle for payloads, child-page ownership and retired pages.
#[test]
fn branch_publication_preserves_separator_page_pairs() {
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for order in orders {
        for deleted in 0..64u8 {
            let mut arena = NodeArena::new();
            let root = arena.alloc(false, 8, vec![], None);
            let children = [1u8, 3, 5].map(|first| {
                let page = 9 + u64::from(first / 2);
                let id = arena.alloc(true, page, vec![first], Some(root));
                let node = arena.node_mut(id).unwrap();
                for k in [first, first + 1] {
                    node.inodes.push(item(k, usize::from(k)));
                    if deleted & (1 << (k - 1)) != 0 {
                        assert!(node.del(&[k]));
                    }
                }
                arena
                    .node_mut(root)
                    .unwrap()
                    .inodes
                    .push(Inode::new(0, page, vec![first], vec![]));
                id
            });
            arena.node_mut(root).unwrap().children = order.map(|i| children[i]).to_vec();

            let mut source = TestNodeSource::default();
            let mut sink = RecordingSink::default();
            arena
                .rebalance_all(root, 512, DEFAULT_FILL_PERCENT, &mut source, &mut sink)
                .unwrap();
            let published = arena
                .spill(root, 512, DEFAULT_FILL_PERCENT, &mut source, &mut sink)
                .unwrap();
            let parent = arena.node(root).unwrap();
            assert_eq!(parent.pgid, published);
            let mut old_pages = sink.freed;
            let mut records = Vec::new();
            let mut check_page = |node: &Node| {
                assert!(node.is_leaf && node.children.is_empty());
                if !sink.written.contains(&node.pgid) {
                    old_pages.push(node.pgid);
                }
                for entry in &node.inodes {
                    records.push((entry.key().clone(), entry.value().clone()));
                }
            };
            if parent.is_leaf {
                check_page(parent);
                assert_eq!(arena.len(), 1);
            } else {
                assert!(parent.inodes.len() >= 2);
                assert_eq!(parent.inodes.len(), parent.children.len());
                assert_eq!(arena.len(), parent.children.len() + 1);
                if parent.pgid == 8 {
                    assert_eq!(deleted, 0);
                }
                for pair in &parent.inodes {
                    let mut matches = parent
                        .children
                        .iter()
                        .map(|&id| arena.node(id).unwrap())
                        .filter(|child| child.pgid == pair.pgid());
                    let child = matches.next().expect("published child page is not live");
                    assert!(matches.next().is_none());
                    assert_eq!(child.parent, Some(root));
                    assert_eq!(
                        pair.key(),
                        child.inodes.first().unwrap().key(),
                        "stale published separator"
                    );
                    assert_eq!(pair.key(), &child.key);
                    check_page(child);
                }
                if deleted.count_ones() == 1 {
                    // bbolt takes the successor only for the first leaf.
                    let last = if deleted.trailing_zeros() < 4 { 5 } else { 3 };
                    assert_eq!(
                        parent.inodes.last().unwrap().key(),
                        &[last],
                        "wrong merge neighbour"
                    );
                }
            }
            if published == 8 {
                old_pages.push(published);
            }
            old_pages.sort_unstable();
            assert_eq!(
                old_pages,
                [8, 9, 10, 11],
                "page accounting {order:?}, {deleted:#08b}"
            );
            let expected: Vec<_> = (1u8..=6)
                .filter(|k| deleted & (1 << (k - 1)) == 0)
                .map(|k| (vec![k], vec![1; usize::from(k)]))
                .collect();
            assert_eq!(records, expected, "{order:?}, {deleted:#08b}");
        }
    }
}

#[test]
fn split_index_matches_the_declared_kani_domain() {
    // Reference splitIndex returns the last position visited if the
    // prefix fits completely. Derive it without accumulating entry sizes.
    for count in 0..=7u8 {
        let items: Vec<_> = (0..count).map(|i| item(i, 1)).collect();
        let last = items.len().saturating_sub(MIN_KEYS_PER_PAGE + 1);
        for threshold in 0..=usize::from(u8::MAX) {
            let fit = threshold.saturating_sub(PAGE_HEADER_SIZE) / (LEAF_PAGE_ELEMENT_SIZE + 2);
            assert_eq!(
                split_node_index(&items, LEAF_PAGE_ELEMENT_SIZE, threshold),
                fit.max(MIN_KEYS_PER_PAGE).min(last),
                "entries={count} threshold={threshold}"
            );
        }
    }
}
