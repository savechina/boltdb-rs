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
