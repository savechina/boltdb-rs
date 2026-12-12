//! Regression coverage for B+tree ordering, branch-root header updates, and
//! nested-bucket deletion discovered by the Go differential harness.

use boltdb::{DB, Options};

fn open(path: &std::path::Path) -> DB {
    DB::open_with(path, Options::default().page_size(4096).no_sync(true))
        .expect("open regression database")
}

fn keys(bucket: &boltdb::Bucket<'_>) -> Vec<Vec<u8>> {
    let mut keys = Vec::new();
    bucket
        .for_each(|key, _| {
            keys.push(key.to_vec());
            Ok(())
        })
        .expect("iterate bucket");
    keys
}

#[test]
fn prepend_to_split_leaf_preserves_all_keys_after_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prepend.db");
    {
        let db = open(&path);
        db.update(|tx| {
            let bucket = tx.create_bucket(b"b")?;
            bucket.put(&[0xc1], &[1u8; 108])?;
            bucket.put(&[0xf4, 0x3b], &vec![2u8; 16_868])?;
            bucket.put(&[0xa0], &[3u8; 75])?;
            Ok(())
        })
        .unwrap();
        db.view(|tx| {
            assert_eq!(
                keys(&tx.bucket(b"b").unwrap()),
                vec![vec![0xa0], vec![0xc1], vec![0xf4, 0x3b]]
            );
            Ok(())
        })
        .unwrap();
    }
    let db = open(&path);
    db.view(|tx| {
        assert_eq!(
            keys(&tx.bucket(b"b").unwrap()),
            vec![vec![0xa0], vec![0xc1], vec![0xf4, 0x3b]]
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn deleting_nested_bucket_with_overflow_subtree_is_not_double_freed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("delete-overflow.db");
    {
        let db = open(&path);
        db.update(|tx| {
            let root = tx.create_bucket(b"root")?;
            let a = root.create_bucket(b"a")?;
            let deep = a.create_bucket(b"deep")?;
            deep.put(&[0xc1], &[1u8; 108])?;
            deep.put(&[0xf4, 0x3b], &vec![2u8; 16_868])?;
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            tx.bucket(b"root").unwrap().delete_bucket(b"a")?;
            Ok(())
        })
        .unwrap();
    }
    let db = open(&path);
    db.view(|tx| {
        assert!(tx.bucket(b"root").unwrap().bucket(b"a").is_none());
        Ok(())
    })
    .unwrap();
}

#[test]
fn deleting_child_keeps_values_when_bucket_root_is_a_branch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("branch-root-delete.db");
    {
        let db = open(&path);
        db.update(|tx| {
            let root = tx.create_bucket(b"root")?;
            root.put(&[0x69, 0x3d, 0x59], &[1u8; 78])?;
            root.put(&[0xe1, 0x7a], &vec![2u8; 16_868])?;
            root.put(&[0xeb, 0x5e, 0x6c, 0xf0, 0x23], &[3u8; 38])?;
            root.create_bucket(b"a")?;
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            tx.bucket(b"root").unwrap().delete_bucket(b"a")?;
            Ok(())
        })
        .unwrap();
        db.view(|tx| {
            assert_eq!(
                keys(&tx.bucket(b"root").unwrap()),
                vec![
                    vec![0x69, 0x3d, 0x59],
                    vec![0xe1, 0x7a],
                    vec![0xeb, 0x5e, 0x6c, 0xf0, 0x23],
                ]
            );
            Ok(())
        })
        .unwrap();
    }
    let db = open(&path);
    db.view(|tx| {
        assert_eq!(keys(&tx.bucket(b"root").unwrap()).len(), 3);
        Ok(())
    })
    .unwrap();
}

#[test]
fn recreating_child_under_branch_root_uses_the_owning_leaf() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("branch-root-recreate.db");
    {
        let db = open(&path);
        db.update(|tx| {
            let root = tx.create_bucket(b"root")?;
            root.put(&[0x69, 0x3d, 0x59], &[1u8; 78])?;
            root.put(&[0xe1, 0x7a], &vec![2u8; 16_868])?;
            root.put(&[0xeb, 0x5e, 0x6c, 0xf0, 0x23], &[3u8; 38])?;
            root.create_bucket(b"a")?;
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            tx.bucket(b"root").unwrap().delete_bucket(b"a")?;
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            let root = tx.bucket(b"root").unwrap();
            root.create_bucket_if_not_exists(b"a")?
                .create_bucket_if_not_exists(b"deep")?;
            Ok(())
        })
        .unwrap();
    }
    let db = open(&path);
    db.view(|tx| {
        let a = tx.bucket(b"root").unwrap().bucket(b"a").unwrap();
        assert!(a.bucket(b"deep").is_some());
        Ok(())
    })
    .unwrap();
}

