//! US2 (T026/T028): public KV via managed update/view — put/commit/reopen/get,
//! read-your-writes, rollback, read-only rejection, key validation.
mod common;

use boltdb::{DB, Error, Options, Tx};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

fn opts() -> Options {
    Options::default().page_size(4096)
}

#[test]
fn update_put_commit_reopen_view_get() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"users")?;
            b.put(b"alice", b"1")?;
            b.put(b"bob", b"2")?;
            Ok(())
        })
        .unwrap();
    }
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"users").ok_or(Error::BucketNotFound)?;
        assert_eq!(b.get(b"alice"), Some(b"1".as_slice()));
        assert_eq!(b.get(b"bob"), Some(b"2".as_slice()));
        assert_eq!(b.get(b"missing"), None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn write_tx_sees_own_writes() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        b.put(b"k", b"v")?;
        assert_eq!(b.get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn rollback_discards_changes() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        let r = db.update(|tx| {
            let b = tx.create_bucket(b"b")?;
            b.put(b"k", b"v")?;
            Err(Error::Invalid)
        });
        assert!(matches!(r, Err(Error::Invalid)));
    }
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        assert!(tx.bucket(b"b").is_none());
        Ok(())
    })
    .unwrap();
}

#[test]
fn view_rejects_writes() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let r = db.view(|tx| {
        tx.create_bucket(b"b")?;
        Ok(())
    });
    assert!(matches!(r, Err(Error::TxNotWritable)));
}

#[test]
fn empty_key_rejected() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let r = db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        b.put(b"", b"v")?;
        Ok(())
    });
    assert!(matches!(r, Err(Error::KeyRequired)));
}

#[test]
fn delete_and_replace() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        b.put(b"k", b"v1")?;
        b.put(b"k", b"v2")?;
        assert_eq!(b.get(b"k"), Some(b"v2".as_slice()));
        b.delete(b"k")?;
        assert_eq!(b.get(b"k"), None);
        b.delete(b"absent")?; // no-op
        Ok(())
    })
    .unwrap();
}

#[test]
fn cursor_traversal_and_for_each() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        b.put(b"a", b"1")?;
        b.put(b"b", b"2")?;
        b.put(b"c", b"3")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        let c = b.cursor();
        assert_eq!(c.first().unwrap().key(), b"a");
        assert_eq!(c.next().unwrap().key(), b"b");
        assert_eq!(c.next().unwrap().key(), b"c");
        assert!(c.next().is_none()); // end
        assert_eq!(c.last().unwrap().key(), b"c");
        assert_eq!(c.prev().unwrap().key(), b"b");
        assert_eq!(c.seek(b"bb").unwrap().key(), b"c"); // nearest >=
        // for_each in order
        let mut keys = Vec::new();
        b.for_each(|k, v| {
            keys.push(k.to_vec());
            assert!(v.is_some());
            Ok(())
        })?;
        assert_eq!(keys, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
        Ok(())
    })
    .unwrap();
}

#[test]
fn tx_for_each_buckets() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"z")?;
        tx.create_bucket(b"a")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let mut names = Vec::new();
        tx.for_each(|name, _b| {
            names.push(name.to_vec());
            Ok(())
        })?;
        assert_eq!(names, vec![b"a".to_vec(), b"z".to_vec()]); // sorted
        Ok(())
    })
    .unwrap();
}

#[test]
fn nested_buckets_and_sequences() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            let root = tx.create_bucket(b"root")?;
            let child = root.create_bucket(b"child")?;
            child.put(b"k", b"v")?;
            let grand = child.create_bucket(b"grand")?;
            grand.put(b"gk", b"gv")?;
            // sequences
            assert_eq!(root.next_sequence()?, 1);
            assert_eq!(root.next_sequence()?, 2);
            assert_eq!(root.sequence()?, 2);
            child.set_sequence(100)?;
            Ok(())
        })
        .unwrap();
    }
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        let root = tx.bucket(b"root").unwrap();
        let child = root.bucket(b"child").expect("child");
        assert_eq!(child.get(b"k"), Some(b"v".as_slice()));
        let grand = child.bucket(b"grand").expect("grand");
        assert_eq!(grand.get(b"gk"), Some(b"gv".as_slice()));
        assert_eq!(root.sequence()?, 2);
        assert_eq!(child.sequence()?, 100);
        // for_each_bucket lists children
        let mut names = Vec::new();
        root.for_each_bucket(|n, _b| {
            names.push(n.to_vec());
            Ok(())
        })?;
        assert_eq!(names, vec![b"child".to_vec()]);
        Ok(())
    })
    .unwrap();
}

#[test]
fn nested_bucket_isolation() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let a = tx.create_bucket(b"a")?;
        let b = tx.create_bucket(b"b")?;
        a.put(b"key", b"in-a")?;
        b.put(b"key", b"in-b")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"a").unwrap().get(b"key"),
            Some(b"in-a".as_slice())
        );
        assert_eq!(
            tx.bucket(b"b").unwrap().get(b"key"),
            Some(b"in-b".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn large_bucket_multipage_split_and_reopen() {
    let t = common::TempDb::new();
    let n = 2000u32;
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"big")?;
            for i in 0..n {
                let k = format!("key{:06}", i);
                let v = format!("value{:06}", i);
                b.put(k.as_bytes(), v.as_bytes())?;
            }
            Ok(())
        })
        .unwrap();
    }
    // file must have grown beyond a single page (branch + leaves)
    let sz = std::fs::metadata(t.path()).unwrap().len();
    assert!(
        sz > (4096 * 5) as u64,
        "expected multi-page file, got {sz} bytes"
    );
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"big").unwrap();
        for i in 0..n {
            let k = format!("key{:06}", i);
            let v = format!("value{:06}", i);
            assert_eq!(b.get(k.as_bytes()), Some(v.as_bytes()), "missing {k}");
        }
        // cursor walks all in order
        let c = b.cursor();
        let mut count = 0;
        let mut e = c.first();
        while let Some(entry) = e {
            let expected = format!("key{:06}", count);
            assert_eq!(entry.key(), expected.as_bytes());
            count += 1;
            e = c.next();
        }
        assert_eq!(count, n);
        Ok(())
    })
    .unwrap();
}

