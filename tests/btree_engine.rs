//! Live B+tree engine behavior (Phase 12). Detailed split/rebalance mechanics
//! are exercised by `src/node.rs`; these tests pin the public observable tree
//! invariants across a durable multi-level tree.
mod common;

use boltdb::{DB, Error, Options};

fn opts() -> Options {
    Options::default().page_size(512)
}

fn insert_keys(db: &DB, bucket: &[u8], range: std::ops::Range<u32>) {
    db.update(|tx| {
        let bucket = tx.create_bucket(bucket)?;
        for key in range {
            bucket.put(
                format!("{key:08}").as_bytes(),
                format!("value-{key}").as_bytes(),
            )?;
        }
        Ok(())
    })
    .expect("insert engine keys");
}

#[test]
fn multi_level_tree_preserves_sorted_traversal_after_reopen() {
    let temp = common::TempDb::new();
    {
        let db = DB::open_with(temp.path(), opts()).unwrap();
        insert_keys(&db, b"engine", 0..2_000);
    }

    let db = DB::open_with(temp.path(), opts()).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"engine").ok_or(Error::BucketNotFound)?;
        let cursor = bucket.cursor();
        let mut expected = 0_u32;
        while let Some(entry) = cursor.next() {
            let key = format!("{expected:08}");
            assert_eq!(entry.key(), key.as_bytes());
            assert_eq!(entry.value(), Some(format!("value-{expected}").as_bytes()));
            expected += 1;
        }
        assert_eq!(expected, 2_000);

        let cursor = bucket.cursor();
        let last = cursor.last().expect("non-empty tree");
        assert_eq!(last.key(), b"00001999");
        let mut backwards = 1_999_u32;
        while let Some(entry) = cursor.prev() {
            backwards -= 1;
            assert_eq!(entry.key(), format!("{backwards:08}").as_bytes());
            if backwards == 0 {
                break;
            }
        }
        assert_eq!(backwards, 0);
        Ok(())
    })
    .unwrap();
}

#[test]
fn engine_delete_rebalances_and_keeps_boundaries() {
    let temp = common::TempDb::new();
    let db = DB::open_with(temp.path(), opts()).unwrap();
    insert_keys(&db, b"engine", 0..500);

    db.update(|tx| {
        let bucket = tx.bucket(b"engine").expect("engine bucket");
        for key in (0..500_u32).step_by(2) {
            bucket.delete(format!("{key:08}").as_bytes())?;
        }
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let bucket = tx.bucket(b"engine").expect("engine bucket");
        let mut keys = Vec::new();
        bucket.for_each(|key, value| {
            assert!(value.is_some(), "odd keys retain values");
            keys.push(key.to_vec());
            Ok(())
        })?;
        let expected: Vec<_> = (1..500_u32)
            .step_by(2)
            .map(|key| format!("{key:08}").into_bytes())
            .collect();
        assert_eq!(keys, expected);
        Ok(())
    })
    .unwrap();
}

#[test]
fn deep_tree_spills_more_than_two_levels_and_round_trips() {
    let temp = common::TempDb::new();
    let count = 1_000_u32;
    {
        let db = DB::open_with(temp.path(), opts()).unwrap();
        db.update(|tx| {
            let bucket = tx.create_bucket(b"deep")?;
            for key in 0..count {
                bucket.put(format!("{key:08}").as_bytes(), vec![b'v'; 96].as_slice())?;
            }
            Ok(())
        })
        .unwrap();
    }

    let db = DB::open_with(temp.path(), opts()).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"deep").ok_or(Error::BucketNotFound)?;
        assert!(
            bucket.stats().depth >= 3,
            "expected a durable depth-3 tree, got {:?}",
            bucket.stats()
        );
        for key in 0..count {
            let expected = format!("{key:08}");
            assert_eq!(
                bucket.get(expected.as_bytes()),
                Some(&[b'v'; 96][..]),
                "missing {expected}"
            );
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn lazy_read_materializes_only_the_touched_path() {
    let temp = common::TempDb::new();
    {
        let db = DB::open_with(temp.path(), opts()).unwrap();
        insert_keys(&db, b"lazy", 0..2_000);
    }

    let db = DB::open_with(temp.path(), opts()).unwrap();
    let before = db.stats().tx_stats.node_count;
    db.view(|tx| {
        let bucket = tx.bucket(b"lazy").ok_or(Error::BucketNotFound)?;
        assert_eq!(bucket.get(b"00000042"), Some(b"value-42".as_slice()));
        let _ = tx;
        Ok(())
    })
    .unwrap();
    let loaded = db.stats().tx_stats.node_count - before;
    assert!(
        loaded <= 4,
        "one point read materialized {loaded} nodes; lazy path expected <= 4"
    );
}

#[test]
fn small_nested_bucket_is_written_inline() {
    let temp = common::TempDb::new();
    {
        let db = DB::open_with(temp.path(), opts()).unwrap();
        db.update(|tx| {
            let root = tx.create_bucket(b"root")?;
            root.put(b"root-record", b"root-value")?;
            let child = root.create_bucket(b"inline")?;
            child.put(b"a", b"one")?;
            child.put(b"b", b"two")?;
            Ok(())
        })
        .unwrap();
    }

    let db = DB::open_with(temp.path(), opts()).unwrap();
    db.view(|tx| {
        let root = tx.bucket(b"root").ok_or(Error::BucketNotFound)?;
        let child = root.bucket(b"inline").ok_or(Error::BucketNotFound)?;
        let stats = child.stats();
        assert_eq!(
            stats.inline_bucket_n, 1,
            "small nested bucket was not inline: {stats:?}"
        );
        assert!(stats.inline_bucket_inuse > 0);
        assert_eq!(child.get(b"a"), Some(b"one".as_slice()));
        assert_eq!(child.get(b"b"), Some(b"two".as_slice()));
        Ok(())
    })
    .unwrap();
}