#[test]
fn inline_conversion_preserves_sorted_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inline-order.db");
    {
        let db = open(&path);
        db.update(|tx| {
            let root = tx.create_bucket(b"root")?;
            let a = root.create_bucket(b"a")?;
            a.put(&[0xf4], b"last")?;
            a.put(&[0x5a], b"first")?;
            a.create_bucket(b"deep")?;
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            tx.bucket(b"root")
                .unwrap()
                .bucket(b"a")
                .unwrap()
                .delete_bucket(b"deep")?;
            Ok(())
        })
        .unwrap();
        db.view(|tx| {
            assert_eq!(
                keys(&tx.bucket(b"root").unwrap().bucket(b"a").unwrap()),
                vec![vec![0x5a], vec![0xf4]]
            );
            Ok(())
        })
        .unwrap();
    }
    let db = open(&path);
    db.view(|tx| {
        assert_eq!(
            keys(&tx.bucket(b"root").unwrap().bucket(b"a").unwrap()),
            vec![vec![0x5a], vec![0xf4]]
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn deleting_large_branch_tree_keeps_file_valid() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large-delete.db");
    {
        let db = open(&path);
        db.update(|tx| {
            let bucket = tx.create_bucket(b"big")?;
            bucket.put(b"blob", &vec![7u8; 16 * 1024])?;
            for i in 0..200u32 {
                bucket.put(&i.to_be_bytes(), &vec![9u8; 4096])?;
            }
            Ok(())
        })
        .unwrap();
        db.update(|tx| tx.delete_bucket(b"big")).unwrap();
    }
    let db = open(&path);
    db.view(|tx| {
        assert!(tx.bucket(b"big").is_none());
        Ok(())
    })
    .unwrap();
}

#[test]
fn delete_recreate_parent_then_create_child_persists_empty_child() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recreate-empty-child.db");
    {
        let db = open(&path);
        db.update(|tx| {
            let root = tx.create_bucket(b"root")?;
            root.create_bucket(b"a")?;
            tx.bucket(b"root").unwrap().delete_bucket(b"a")?;
            let a = tx.bucket(b"root").unwrap().create_bucket(b"a")?;
            a.create_bucket(b"deep")?;
            Ok(())
        })
        .unwrap();
    }
    let db = open(&path);
    db.view(|tx| {
        let root = tx.bucket(b"root").unwrap();
        let a = root.bucket(b"a").expect("recreated parent");
        let deep = a.bucket(b"deep").expect("child created after recreate");
        assert_eq!(deep.sequence()?, 0);
        assert!(keys(&deep).is_empty());
        Ok(())
    })
    .unwrap();
}

#[test]
fn empty_top_level_inline_bucket_reopens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty-inline.db");
    {
        let db = open(&path);
        db.update(|tx| {
            tx.create_bucket(b"empty")?;
            Ok(())
        })
        .unwrap();
    }
    let db = open(&path);
    db.view(|tx| {
        let empty = tx.bucket(b"empty").expect("empty inline bucket");
        assert_eq!(empty.sequence()?, 0);
        assert!(keys(&empty).is_empty());
        Ok(())
    })
    .unwrap();
}