#[test]
fn manual_begin_writable_commit_reopen() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        let tx = db.begin_writable().unwrap();
        let b = tx.create_bucket(b"m").unwrap();
        b.put(b"k", b"v").unwrap();
        tx.commit().unwrap();
    }
    let db = DB::open_with(t.path(), opts()).unwrap();
    let tx = db.begin().unwrap();
    let b = tx.bucket(b"m").unwrap();
    assert_eq!(b.get(b"k"), Some(b"v".as_slice()));
    tx.rollback().unwrap();
}

#[test]
fn manual_rollback_discards() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        let tx = db.begin_writable().unwrap();
        tx.create_bucket(b"m").unwrap().put(b"k", b"v").unwrap();
        tx.rollback().unwrap();
    }
    let db = DB::open_with(t.path(), opts()).unwrap();
    let tx = db.begin().unwrap();
    assert!(tx.bucket(b"m").is_none());
    tx.rollback().unwrap();
}

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn handles_are_send_sync() {
    assert_send_sync::<DB>();
    assert_send_sync::<Tx<'static>>();
    assert_send_sync::<boltdb::Bucket<'static>>();
    assert_send_sync::<boltdb::Cursor<'static>>();
}

#[test]
fn write_to_produces_valid_snapshot() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    let tx = db.begin().unwrap();
    let mut buf = Vec::new();
    tx.write_to(&mut buf).unwrap();
    assert_eq!(buf.len() as u64, tx.size());
    tx.rollback().unwrap();
    // the snapshot is itself a valid database
    let t2 = common::TempDb::new();
    std::fs::write(t2.path(), &buf).unwrap();
    let db2 = DB::open_with(t2.path(), opts()).unwrap();
    db2.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn copy_file_and_same_file_rejection() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    let tx = db.begin().unwrap();
    let dest = t.path().with_extension("copy.db");
    tx.copy_file(&dest).unwrap();
    // same-file rejection
    assert!(tx.copy_file(t.path()).is_err());
    tx.rollback().unwrap();
    let db2 = DB::open_with(&dest, opts()).unwrap();
    db2.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn move_bucket_between_namespaces() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let a = tx.create_bucket(b"a")?;
        a.create_bucket(b"child")?.put(b"k", b"v")?;
        let b = tx.create_bucket(b"b")?;
        // move a.child -> b.child
        tx.move_bucket(b"child", Some(&a), Some(&b))?;
        assert!(a.bucket(b"child").is_none());
        assert_eq!(b.bucket(b"child").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert!(tx.bucket(b"a").unwrap().bucket(b"child").is_none());
        assert_eq!(
            tx.bucket(b"b").unwrap().bucket(b"child").unwrap().get(b"k"),
            Some(b"v".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn move_bucket_errors() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let a = tx.create_bucket(b"a")?;
        a.create_bucket(b"c")?;
        // same source/dest
        assert!(matches!(
            tx.move_bucket(b"c", Some(&a), Some(&a)),
            Err(Error::SameBuckets)
        ));
        // both None (root -> root)
        assert!(matches!(
            tx.move_bucket(b"a", None, None),
            Err(Error::SameBuckets)
        ));
        // missing child
        assert!(matches!(
            tx.move_bucket(b"nope", Some(&a), None),
            Err(Error::BucketNotFound)
        ));
        Ok(())
    })
    .unwrap();
}

#[test]
fn move_bucket_rejects_cross_database_handles() {
    let left = common::TempDb::new();
    let right = common::TempDb::new();
    let db1 = DB::open_with(left.path(), opts()).unwrap();
    let db2 = DB::open_with(right.path(), opts()).unwrap();
    db1.update(|tx| {
        tx.create_bucket(b"a")?.create_bucket(b"child")?;
        tx.create_bucket(b"b")?;
        Ok(())
    })
    .unwrap();
    db2.update(|tx| {
        tx.create_bucket(b"foreign")?;
        Ok(())
    })
    .unwrap();

    let tx1 = db1.begin_writable().unwrap();
    let tx2 = db2.begin_writable().unwrap();
    let source = tx1.bucket(b"a").unwrap();
    let dest = tx2.bucket(b"foreign").unwrap();
    assert!(matches!(
        tx1.move_bucket(b"child", Some(&source), Some(&dest)),
        Err(Error::DifferentDB)
    ));
    tx1.rollback().unwrap();
    tx2.rollback().unwrap();
}

#[test]
fn move_bucket_rejects_cross_transaction_handles() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"a")?.create_bucket(b"child")?;
        tx.create_bucket(b"b")?;
        Ok(())
    })
    .unwrap();

    let writer = db.begin_writable().unwrap();
    let reader = db.begin().unwrap();
    let source = writer.bucket(b"a").unwrap();
    let dest = reader.bucket(b"b").unwrap();
    assert!(matches!(
        writer.move_bucket(b"child", Some(&source), Some(&dest)),
        Err(Error::DifferentDB)
    ));
    writer.rollback().unwrap();
    reader.rollback().unwrap();
}

#[test]
fn read_only_create_bucket_if_not_exists_requires_writable() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let root = tx.create_bucket(b"root")?;
        root.create_bucket(b"existing")?;
        Ok(())
    })
    .unwrap();
    db.close().unwrap();

    let db = DB::open_with(t.path(), opts().read_only(true)).unwrap();
    let tx = db.begin().unwrap();
    let root = tx.bucket(b"root").unwrap();
    assert!(matches!(
        root.create_bucket_if_not_exists(b"existing"),
        Err(Error::TxNotWritable)
    ));
    assert!(matches!(
        root.create_bucket_if_not_exists(b"missing"),
        Err(Error::TxNotWritable)
    ));
    assert!(matches!(
        tx.create_bucket_if_not_exists(b"root"),
        Err(Error::TxNotWritable)
    ));
    assert!(matches!(
        tx.create_bucket_if_not_exists(b"missing"),
        Err(Error::TxNotWritable)
    ));
    tx.rollback().unwrap();
}

