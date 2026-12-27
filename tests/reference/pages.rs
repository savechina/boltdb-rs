//! Read fixtures prepared by bbolt. Only mutate disposable copies.
use super::{NodeData, Path, read_page, revert_meta_page, xray};
use crate::{CheckOptions, DB, Options, Tx};
use serde_json::{Value, json};
use std::fs;

fn messages(tx: &Tx<'_>, page_id: Option<u64>) -> Vec<String> {
    tx.check(CheckOptions {
        page_id,
        ..Default::default()
    })
    .into_iter()
    .map(|e| e.message)
    .collect()
}

fn open(path: &Path) -> DB {
    DB::open_with(path, Options::default().page_size(4096)).unwrap()
}

fn node(path: &Path, id: u64) -> NodeData {
    let (_, data) = read_page(path, id).unwrap();
    NodeData::from_page_bytes(&data, Some(id)).unwrap()
}

fn snapshot(path: &Path) -> Value {
    let db = open(path);
    let tx = db.begin().unwrap();
    assert!(messages(&tx, None).is_empty());
    let b = tx.bucket(b"data").unwrap();
    let values = ["0123", "1234b", "0246"].map(|key| {
        json!(
            b.get(key.as_bytes())
                .map(|v| std::str::from_utf8(v).unwrap())
        )
    });
    drop(b);
    tx.rollback().unwrap();
    db.close().unwrap();
    json!(values)
}

fn revert(path: &Path) -> Value {
    let before = snapshot(path);
    revert_meta_page(path).unwrap();
    json!([before, snapshot(path)])
}

fn search(path: &Path, bucket: bool) -> Value {
    let paths = if bucket {
        xray::find_paths_to_key_bucket(path, b"0451A")
    } else {
        xray::find_paths_to_key(path, &[], b"0451")
    }
    .unwrap();
    let leaf = node(path, *paths[0].last().unwrap());
    assert!(leaf.is_leaf);
    let first = leaf.inodes.first().unwrap().key();
    let last = leaf.inodes.last().unwrap().key();
    json!([
        paths,
        std::str::from_utf8(first).unwrap(),
        std::str::from_utf8(last).unwrap()
    ])
}

fn recursive(path: &Path) -> Vec<String> {
    let db = open(path);
    let tx = db.begin_writable().unwrap();
    let errors = messages(&tx, None);
    tx.commit().unwrap();
    db.close().unwrap();
    errors
}

fn scoped(path: &Path, nested: bool) -> Value {
    let db = open(path);
    let tx = db.begin().unwrap();
    let result = if nested {
        let root = tx.bucket(b"parentBucket").unwrap().root();
        json!([root, messages(&tx, Some(root))])
    } else {
        let root = tx.bucket(b"data").unwrap().root();
        let branch = node(path, root);
        assert!(!branch.is_leaf);
        Value::Array(
            branch
                .inodes
                .iter()
                .map(|i| json!([i.pgid(), messages(&tx, Some(i.pgid()))]))
                .collect(),
        )
    };
    tx.rollback().unwrap();
    db.close().unwrap();
    result
}

#[test]
fn paired() {
    let Some(output) = std::env::var_os("BOLTDB_PAGES_OUTPUT") else {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir.path().join("empty"));
        db.view(|tx| {
            assert!(messages(tx, None).is_empty());
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
        return;
    };
    let seed = std::path::PathBuf::from(std::env::var_os("BOLTDB_PAGES_DIR").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let input = |name: &str| {
        let path = dir.path().join(name);
        fs::copy(seed.join(name), &path).unwrap();
        path
    };
    let observed = json!({
        "TestRevertMetaPage":revert(&input("revert")),
        "TestFindPathsToKey":search(&input("0451"),false),
        "TestFindPathsToKey_Bucket":search(&input("0451A"),true),
        "TestTx_RecursivelyCheckPages_MisplacedPage":recursive(&input("misplaced")),
        "TestTx_RecursivelyCheckPages_CorruptedLeaf":recursive(&input("corrupted")),
        "TestTx_Check_CorruptPage":scoped(&input("scoped"),false),
        "TestTx_Check_WithNestBucket":scoped(&input("nested"),true)
    });
    fs::write(output, serde_json::to_vec(&observed).unwrap()).unwrap();
}