#[test]
fn inline_bucket_stats_exclude_bucket_header() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"root")?
            .create_bucket(b"child")?
            .put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let stats = tx
            .bucket(b"root")
            .unwrap()
            .bucket(b"child")
            .unwrap()
            .stats();
        assert_eq!(stats.inline_bucket_n, 1);
        assert_eq!(stats.inline_bucket_inuse, 34);
        Ok(())
    })
    .unwrap();
}

#[test]
fn delete_nested_bucket_key_is_rejected() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let root = tx.create_bucket(b"root")?;
        root.create_bucket(b"child")?.put(b"k", b"v")?;
        assert!(matches!(
            root.delete(b"child"),
            Err(Error::IncompatibleValue)
        ));
        assert!(root.bucket(b"child").is_some());
        assert_eq!(
            root.bucket(b"child").unwrap().get(b"k"),
            Some(b"v".as_slice())
        );
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert!(tx.bucket(b"root").unwrap().bucket(b"child").is_some());
        Ok(())
    })
    .unwrap();
}

#[test]
fn delete_bucket_matches_reference_kind_errors() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let root = tx.create_bucket(b"root")?;
        root.create_bucket(b"bucket")?.put(b"k", b"v")?;
        root.put(b"record", b"value")?;

        assert!(matches!(
            tx.delete_bucket(b"missing"),
            Err(Error::BucketNotFound)
        ));
        assert!(matches!(
            root.delete_bucket(b"record"),
            Err(Error::IncompatibleValue)
        ));
        assert_eq!(root.get(b"record"), Some(b"value".as_slice()));
        assert!(root.bucket(b"bucket").is_some());
        Ok(())
    })
    .unwrap();
}

#[test]
fn move_bucket_checks_source_before_same_destination() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let root = tx.create_bucket(b"root")?;
        root.put(b"record", b"value")?;

        assert!(matches!(
            tx.move_bucket(b"record", Some(&root), Some(&root)),
            Err(Error::IncompatibleValue)
        ));
        assert!(matches!(
            tx.move_bucket(b"missing", Some(&root), Some(&root)),
            Err(Error::BucketNotFound)
        ));
        assert_eq!(root.get(b"record"), Some(b"value".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn create_bucket_over_record_is_rejected() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let root = tx.create_bucket(b"root")?;
        root.put(b"record", b"value")?;
        assert!(matches!(
            root.create_bucket(b"record"),
            Err(Error::IncompatibleValue)
        ));
        assert_eq!(root.get(b"record"), Some(b"value".as_slice()));
        assert!(tx.bucket(b"record").is_none());
        Ok(())
    })
    .unwrap();
}

#[test]
fn move_bucket_over_destination_record_is_rejected() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let source = tx.create_bucket(b"source")?;
        source.create_bucket(b"child")?.put(b"k", b"v")?;
        let dest = tx.create_bucket(b"dest")?;
        dest.put(b"child", b"record")?;

        assert!(matches!(
            tx.move_bucket(b"child", Some(&source), Some(&dest)),
            Err(Error::IncompatibleValue)
        ));
        assert!(source.bucket(b"child").is_some());
        assert_eq!(dest.get(b"child"), Some(b"record".as_slice()));
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        assert!(tx.bucket(b"source").unwrap().bucket(b"child").is_some());
        assert_eq!(
            tx.bucket(b"dest").unwrap().get(b"child"),
            Some(b"record".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn stats_snapshot() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    // Writable transactions accrue operation counters, but bbolt tx gauges
    // count only read transactions.
    let s = db.stats();
    assert_eq!(s.tx_n, 0);
    assert_eq!(s.open_tx_n, 0);
    assert!(s.tx_stats.page_count > 0);
    assert!(s.tx_stats.page_alloc > 0);
    assert!(s.tx_stats.spill > 0);
    assert!(s.tx_stats.write > 0);
    assert!(s.tx_stats.write_time_ns > 0);
    assert!(s.free_alloc >= 0);
    assert!(s.freelist_inuse > 0);
    // Cursor creation is counted per tx.
    db.view(|tx| {
        let _c = tx.bucket(b"b").unwrap().cursor();
        assert!(tx.stats().cursor_count >= 1);
        assert!(tx.stats().node_count >= 1);
        Ok(())
    })
    .unwrap();
    assert_eq!(db.stats().tx_n, 1);
    assert_eq!(db.stats().open_tx_n, 0);
    // Signed difference (FR-038): out-of-order snapshots may be negative.
    let a = boltdb::TxStats {
        page_count: 5,
        ..Default::default()
    };
    let b = boltdb::TxStats {
        page_count: 9,
        ..Default::default()
    };
    assert_eq!(a.difference(&b).page_count, -4);
}

#[test]
fn transaction_gauges_count_only_read_transactions() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    assert_eq!(db.stats().tx_n, 0);
    assert_eq!(db.stats().open_tx_n, 0);

    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    assert_eq!(db.stats().tx_n, 0);
    assert_eq!(db.stats().open_tx_n, 0);

    let tx = db.begin().unwrap();
    assert_eq!(db.stats().tx_n, 1);
    assert_eq!(db.stats().open_tx_n, 1);
    tx.rollback().unwrap();
    assert_eq!(db.stats().tx_n, 1);
    assert_eq!(db.stats().open_tx_n, 0);
}

#[test]
fn writable_bucket_stats_include_staged_edits() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"stats")?;
        b.put(b"one", b"1")?;
        b.put(b"two", b"22")?;
        Ok(())
    })
    .unwrap();

    let tx = db.begin_writable().unwrap();
    let b = tx.bucket(b"stats").unwrap();
    let before = b.stats();
    assert_eq!(before.key_n, 2);

    b.put(b"three", b"333").unwrap();
    let after_put = b.stats();
    assert_eq!(after_put.key_n, 3);
    assert!(after_put.leaf_inuse > before.leaf_inuse);

    b.delete(b"three").unwrap();
    let after_delete = b.stats();
    assert_eq!(after_delete.key_n, 2);
    tx.rollback().unwrap();
}

#[test]
fn db_stats_empty_freelist_inuse_is_zero() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let stats = db.stats();
    assert_eq!(stats.free_page_n, 0);
    assert_eq!(stats.pending_page_n, 0);
    assert_eq!(
        stats.freelist_inuse, 0,
        "empty freelist must match Go MemUsed()=0"
    );
}

#[test]
fn db_accessors_and_close() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    assert!(db.is_open());
    assert!(!db.is_read_only());
    assert_eq!(db.path(), t.path());
    db.set_no_sync(true);
    assert!(db.no_sync());
    db.set_max_batch_size(500).unwrap();
    assert_eq!(db.max_batch_size(), 500);
    db.set_alloc_size(1 << 20).unwrap();
    assert_eq!(db.alloc_size(), 1 << 20);
    db.sync().unwrap();
    db.clone().close().unwrap();
    assert!(!db.is_open());
    assert!(db.sync().is_err());
}

#[test]
fn close_waits_for_pending_read_tx() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let tx = db.begin().unwrap();
    let closer = db.clone();
    let (done_tx, done_rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        done_tx.send(closer.close()).unwrap();
    });

    while db.is_open() {
        thread::yield_now();
    }
    assert!(done_rx.recv_timeout(Duration::from_millis(100)).is_err());

    tx.rollback().unwrap();
    done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("close did not wake after reader released")
        .unwrap();
    handle.join().unwrap();
}

#[test]
fn close_waits_for_pending_writable_tx() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let tx = db.begin_writable().unwrap();
    let closer = db.clone();
    let (done_tx, done_rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        done_tx.send(closer.close()).unwrap();
    });

    while db.is_open() {
        thread::yield_now();
    }
    assert!(done_rx.recv_timeout(Duration::from_millis(100)).is_err());

    tx.rollback().unwrap();
    done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("close did not wake after writer released")
        .unwrap();
    handle.join().unwrap();
}

#[test]
fn operations_are_rejected_after_close() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let handle = db.clone();
    db.close().unwrap();

    assert!(matches!(handle.begin(), Err(Error::DatabaseNotOpen)));
    assert!(matches!(
        handle.begin_writable(),
        Err(Error::DatabaseNotOpen)
    ));
    assert!(matches!(
        handle.view(|_| Ok(())),
        Err(Error::DatabaseNotOpen)
    ));
    assert!(matches!(
        handle.update(|_| Ok(())),
        Err(Error::DatabaseNotOpen)
    ));
    assert!(matches!(
        handle.batch(|_| Ok(())),
        Err(Error::DatabaseNotOpen)
    ));
}

#[test]
fn close_is_idempotent_and_releases_file_lock() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let clone = db.clone();
    db.close().unwrap();
    clone.close().unwrap();

    // Dropping the shared RawDB lock/mapping must make the same path lockable.
    let reopened = DB::open_with(
        t.path(),
        opts().timeout(std::time::Duration::from_millis(250)),
    )
    .unwrap();
    assert!(reopened.is_open());
}

#[test]
fn cloned_writable_handles_are_rejected_after_commit() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    {
        let tx = db.begin_writable().unwrap();
        let bucket = tx.create_bucket(b"b").unwrap();
        bucket.put(b"k", b"committed").unwrap();
        let stale_bucket = bucket.clone();
        let stale_tx = tx.clone();
        let cursor = bucket.cursor();
        let stale_cursor = cursor.clone();

        tx.commit().unwrap();

        assert!(stale_tx.bucket(b"b").is_none());
        assert!(matches!(
            stale_tx.create_bucket(b"stale"),
            Err(Error::TxClosed)
        ));
        assert!(matches!(
            stale_tx.create_bucket_if_not_exists(b"stale"),
            Err(Error::TxClosed)
        ));
        assert!(matches!(
            stale_tx.for_each(|_, _| Ok(())),
            Err(Error::TxClosed)
        ));
        assert!(matches!(
            stale_tx.write_to(Vec::new()),
            Err(Error::TxClosed)
        ));

        assert_eq!(stale_bucket.get(b"k"), None);
        assert!(matches!(
            stale_bucket.put(b"stale", b"stale"),
            Err(Error::TxClosed)
        ));
        assert!(matches!(stale_bucket.delete(b"k"), Err(Error::TxClosed)));
        assert!(stale_bucket.bucket(b"missing").is_none());
        assert!(matches!(
            stale_bucket.for_each(|_, _| Ok(())),
            Err(Error::TxClosed)
        ));
        assert!(matches!(
            stale_bucket.for_each_bucket(|_, _| Ok(())),
            Err(Error::TxClosed)
        ));
        assert!(stale_cursor.first().is_none());
        assert!(stale_cursor.next().is_none());
        assert!(matches!(stale_cursor.delete(), Err(Error::TxClosed)));
    }

    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"b").unwrap().get(b"k"),
            Some(b"committed".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn cloned_read_handles_are_rejected_after_rollback() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();

    let tx = db.begin().unwrap();
    let bucket = tx.bucket(b"b").unwrap();
    let stale_bucket = bucket.clone();
    let stale_tx = tx.clone();
    let stale_cursor = bucket.cursor().clone();
    tx.rollback().unwrap();

    assert!(stale_tx.bucket(b"b").is_none());
    assert!(matches!(
        stale_tx.for_each(|_, _| Ok(())),
        Err(Error::TxClosed)
    ));
    assert_eq!(stale_bucket.get(b"k"), None);
    assert!(matches!(
        stale_bucket.put(b"k", b"stale"),
        Err(Error::TxClosed)
    ));
    assert!(matches!(
        stale_bucket.for_each(|_, _| Ok(())),
        Err(Error::TxClosed)
    ));
    assert!(stale_cursor.first().is_none());
    assert!(stale_cursor.seek(b"k").is_none());
    assert!(matches!(stale_cursor.delete(), Err(Error::TxClosed)));
}

#[test]
fn bucket_stats_subtree() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let root = tx.create_bucket(b"root")?;
        root.put(b"a", b"1")?;
        root.put(b"b", b"2")?;
        let child = root.create_bucket(b"child")?;
        child.put(b"c", b"3")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let root = tx.bucket(b"root").unwrap();
        let s = root.stats();
        // bbolt KeyN counts leaf elements including bucket headers:
        // root leaf {a, b, child} = 3, child leaf {c} = 1.
        assert_eq!(s.key_n, 4);
        assert_eq!(s.bucket_n, 2); // root + child
        assert_eq!(s.depth, 2);
        // The child is below bbolt's inline threshold, so only the root owns a
        // physical leaf page; the child is represented by its inline value.
        assert_eq!(s.leaf_page_n, 1);
        assert_eq!(s.inline_bucket_n, 1);
        assert!(s.inline_bucket_inuse > 0);
        assert!(s.leaf_alloc >= s.leaf_inuse);
        assert!(s.leaf_inuse > 0);
        Ok(())
    })
    .unwrap();
}

#[test]
fn bucket_stats_random_fill_reports_multipage_tree() {
    // The pinned Go test (TestBucket_Stats_RandomFill) uses FillPercent=0.9 and
    // asserts exact page counts (BranchPageN/LeafPageN for 100k keys). The
    // fill-percent knob is outside the public v0 contract, so this Rust
    // regression asserts multi-page tree shape and alloc/inuse invariants
    // instead of claiming exact Go page-count parity.
    const N: usize = 5_000;
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"stats")?;
        let value = vec![b'v'; 128];
        // Deterministic pseudo-random insertion order, no `rand` crate:
        // 7919 is coprime with 5000, so (i * 7919) % 5000 is a permutation.
        for i in 0..N {
            let j = (i * 7919) % N;
            let key = format!("key{j:05}");
            b.put(key.as_bytes(), &value)?;
        }
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let s = tx.bucket(b"stats").unwrap().stats();
        assert_eq!(s.key_n, 5_000);
        // 5000 keys x 128-byte values cannot fit in a single 4096-byte leaf.
        assert!(s.leaf_page_n > 1, "leaf_page_n = {}", s.leaf_page_n);
        assert!(s.branch_page_n >= 1, "branch_page_n = {}", s.branch_page_n);
        assert!(s.depth >= 2, "depth = {}", s.depth);
        assert_eq!(s.bucket_n, 1);
        assert_eq!(s.inline_bucket_n, 0);
        assert!(s.leaf_inuse > 0, "leaf_inuse = {}", s.leaf_inuse);
        assert!(s.branch_inuse > 0, "branch_inuse = {}", s.branch_inuse);
        assert!(s.leaf_alloc >= s.leaf_inuse);
        assert!(s.branch_alloc >= s.branch_inuse);
        assert_eq!(
            s.leaf_alloc,
            (s.leaf_page_n + s.leaf_overflow_n) * 4096,
            "leaf_alloc must equal physical leaf pages x page size"
        );
        assert_eq!(
            s.branch_alloc,
            (s.branch_page_n + s.branch_overflow_n) * 4096,
            "branch_alloc must equal physical branch pages x page size"
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn freelist_reuses_pages_across_commits() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"0")?;
        Ok(())
    })
    .unwrap();
    for i in 0..60u32 {
        db.update(|tx| {
            tx.bucket(b"b")
                .unwrap()
                .put(b"k", format!("{i}").as_bytes())?;
            Ok(())
        })
        .unwrap();
    }
    // with freelist reuse the file must stay bounded (not grow per commit)
    let pages = std::fs::metadata(t.path()).unwrap().len() / 4096;
    assert!(
        pages < 40,
        "freelist should reuse pages; file grew to {pages} pages"
    );
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"59".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn large_freelist_reopens_and_updates() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            let big = tx.create_bucket(b"big")?;
            let value = vec![7u8; 4096];
            for i in 0..700u32 {
                big.put(format!("{i:06}").as_bytes(), &value)?;
            }
            Ok(())
        })
        .unwrap();
        db.update(|tx| tx.delete_bucket(b"big")).unwrap();
    }

    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"after")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"after").unwrap().get(b"k"),
            Some(b"v".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn on_commit_handler_runs() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let fired = Arc::new(AtomicBool::new(false));
    let f2 = fired.clone();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        tx.on_commit(move || f2.store(true, Ordering::SeqCst));
        Ok(())
    })
    .unwrap();
    assert!(
        fired.load(Ordering::SeqCst),
        "on_commit handler must fire after commit"
    );
}

#[test]
fn bucket_tx_and_writable() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        assert!(b.is_writable());
        assert_eq!(b.tx().id(), tx.id());
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        assert!(!b.is_writable());
        Ok(())
    })
    .unwrap();
}

#[test]
fn large_value_overflow_pages() {
    let t = common::TempDb::new();
    let big = vec![0xABu8; 4096 * 3 + 100]; // spans 4 pages
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"ov")?;
            b.put(b"big", &big)?;
            b.put(b"small", b"s")?;
            Ok(())
        })
        .unwrap();
    }
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"ov").unwrap();
        assert_eq!(b.get(b"big"), Some(big.as_slice()));
        assert_eq!(b.get(b"small"), Some(b"s".as_slice()));
        Ok(())
    })
    .unwrap();
}

// ---- Phase 9 (T070–T073): lifecycle, freelist completeness, snapshots ----

#[test]
fn read_only_db_rejects_writers() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }
    let ro = DB::open_with(t.path(), opts().read_only(true)).unwrap();
    assert!(ro.is_read_only());
    assert!(matches!(ro.begin_writable(), Err(Error::DatabaseReadOnly)));
    assert!(matches!(
        ro.update(|_| Ok(())),
        Err(Error::DatabaseReadOnly)
    ));
    assert!(matches!(ro.batch(|_| Ok(())), Err(Error::DatabaseReadOnly)));
    // Reads still work.
    ro.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn drop_unclosed_writable_rolls_back() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    {
        let tx = db.begin_writable().unwrap();
        tx.bucket(b"b").unwrap().put(b"k", b"discarded").unwrap();
        // dropped without commit/rollback: FR-039 drop-rollback must release
        // the writer lock and discard the staging.
    }
    db.update(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        tx.bucket(b"b").unwrap().put(b"k", b"v2")?;
        Ok(())
    })
    .unwrap();
    assert_eq!(db.stats().open_tx_n, 0);
}

#[test]
fn churn_keeps_file_bounded() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let big = vec![7u8; 8 * 1024]; // 3 pages per value at 4K pages
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for i in 0..20u32 {
            b.put(&i.to_be_bytes(), &big)?;
        }
        Ok(())
    })
    .unwrap();
    let size_after_first = std::fs::metadata(t.path()).unwrap().len();
    // Heavy multi-page churn: every commit re-spills and frees the old tree.
    for round in 0..10u32 {
        db.update(|tx| {
            let b = tx.bucket(b"b").unwrap();
            for i in 0..20u32 {
                let mut v = big.clone();
                v[0] = round as u8;
                b.put(&i.to_be_bytes(), &v)?;
            }
            Ok(())
        })
        .unwrap();
    }
    let size_after_churn = std::fs::metadata(t.path()).unwrap().len();
    // T071: old leaf/overflow pages are freed and reused, so the file does not
    // grow linearly with the number of commits.
    // The durable high-water mark is bounded well below 2x; mmap growth is
    // power-of-two granular and may land exactly on that allocation bound.
    assert!(
        size_after_churn <= size_after_first * 2,
        "file grew from {size_after_first} to {size_after_churn}"
    );
    let s = db.stats();
    assert!(s.free_page_n + s.pending_page_n > 0);
    // Data still correct after churn.
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        for i in 0..20u32 {
            let v = b.get(&i.to_be_bytes()).unwrap();
            assert_eq!(v.len(), big.len());
            assert_eq!(v[0], 9);
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn single_record_edit_spills_incrementally() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"cow")?;
        for i in 0..1_000u32 {
            b.put(format!("{i:08}").as_bytes(), vec![b'v'; 96].as_slice())?;
        }
        Ok(())
    })
    .unwrap();
    let initial_writes = db.stats().tx_stats.write;

    db.update(|tx| {
        let b = tx.bucket(b"cow").unwrap();
        b.put(b"00000480", b"updated")?;
        Ok(())
    })
    .unwrap();
    let edit_writes = db.stats().tx_stats.write - initial_writes;

    assert!(
        edit_writes < 8,
        "single edit rewrote too many pages: {edit_writes}"
    );

    db.view(|tx| {
        let b = tx.bucket(b"cow").unwrap();
        assert_eq!(b.get(b"00000480"), Some(b"updated".as_slice()));
        for i in (0..1_000u32).filter(|i| *i != 480) {
            assert_eq!(
                b.get(format!("{i:08}").as_bytes()).map(|v| v.len()),
                Some(96)
            );
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn deleted_bucket_pages_reclaimed() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let big = vec![3u8; 8 * 1024];
    db.update(|tx| {
        let b = tx.create_bucket(b"big")?;
        for i in 0..20u32 {
            b.put(&i.to_be_bytes(), &big)?;
        }
        Ok(())
    })
    .unwrap();
    let size_with_big = std::fs::metadata(t.path()).unwrap().len();
    db.update(|tx| tx.delete_bucket(b"big")).unwrap();
    assert!(db.stats().pending_page_n > 0);
    // Re-creating the same volume must reuse the deleted bucket's pages.
    db.update(|tx| {
        let b = tx.create_bucket(b"big2")?;
        for i in 0..20u32 {
            b.put(&i.to_be_bytes(), &big)?;
        }
        Ok(())
    })
    .unwrap();
    let size_after = std::fs::metadata(t.path()).unwrap().len();
    assert!(
        size_after < size_with_big * 3 / 2,
        "deleted pages not reclaimed: {size_with_big} -> {size_after}"
    );
    db.view(|tx| {
        assert!(tx.bucket(b"big").is_none());
        assert_eq!(
            tx.bucket(b"big2")
                .unwrap()
                .get(&0u32.to_be_bytes())
                .unwrap()
                .len(),
            big.len()
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn write_to_exports_both_transaction_id_parities() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v1")?;
        Ok(())
    })
    .unwrap();

    for generation in 1..=4_u64 {
        let tx = db.begin().unwrap();
        let mut snapshot = Vec::new();
        tx.write_to(&mut snapshot).unwrap();
        assert_eq!(snapshot.len() as u64, tx.size());
        tx.rollback().unwrap();

        let export_dir = common::TempDb::new();
        std::fs::write(export_dir.path(), &snapshot).unwrap();
        let exported = DB::open_with(export_dir.path(), opts())
            .unwrap_or_else(|error| panic!("generation {generation} export: {error}"));
        exported
            .view(|tx| {
                assert!(tx.bucket(b"b").is_some());
                Ok(())
            })
            .unwrap();
        exported.close().unwrap();

        if generation < 4 {
            db.update(|tx| {
                tx.bucket(b"b")
                    .unwrap()
                    .put(b"k", format!("v{}", generation + 1).as_bytes())?;
                Ok(())
            })
            .unwrap();
        }
    }
}

#[test]
fn write_to_stale_read_tx_snapshot() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v1")?;
        Ok(())
    })
    .unwrap();
    let tx = db.begin().unwrap();
    // A later commit advances the file while the read tx stays open.
    db.update(|tx2| {
        tx2.bucket(b"b").unwrap().put(b"k", b"v2")?;
        Ok(())
    })
    .unwrap();
    let mut buf = Vec::new();
    tx.write_to(&mut buf).unwrap();
    assert_eq!(buf.len() as u64, tx.size());
    tx.rollback().unwrap();
    // The snapshot must reflect the read tx's generation, not the newer file.
    let t2 = common::TempDb::new();
    std::fs::write(t2.path(), &buf).unwrap();
    let db2 = DB::open_with(t2.path(), opts()).unwrap();
    db2.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v1".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[cfg(unix)]
#[test]
fn copy_file_rejects_final_symlink() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    let target = t.path().with_extension("target.db");
    std::fs::write(&target, b"sentinel").unwrap();
    let link = t.path().with_extension("link.db");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let tx = db.begin().unwrap();
    assert!(tx.copy_file(&link).is_err());
    tx.rollback().unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"sentinel");
}

#[test]
fn mmap_growth_past_initial_size() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().initial_mmap_size(4 * 4096)).unwrap();
    let big = vec![9u8; 8 * 1024];
    // Grow far past the initial mapping; reads must stay correct (T072).
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for i in 0..60u32 {
            b.put(&i.to_be_bytes(), &big)?;
        }
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        for i in 0..60u32 {
            assert_eq!(b.get(&i.to_be_bytes()).unwrap(), big.as_slice());
        }
        Ok(())
    })
    .unwrap();
    drop(db);
    let db2 = DB::open_with(t.path(), opts()).unwrap();
    db2.view(|tx| {
        assert_eq!(
            tx.bucket(b"b").unwrap().get(&59u32.to_be_bytes()).unwrap(),
            big.as_slice()
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn initial_mmap_size_pregrows_file() {
    let t = common::TempDb::new();
    let _db = DB::open_with(t.path(), opts().initial_mmap_size(1 << 20)).unwrap();
    assert!(std::fs::metadata(t.path()).unwrap().len() >= 1 << 20);
}

#[test]
fn deleting_ancestor_invalidates_descendant_handles() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let root = tx.create_bucket(b"root")?;
        let ancestor = root.create_bucket(b"ancestor")?;
        let leaf = ancestor.create_bucket(b"leaf")?;
        leaf.put(b"stable", b"value")?;
        Ok(())
    })
    .unwrap();

    let tx = db.begin_writable().unwrap();
    let root = tx.bucket(b"root").unwrap();
    let ancestor = root.bucket(b"ancestor").unwrap();
    let leaf = ancestor.bucket(b"leaf").unwrap();
    assert_eq!(leaf.get(b"stable"), Some(b"value".as_slice()));

    root.delete_bucket(b"ancestor").unwrap();
    assert!(ancestor.get(b"missing").is_none());
    assert!(leaf.get(b"stable").is_none());
    assert!(matches!(
        leaf.put(b"next", b"value"),
        Err(Error::BucketNotFound)
    ));
    tx.rollback().unwrap();
}

#[test]
fn moving_ancestor_invalidates_old_path_handles() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let source = tx.create_bucket(b"source")?;
        let _dest = tx.create_bucket(b"dest")?;
        let child = source.create_bucket(b"child")?;
        let grandchild = child.create_bucket(b"grandchild")?;
        grandchild.put(b"stable", b"value")?;
        Ok(())
    })
    .unwrap();

    let tx = db.begin_writable().unwrap();
    let old_child = tx.bucket(b"source").unwrap().bucket(b"child").unwrap();
    let old_grandchild = old_child.bucket(b"grandchild").unwrap();
    let source = tx.bucket(b"source").unwrap();
    let dest = tx.bucket(b"dest").unwrap();

    tx.move_bucket(b"child", Some(&source), Some(&dest))
        .unwrap();
    assert!(old_child.get(b"missing").is_none());
    assert!(old_grandchild.get(b"stable").is_none());
    assert!(matches!(
        old_grandchild.put(b"next", b"value"),
        Err(Error::BucketNotFound)
    ));

    let moved = tx.bucket(b"dest").unwrap().bucket(b"child").unwrap();
    let moved_grandchild = moved.bucket(b"grandchild").unwrap();
    assert_eq!(moved_grandchild.get(b"stable"), Some(b"value".as_slice()));
    tx.rollback().unwrap();
}

#[test]
fn rollback_after_commit_or_rollback_returns_tx_closed() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();

    let tx = db.begin_writable().unwrap();
    let writer_clone = tx.clone();
    tx.commit().unwrap();
    assert!(matches!(writer_clone.rollback(), Err(Error::TxClosed)));

    let reader = db.begin().unwrap();
    let reader_clone = reader.clone();
    reader.rollback().unwrap();
    assert!(matches!(reader_clone.rollback(), Err(Error::TxClosed)));
}

#[test]
fn move_bucket_checks_writable_before_cross_database_identity() {
    let left = common::TempDb::new();
    let right = common::TempDb::new();
    let db1 = DB::open_with(left.path(), opts()).unwrap();
    let db2 = DB::open_with(right.path(), opts()).unwrap();
    db1.update(|tx| {
        tx.create_bucket(b"a")?.create_bucket(b"child")?;
        Ok(())
    })
    .unwrap();
    db2.update(|tx| {
        tx.create_bucket(b"foreign")?;
        Ok(())
    })
    .unwrap();

    let reader = db1.begin().unwrap();
    let foreign = db2.begin().unwrap();
    let source = reader.bucket(b"a").unwrap();
    let dest = foreign.bucket(b"foreign").unwrap();
    assert!(matches!(
        reader.move_bucket(b"child", Some(&source), Some(&dest)),
        Err(Error::TxNotWritable)
    ));
    reader.rollback().unwrap();
    foreign.rollback().unwrap();
}

#[test]
fn move_bucket_promotes_to_root_and_demotes_back() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let parent = tx.create_bucket(b"parent")?;
        parent.create_bucket(b"child")?.put(b"k", b"v")?;

        tx.move_bucket(b"child", Some(&parent), None)?;
        assert!(parent.bucket(b"child").is_none());
        assert_eq!(
            tx.bucket(b"child").unwrap().get(b"k"),
            Some(b"v".as_slice())
        );

        tx.move_bucket(b"child", None, Some(&parent))?;
        assert!(tx.bucket(b"child").is_none());
        assert_eq!(
            parent.bucket(b"child").unwrap().get(b"k"),
            Some(b"v".as_slice())
        );
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let parent = tx.bucket(b"parent").unwrap();
        assert!(tx.bucket(b"child").is_none());
        assert_eq!(
            parent.bucket(b"child").unwrap().get(b"k"),
            Some(b"v".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[cfg(unix)]
#[test]
fn copy_file_preserves_unix_mode_and_replaces_existing_destination() {
    use std::os::unix::fs::PermissionsExt;

    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    std::fs::set_permissions(t.path(), std::fs::Permissions::from_mode(0o640)).unwrap();

    let dest = t.path().with_extension("copy-mode.db");
    std::fs::write(&dest, b"old destination").unwrap();
    let tx = db.begin().unwrap();
    tx.copy_file(&dest).unwrap();
    tx.rollback().unwrap();

    assert_eq!(
        std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let copied = DB::open_with(&dest, opts()).unwrap();
    copied
        .view(|tx| {
            assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
            Ok(())
        })
        .unwrap();
}

#[cfg(windows)]
#[test]
fn copy_file_uses_default_windows_destination_permissions() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    let dest = t.path().with_extension("copy-windows.db");
    let tx = db.begin().unwrap();
    tx.copy_file(&dest).unwrap();
    tx.rollback().unwrap();
    let copied = DB::open_with(&dest, opts()).unwrap();
    copied
        .view(|tx| {
            assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
            Ok(())
        })
        .unwrap();
}

#[cfg(unix)]
#[test]
fn copy_file_partial_failure_preserves_prior_destination() {
    use std::os::unix::fs::PermissionsExt;

    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    let dir = t.path().parent().unwrap().to_path_buf();
    let dest = t.path().with_extension("copy-preserve.db");
    std::fs::write(&dest, b"prior destination").unwrap();

    let original = std::fs::metadata(&dir).unwrap().permissions().mode();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let tx = db.begin().unwrap();
    let result = tx.copy_file(&dest);
    tx.rollback().unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(original)).unwrap();

    assert!(result.is_err(), "read-only parent must reject copy_file");
    assert_eq!(std::fs::read(&dest).unwrap(), b"prior destination");
}

#[test]
fn panicking_update_does_not_poison_database_state() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"stable", b"value")?;
        Ok(())
    })
    .unwrap();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        db.update(|tx| {
            tx.bucket(b"b").unwrap().put(b"unstable", b"value")?;
            panic!("intentional test panic inside update");
        })
        .unwrap();
    }));
    assert!(result.is_err(), "the intentional panic must unwind");

    db.update(|tx| {
        tx.bucket(b"b").unwrap().put(b"after", b"ok")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        assert_eq!(b.get(b"stable"), Some(b"value".as_slice()));
        assert_eq!(b.get(b"after"), Some(b"ok".as_slice()));
        assert_eq!(b.get(b"unstable"), None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn next_sequence_wraps_at_u64_max_like_the_reference() {
    // bbolt increments the stored sequence with Go's wrap-on-overflow
    // semantics. Rust debug builds used to panic on `u64::MAX + 1`; the
    // wrapping increment matches the reference in both build profiles.
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"seq")?;
        b.set_sequence(u64::MAX)?;
        assert_eq!(b.next_sequence()?, 0);
        assert_eq!(b.sequence()?, 0);
        assert_eq!(b.next_sequence()?, 1);
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        assert_eq!(tx.bucket(b"seq").unwrap().sequence()?, 1);
        Ok(())
    })
    .unwrap();
}

#[test]
fn bucket_stats_match_reference_table() {
    fn check(page_size: usize, expected: boltdb::BucketStats) {
        let t = common::TempDb::new();
        let db = DB::open_with(t.path(), Options::default().page_size(page_size)).unwrap();
        let big_key = b"really-big-value";
        let long_value = vec![b'*'; 10 * page_size + 17];
        for index in 0..500u32 {
            db.update(|tx| {
                let bucket = tx.create_bucket_if_not_exists(b"woojits")?;
                bucket.put(
                    format!("{index:03}").as_bytes(),
                    index.to_string().as_bytes(),
                )?;
                Ok(())
            })
            .unwrap();
        }
        db.update(|tx| {
            tx.bucket(b"woojits")
                .unwrap()
                .put(big_key, &long_value)
                .unwrap();
            Ok(())
        })
        .unwrap();
        db.view(|tx| {
            let stats = tx.bucket(b"woojits").unwrap().stats();
            assert_eq!(stats, expected, "page size {page_size}: {stats:?}");
            Ok(())
        })
        .unwrap();
    }

    check(
        4096,
        boltdb::BucketStats {
            branch_page_n: 1,
            branch_overflow_n: 0,
            leaf_page_n: 7,
            leaf_overflow_n: 10,
            key_n: 501,
            depth: 2,
            branch_alloc: 4096,
            branch_inuse: 149,
            leaf_alloc: 69632,
            leaf_inuse: 52011,
            bucket_n: 1,
            inline_bucket_n: 0,
            inline_bucket_inuse: 0,
        },
    );
    check(
        16384,
        boltdb::BucketStats {
            branch_page_n: 1,
            branch_overflow_n: 0,
            leaf_page_n: 3,
            leaf_overflow_n: 10,
            key_n: 501,
            depth: 2,
            branch_alloc: 16384,
            branch_inuse: 73,
            leaf_alloc: 212992,
            leaf_inuse: 174827,
            bucket_n: 1,
            inline_bucket_n: 0,
            inline_bucket_inuse: 0,
        },
    );
}

#[test]
fn tx_stats_count_rebalance_and_split_like_the_reference() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), Options::default().page_size(1024)).unwrap();
    let before_split = db.stats().tx_stats;
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for i in 0..200u32 {
            b.put(&i.to_be_bytes(), &[i as u8; 32][..])?;
        }
        Ok(())
    })
    .unwrap();
    let after_split = db.stats().tx_stats;
    assert!(
        after_split.split - before_split.split >= 1,
        "splitting transaction must count split: before={before_split:?} after={after_split:?}"
    );

    let before_delete = after_split;
    db.update(|tx| {
        let b = tx.bucket(b"b").expect("bucket");
        for i in 0..180u32 {
            b.delete(&i.to_be_bytes())?;
        }
        Ok(())
    })
    .unwrap();
    let after_delete = db.stats().tx_stats;
    assert!(
        after_delete.rebalance - before_delete.rebalance >= 1,
        "deleting transaction must count rebalance: before={before_delete:?} after={after_delete:?}"
    );
    assert!(
        after_delete.rebalance_time_ns - before_delete.rebalance_time_ns >= 0,
        "rebalance time must be accumulated"
    );
}
