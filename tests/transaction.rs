//! US2 (T026/T028): public KV via managed update/view — put/commit/reopen/get,
//! read-your-writes, rollback, read-only rejection, key validation.
mod common;

use boltdb::{DB, Error, OpenFileHook, Options, Tx, open_flags};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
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
fn read_only_commit_returns_tx_not_writable() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    let tx = db.begin().unwrap();
    assert!(matches!(tx.commit(), Err(Error::TxNotWritable)));
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"b").unwrap().get(b"k"),
            Some(b"v".as_slice()),
            "failed read-only commit must leave the database readable"
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn bucket_get_returns_none_for_nested_bucket_key() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    let value = vec![7u8; 64];
    db.update(|tx| {
        let widgets = tx.create_bucket(b"widgets")?;
        let foo = widgets.create_bucket(b"foo")?;
        foo.put(b"inside", b"record")?;
        let spilled = widgets.create_bucket(b"spilled")?;
        for index in 0..100u32 {
            spilled.put(&index.to_be_bytes(), &value)?;
        }
        assert_eq!(widgets.get(b"foo"), None);
        assert_eq!(widgets.get(b"spilled"), None);
        assert_eq!(foo.get(b"inside"), Some(b"record".as_slice()));
        assert_eq!(spilled.get(&0u32.to_be_bytes()), Some(value.as_slice()));
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let widgets = tx.bucket(b"widgets").unwrap();
        assert_eq!(widgets.get(b"foo"), None);
        assert_eq!(widgets.get(b"spilled"), None);
        Ok(())
    })
    .unwrap();

    db.close().unwrap();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    db.view(|tx| {
        let widgets = tx.bucket(b"widgets").unwrap();
        assert_eq!(widgets.get(b"foo"), None);
        assert_eq!(widgets.get(b"spilled"), None);
        assert_eq!(
            widgets.bucket(b"foo").unwrap().get(b"inside"),
            Some(b"record".as_slice())
        );
        assert_eq!(
            widgets.bucket(b"spilled").unwrap().get(&0u32.to_be_bytes()),
            Some(value.as_slice())
        );
        Ok(())
    })
    .unwrap();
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
fn copy_file_rejects_hard_link_to_source() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    let link = t.dir().join("source-hard-link.db");
    std::fs::hard_link(t.path(), &link).unwrap();
    let tx = db.begin().unwrap();
    assert!(
        matches!(tx.copy_file(&link), Err(Error::Invalid)),
        "copy_file must reject a hard link to the source database by file identity"
    );
    tx.rollback().unwrap();
    db.close().unwrap();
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
        let b = tx.create_bucket(b"b")?;
        b.create_bucket(b"c")?;
        assert!(matches!(
            tx.move_bucket(b"c", Some(&a), Some(&b)),
            Err(Error::BucketExists)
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
        Err(Error::TxNotWritable)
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
        // Exercise physical leaf accounting even with top-level inlining.
        b.put(b"one", &[1; 2048])?;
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

fn write_fill_percent_db(
    path: &std::path::Path,
    fill_percent: f64,
    records: u32,
) -> boltdb::BucketStats {
    let db = DB::open_with(path, opts().page_size(1024)).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"b")?;
        bucket.set_fill_percent(fill_percent);
        let value = vec![b'v'; 64];
        for index in 0..records {
            bucket.put(format!("k{index:04}").as_bytes(), &value)?;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    let db = DB::open_with(path, opts().page_size(1024)).unwrap();
    let tx = db.begin().unwrap();
    let bucket = tx.bucket(b"b").unwrap();
    assert_eq!(
        bucket.fill_percent(),
        0.5,
        "fill percent is transaction-local and resets on reopen"
    );
    let stats = bucket.stats();
    tx.rollback().unwrap();
    stats
}

fn go_fill_percent_stats(
    bin: &str,
    path: &std::path::Path,
    fill_percent: f64,
) -> serde_json::Value {
    let write = std::process::Command::new(bin)
        .args([
            "write_fill_percent",
            path.to_str().unwrap(),
            &fill_percent.to_string(),
        ])
        .status()
        .unwrap();
    assert!(write.success(), "go write_fill_percent failed");
    go_bucket_stats(bin, path)
}

fn go_bucket_stats(bin: &str, path: &std::path::Path) -> serde_json::Value {
    let output = std::process::Command::new(bin)
        .args(["stats", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "go stats failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    value.get("b").cloned().expect("bucket b stats")
}

#[test]
fn rebalance_uses_unclamped_fill_like_go() {
    let bin = common::interop_bin();
    let temp = common::TempDb::new();
    let seed = temp.path();
    assert!(
        std::process::Command::new(bin)
            .arg("write_fill_percent")
            .arg(&seed)
            .args(["0.5", "4096"])
            .status()
            .unwrap()
            .success()
    );

    // The first leaf starts with 23 inodes. Two survivors occupy
    // 16 + 2 * (16 + 5 + 64) = 186 bytes. Equality triggers a merge.
    let original = go_bucket_stats(bin, &seed)["leaf_page_n"].as_i64().unwrap();
    let count = 21;
    for (fill, merge) in [
        (0.05, false),
        (185.0 / 2048.0, false),
        (186.0 / 2048.0, true),
        (0.1, true),
    ] {
        let go = temp.dir().join("go.db");
        let rust = temp.dir().join("rust.db");
        std::fs::copy(&seed, &go).unwrap();
        std::fs::copy(&seed, &rust).unwrap();
        assert!(
            std::process::Command::new(bin)
                .arg("delete_fill_percent")
                .arg(&go)
                .args([fill.to_string(), count.to_string()])
                .status()
                .unwrap()
                .success()
        );
        let db = DB::open_with(&rust, opts()).unwrap();
        db.update(|tx| {
            let bucket = tx.bucket(b"b").unwrap();
            bucket.set_fill_percent(fill);
            for i in 0..count {
                bucket.delete(format!("k{i:04}").as_bytes())?;
            }
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
        let reference = go_bucket_stats(bin, &go);
        assert_eq!(reference["leaf_page_n"], original - i64::from(merge));
        common::go_check(&rust);
        assert_eq!(
            go_bucket_stats(bin, &rust),
            reference,
            "rebalance fill {fill}"
        );
        let db = DB::open_with(&rust, opts()).unwrap();
        db.view(|tx| {
            let bucket = tx.bucket(b"b").unwrap();
            assert_eq!(bucket.stats().leaf_page_n, original - i64::from(merge));
            for i in 0..600 {
                let expected = (i >= count).then_some([b'v'; 64].as_slice());
                assert_eq!(bucket.get(format!("k{i:04}").as_bytes()), expected);
            }
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
    }
}

#[test]
fn fill_percent_defaults_and_clamps_like_the_reference() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"b")?;
        assert_eq!(bucket.fill_percent(), 0.5);
        bucket.set_fill_percent(0.05);
        assert_eq!(bucket.fill_percent(), 0.05);
        bucket.set_fill_percent(1.5);
        assert_eq!(bucket.fill_percent(), 1.5);
        let alias = tx.bucket(b"b").unwrap();
        assert_eq!(
            alias.fill_percent(),
            1.5,
            "handles for one bucket path share the value"
        );
        Ok(())
    })
    .unwrap();
    db.close().unwrap();

    let low_path = t.dir().join("low.db");
    let min_path = t.dir().join("min.db");
    let low = write_fill_percent_db(&low_path, 0.05, 300);
    let minimum = write_fill_percent_db(&min_path, 0.1, 300);
    assert_eq!(
        low.leaf_page_n, minimum.leaf_page_n,
        "values below 0.1 must use the 0.1 threshold"
    );

    let high_path = t.dir().join("high.db");
    let max_path = t.dir().join("max.db");
    let high = write_fill_percent_db(&high_path, 1.5, 300);
    let maximum = write_fill_percent_db(&max_path, 1.0, 300);
    assert_eq!(
        high.leaf_page_n, maximum.leaf_page_n,
        "values above 1.0 must use the 1.0 threshold"
    );
}

#[test]
fn fill_percent_changes_page_count_like_go() {
    let bin = common::interop_bin();
    let t = common::TempDb::new();
    for fill_percent in [0.1, 0.5, 0.7, 1.0] {
        let go_path = t.dir().join(format!(
            "go-fill-{}.db",
            fill_percent.to_string().replace('.', "_")
        ));
        let go = go_fill_percent_stats(bin, &go_path, fill_percent);
        let rust_path = t.dir().join(format!(
            "rust-fill-{}.db",
            fill_percent.to_string().replace('.', "_")
        ));
        let rust = write_fill_percent_db(&rust_path, fill_percent, 600);
        assert_eq!(
            rust.leaf_page_n,
            go["leaf_page_n"].as_i64().unwrap(),
            "leaf page count differs from Go at fill percent {fill_percent}"
        );
        assert_eq!(
            rust.branch_page_n,
            go["branch_page_n"].as_i64().unwrap(),
            "branch page count differs from Go at fill percent {fill_percent}"
        );
        assert_eq!(
            rust.depth,
            go["depth"].as_i64().unwrap(),
            "depth differs from Go at fill percent {fill_percent}"
        );
        assert_eq!(
            rust.key_n,
            go["key_n"].as_i64().unwrap(),
            "key count differs from Go at fill percent {fill_percent}"
        );
    }
}

#[test]
fn fill_percent_does_not_inherit_to_new_buckets() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let parent = tx.create_bucket(b"parent")?;
        parent.set_fill_percent(1.0);
        let child = parent.create_bucket(b"child")?;
        assert_eq!(
            child.fill_percent(),
            0.5,
            "new child buckets must not inherit the parent fill percent"
        );
        assert_eq!(parent.fill_percent(), 1.0);
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"parent").unwrap().fill_percent(), 0.5);
        assert_eq!(
            tx.bucket(b"parent")
                .unwrap()
                .bucket(b"child")
                .unwrap()
                .fill_percent(),
            0.5
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn bucket_root_is_zero_for_inline_and_pgid_for_spilled() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    let value = vec![9u8; 64];
    db.update(|tx| {
        let spilled = tx.create_bucket(b"spilled")?;
        for index in 0..100u32 {
            spilled.put(&index.to_be_bytes(), &value)?;
        }

        let parent = tx.create_bucket(b"parent")?;
        parent.create_bucket(b"nested_inline")?.put(b"k", b"v")?;
        let nested_spilled = parent.create_bucket(b"nested_spilled")?;
        for index in 0..100u32 {
            nested_spilled.put(&index.to_be_bytes(), &value)?;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();

    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    db.view(|tx| {
        assert!(tx.bucket(b"spilled").unwrap().root() > 0);
        let parent = tx.bucket(b"parent").unwrap();
        assert_eq!(parent.bucket(b"nested_inline").unwrap().root(), 0);
        assert!(parent.bucket(b"nested_spilled").unwrap().root() > 0);
        Ok(())
    })
    .unwrap();
}

#[test]
fn bucket_move_bucket_matches_reference_error_precedence() {
    let left = common::TempDb::new();
    let right = common::TempDb::new();
    let db = DB::open_with(left.path(), opts()).unwrap();
    let other = DB::open_with(right.path(), opts()).unwrap();
    db.update(|tx| {
        let a = tx.create_bucket(b"a")?;
        a.create_bucket(b"child")?.put(b"k", b"v")?;
        a.create_bucket(b"movable")?.put(b"k", b"v")?;
        a.create_bucket(b"taken")?;
        a.put(b"record", b"value")?;
        let b = tx.create_bucket(b"b")?;
        b.create_bucket(b"child")?;
        b.put(b"taken", b"record")?;
        Ok(())
    })
    .unwrap();
    other
        .update(|tx| {
            tx.create_bucket(b"dest")?;
            Ok(())
        })
        .unwrap();

    let writer = db.begin_writable().unwrap();
    let src = writer.bucket(b"a").unwrap();
    let dst = writer.bucket(b"b").unwrap();
    assert!(matches!(
        src.move_bucket(b"missing", &dst),
        Err(Error::BucketNotFound)
    ));
    assert!(matches!(
        src.move_bucket(b"record", &dst),
        Err(Error::IncompatibleValue)
    ));
    assert!(matches!(
        src.move_bucket(b"child", &src),
        Err(Error::SameBuckets)
    ));
    assert!(matches!(
        src.move_bucket(b"child", &dst),
        Err(Error::BucketExists)
    ));
    assert!(matches!(
        src.move_bucket(b"taken", &dst),
        Err(Error::IncompatibleValue)
    ));
    assert_eq!(
        src.bucket(b"movable").unwrap().get(b"k"),
        Some(b"v".as_slice())
    );
    src.move_bucket(b"movable", &dst).unwrap();
    assert!(src.bucket(b"movable").is_none());
    assert_eq!(
        dst.bucket(b"movable").unwrap().get(b"k"),
        Some(b"v".as_slice())
    );

    let reader = db.begin().unwrap();
    let ro_src = reader.bucket(b"a").unwrap();
    let ro_dst = reader.bucket(b"b").unwrap();
    assert!(matches!(
        ro_src.move_bucket(b"child", &ro_dst),
        Err(Error::TxNotWritable)
    ));
    let writer_dst = writer.bucket(b"b").unwrap();
    assert!(matches!(
        ro_src.move_bucket(b"child", &writer_dst),
        Err(Error::TxNotWritable)
    ));
    let writer_src = writer.bucket(b"a").unwrap();
    assert!(matches!(
        writer_src.move_bucket(b"child", &ro_dst),
        Err(Error::TxNotWritable)
    ));
    drop(reader);
    writer.commit().unwrap();

    let closed = db.begin_writable().unwrap();
    let closed_src = closed.bucket(b"a").unwrap();
    let closed_dst = closed.bucket(b"b").unwrap();
    closed.rollback().unwrap();
    assert!(matches!(
        closed_src.move_bucket(b"child", &closed_dst),
        Err(Error::TxClosed)
    ));
    let other_writer = other.begin_writable().unwrap();
    let foreign = other_writer.bucket(b"dest").unwrap();
    assert!(matches!(
        closed_src.move_bucket(b"child", &foreign),
        Err(Error::TxClosed)
    ));
    other_writer.rollback().unwrap();

    let left_writer = db.begin_writable().unwrap();
    let right_writer = other.begin_writable().unwrap();
    let left_src = left_writer.bucket(b"a").unwrap();
    let right_dst = right_writer.bucket(b"dest").unwrap();
    assert!(matches!(
        left_src.move_bucket(b"child", &right_dst),
        Err(Error::DifferentDB)
    ));
    left_writer.rollback().unwrap();
    right_writer.rollback().unwrap();
}

#[test]
fn inspect_matches_reference_structure() {
    use boltdb::BucketStructure;

    let t = common::TempDb::new();
    let path = t.path();
    let db = DB::open_with(&path, opts().page_size(1024)).unwrap();
    let value = vec![b'x'; 64];
    db.update(|tx| {
        let b1 = tx.create_bucket(b"b1")?;
        for index in 0..3u32 {
            b1.put(format!("{index:02}").as_bytes(), b"v")?;
        }
        let b1_1 = b1.create_bucket(b"b1_1")?;
        for index in 0..6u32 {
            b1_1.put(format!("{index:02}").as_bytes(), b"v")?;
        }
        let b1_2 = b1.create_bucket(b"b1_2")?;
        for index in 0..7u32 {
            b1_2.put(format!("{index:02}").as_bytes(), b"v")?;
        }
        b1.create_bucket(b"empty")?;
        let spilled = b1.create_bucket(b"spilled")?;
        for index in 0..40u32 {
            spilled.put(format!("{index:02}").as_bytes(), &value)?;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();

    let expected_children = vec![
        BucketStructure {
            name: "b1_1".to_owned(),
            key_n: 6,
            children: Vec::new(),
        },
        BucketStructure {
            name: "b1_2".to_owned(),
            key_n: 7,
            children: Vec::new(),
        },
        BucketStructure {
            name: "empty".to_owned(),
            key_n: 0,
            children: Vec::new(),
        },
        BucketStructure {
            name: "spilled".to_owned(),
            key_n: 40,
            children: Vec::new(),
        },
    ];
    let expected = BucketStructure {
        name: "root".to_owned(),
        key_n: 0,
        children: vec![BucketStructure {
            name: "b1".to_owned(),
            key_n: 3,
            children: expected_children.clone(),
        }],
    };

    let db = DB::open_with(&path, opts().page_size(1024)).unwrap();
    db.view(|tx| {
        assert_eq!(tx.inspect(), expected);
        let b1 = tx.bucket(b"b1").unwrap();
        assert!(b1.bucket(b"spilled").unwrap().root() > 0);
        assert_eq!(b1.bucket(b"empty").unwrap().root(), 0);
        let inspected = b1.inspect();
        assert_eq!(inspected.name, "root");
        assert_eq!(inspected.key_n, 3);
        assert_eq!(inspected.children, expected_children);
        Ok(())
    })
    .unwrap();
}

#[test]
fn page_info_classifies_meta_leaf_branch_freelist_and_free_pages() {
    use std::collections::BTreeSet;

    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    let value = vec![b'p'; 64];
    db.update(|tx| {
        let keep = tx.create_bucket(b"keep")?;
        for index in 0..300u32 {
            keep.put(format!("k{index:04}").as_bytes(), &value)?;
        }
        let churn = tx.create_bucket(b"churn")?;
        for index in 0..300u32 {
            churn.put(format!("c{index:04}").as_bytes(), &value)?;
        }
        Ok(())
    })
    .unwrap();
    db.update(|tx| tx.delete_bucket(b"churn")).unwrap();
    db.update(|tx| {
        tx.bucket(b"keep").unwrap().put(b"extra", b"v")?;
        Ok(())
    })
    .unwrap();

    let tx = db.begin().unwrap();
    let page_count = tx.size() / 1024;
    let mut seen = BTreeSet::new();
    for id in 0..page_count {
        let info = tx
            .page(id)
            .unwrap()
            .unwrap_or_else(|| panic!("missing page info for in-range page {id}"));
        assert_eq!(info.id, id);
        assert!(
            matches!(
                info.r#type.as_str(),
                "meta" | "leaf" | "branch" | "freelist" | "free"
            ),
            "unexpected page type {} for page {id}",
            info.r#type
        );
        seen.insert(info.r#type);
    }
    for expected in ["meta", "leaf", "branch", "freelist", "free"] {
        assert!(
            seen.contains(expected),
            "page classification did not observe {expected}: {seen:?}"
        );
    }
    let meta = tx.page(0).unwrap().unwrap();
    assert_eq!(meta.r#type, "meta");
    tx.rollback().unwrap();
}

#[test]
fn page_returns_none_beyond_high_water_mark() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let high_water = tx.size() / 1024;
        assert_eq!(tx.page(high_water).unwrap(), None);
        assert!(tx.page(high_water - 1).unwrap().is_some());
        Ok(())
    })
    .unwrap();
}

#[test]
fn check_installs_lazily_loaded_freelist_for_page_and_stats() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"data")?;
            for index in 0..80_u32 {
                b.put(
                    format!("k{index:04}").as_bytes(),
                    vec![b'x'; 1024].as_slice(),
                )?;
            }
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            let b = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
            for index in 0..64_u32 {
                b.delete(format!("k{index:04}").as_bytes())?;
            }
            Ok(())
        })
        .unwrap();
        // A third commit releases the previous transaction's pending frees.
        db.update(|tx| {
            tx.bucket(b"data")
                .ok_or(Error::BucketNotFound)?
                .put(b"tail", b"value")?;
            Ok(())
        })
        .unwrap();
    }
    let db = DB::open_with(t.path(), opts().read_only(true)).unwrap();
    let tx = db.begin().unwrap();
    assert!(
        matches!(tx.page(3), Err(Error::FreePagesNotLoaded)),
        "fresh read-only no-preload tx must not have a freelist"
    );
    let errors = tx.check(boltdb::CheckOptions::default());
    assert!(errors.is_empty(), "check failed: {errors:?}");
    let info = tx
        .page(3)
        .expect("post-check Tx::page must see the lazily loaded freelist")
        .expect("page 3 is below the high-water mark");
    assert_eq!(info.id, 3);
    tx.rollback().unwrap();
    let stats = db.stats();
    assert!(
        stats.free_page_n + stats.pending_page_n > 0,
        "post-check DB::stats must see lazily loaded freelist entries: {stats:?}"
    );
    db.close().unwrap();
}

#[test]
fn page_requires_loaded_freelist_in_read_only_without_preload() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }
    let db = DB::open_with(t.path(), opts().read_only(true)).unwrap();
    let tx = db.begin().unwrap();
    assert!(matches!(tx.page(0), Err(Error::FreePagesNotLoaded)));
    tx.rollback().unwrap();
    db.close().unwrap();

    let db = DB::open_with(t.path(), opts().read_only(true).pre_load_freelist(true)).unwrap();
    db.view(|tx| {
        let info = tx.page(0).unwrap().expect("meta page");
        assert_eq!(info.r#type, "meta");
        Ok(())
    })
    .unwrap();
}

#[test]
fn page_on_closed_tx_is_tx_closed() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let tx = db.begin().unwrap();
    let stale = tx.clone();
    tx.rollback().unwrap();
    assert!(matches!(stale.page(0), Err(Error::TxClosed)));
}

fn read_u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn read_u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn read_u64_at(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

fn branch_children(bytes: &[u8], page_id: u64, page_size: usize) -> Vec<u64> {
    let base = page_id as usize * page_size;
    let flags = read_u16_at(bytes, base + 8);
    let count = read_u16_at(bytes, base + 10) as usize;
    assert_eq!(flags & 0x01, 0x01, "expected a branch page at {page_id}");
    (0..count)
        .map(|index| read_u64_at(bytes, base + 16 + index * 16 + 8))
        .collect()
}

fn build_check_base(path: &std::path::Path) {
    let db = DB::open_with(path, opts().page_size(4096)).unwrap();
    let value = vec![b'v'; 100];
    db.update(|tx| {
        let data = tx.create_bucket(b"data")?;
        for index in 0..600u32 {
            data.put(format!("{index:04}").as_bytes(), &value)?;
        }
        Ok(())
    })
    .unwrap();
}

fn go_check_messages(bin: &str, path: &std::path::Path) -> Vec<String> {
    let output = std::process::Command::new(bin)
        .args(["check_messages", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "go check_messages failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn rust_check_messages(path: &std::path::Path, options: boltdb::CheckOptions) -> Vec<String> {
    let db = DB::open_with(path, opts().read_only(true).pre_load_freelist(true)).unwrap();
    let tx = db.begin().unwrap();
    let messages = tx
        .check(options)
        .into_iter()
        .map(|error| error.message)
        .collect();
    tx.rollback().unwrap();
    messages
}

fn corrupt_leaf_page(base_bytes: &[u8], page_size: usize, leaf_page: u64, mode: &str) -> Vec<u8> {
    let mut bytes = base_bytes.to_vec();
    let leaf_off = leaf_page as usize * page_size;
    let count = read_u16_at(&bytes, leaf_off + 10) as usize;
    assert!(count > 1, "leaf page needs multiple entries");
    match mode {
        "order" => {
            let index = count / 2;
            let element = leaf_off + 16 + index * 16;
            let pos = read_u32_at(&bytes, element + 4) as usize;
            let key_off = element + pos;
            bytes[key_off] = b'z';
        }
        _ => unreachable!(),
    }
    bytes
}

#[test]
fn check_reports_no_errors_on_every_rust_produced_file() {
    fn visit(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                visit(&path, files);
            } else if path.extension().and_then(|value| value.to_str()) == Some("db") {
                files.push(path);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    visit(&root.join("tests/data"), &mut files);
    visit(&root.join("tests/fixtures"), &mut files);
    for path in files {
        let db = DB::open_with(&path, opts().read_only(true).pre_load_freelist(true)).unwrap();
        db.view(|tx| {
            let errors = tx.check(boltdb::CheckOptions::default());
            assert!(
                errors.is_empty(),
                "check errors for {}: {errors:?}",
                path.display()
            );
            Ok(())
        })
        .unwrap();
    }

    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    let value = vec![b'q'; 48];
    db.update(|tx| {
        let root_bucket = tx.create_bucket(b"root_bucket")?;
        for index in 0..120u32 {
            root_bucket.put(format!("r{index:03}").as_bytes(), &value)?;
        }
        let child = root_bucket.create_bucket(b"child")?;
        for index in 0..120u32 {
            child.put(format!("c{index:03}").as_bytes(), &value)?;
        }
        let grandchild = child.create_bucket(b"grandchild")?;
        for index in 0..80u32 {
            grandchild.put(format!("g{index:03}").as_bytes(), &value)?;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    db.view(|tx| {
        assert!(tx.check(boltdb::CheckOptions::default()).is_empty());
        Ok(())
    })
    .unwrap();
    db.close().unwrap();

    // A read-only open without preload loads the freelist on demand for check.
    let db = DB::open_with(t.path(), opts().page_size(1024).read_only(true)).unwrap();
    db.view(|tx| {
        assert!(tx.check(boltdb::CheckOptions::default()).is_empty());
        Ok(())
    })
    .unwrap();
}

#[test]
fn check_detects_misplaced_page_and_corrupted_leaf_with_go_messages() {
    let bin = common::interop_bin();
    let t = common::TempDb::new();
    let base_path = t.dir().join("check-base.db");
    build_check_base(&base_path);
    let base_bytes = std::fs::read(&base_path).unwrap();
    let page_size = 4096;
    let db = DB::open_with(&base_path, opts().page_size(page_size)).unwrap();
    let tx = db.begin().unwrap();
    let root = tx.bucket(b"data").unwrap().root();
    tx.rollback().unwrap();
    db.close().unwrap();
    let children = branch_children(&base_bytes, root, page_size);
    assert!(children.len() >= 3);
    assert!(go_check_messages(bin, &base_path).is_empty());
    assert!(rust_check_messages(&base_path, boltdb::CheckOptions::default()).is_empty());

    let leaf_page = children[1];
    let corrupt_leaf = corrupt_leaf_page(&base_bytes, page_size, leaf_page, "order");
    let corrupt_leaf_path = t.dir().join("corrupt-leaf.db");
    std::fs::write(&corrupt_leaf_path, corrupt_leaf).unwrap();
    let go_leaf_messages = go_check_messages(bin, &corrupt_leaf_path);
    let rust_leaf_messages =
        rust_check_messages(&corrupt_leaf_path, boltdb::CheckOptions::default());
    assert_eq!(rust_leaf_messages, go_leaf_messages);
    assert!(rust_leaf_messages.len() >= 2, "{rust_leaf_messages:?}");
    assert!(
        rust_leaf_messages
            .iter()
            .any(|message| message
                .contains("needs to be < than key of the next element in ancestor")),
        "{rust_leaf_messages:?}"
    );
    assert!(
        rust_leaf_messages
            .iter()
            .any(|message| message.contains("needs to be > (found <) than previous element")),
        "{rust_leaf_messages:?}"
    );

    let src_page = children[0];
    let dst_page = *children.last().unwrap();
    let mut misplaced = base_bytes.clone();
    let src_off = src_page as usize * page_size;
    let dst_off = dst_page as usize * page_size;
    misplaced[dst_off..dst_off + page_size]
        .copy_from_slice(&base_bytes[src_off..src_off + page_size]);
    misplaced[dst_off..dst_off + 8].copy_from_slice(&dst_page.to_le_bytes());
    let misplaced_path = t.dir().join("misplaced.db");
    std::fs::write(&misplaced_path, misplaced).unwrap();
    let go_misplaced = go_check_messages(bin, &misplaced_path);
    let rust_misplaced = rust_check_messages(&misplaced_path, boltdb::CheckOptions::default());
    assert_eq!(rust_misplaced, go_misplaced);
    assert_eq!(rust_misplaced.len(), 1, "{rust_misplaced:?}");
    assert!(
        rust_misplaced[0].contains(&format!(
            "leaf page({dst_page}) needs to be >= the key in the ancestor"
        )),
        "{rust_misplaced:?}"
    );
}

#[test]
fn check_with_page_id_limits_to_subtree() {
    let t = common::TempDb::new();
    let base_path = t.dir().join("subtree-base.db");
    let db = DB::open_with(&base_path, opts().page_size(1024)).unwrap();
    let value = vec![b's'; 64];
    db.update(|tx| {
        let a = tx.create_bucket(b"a")?;
        for index in 0..100u32 {
            a.put(format!("a{index:03}").as_bytes(), &value)?;
        }
        let b = tx.create_bucket(b"b")?;
        for index in 0..100u32 {
            b.put(format!("b{index:03}").as_bytes(), &value)?;
        }
        Ok(())
    })
    .unwrap();
    let tx = db.begin().unwrap();
    let root_a = tx.bucket(b"a").unwrap().root();
    let root_b = tx.bucket(b"b").unwrap().root();
    let high_water = tx.size() / 1024;
    tx.rollback().unwrap();
    db.close().unwrap();

    let bytes = std::fs::read(&base_path).unwrap();
    let a_leaf = branch_children(&bytes, root_a, 1024)[0];
    let corrupt = corrupt_leaf_page(&bytes, 1024, a_leaf, "order");
    let corrupt_path = t.dir().join("subtree-corrupt.db");
    std::fs::write(&corrupt_path, corrupt).unwrap();

    let db = DB::open_with(
        &corrupt_path,
        opts().read_only(true).pre_load_freelist(true),
    )
    .unwrap();
    let tx = db.begin().unwrap();
    assert!(!tx.check(boltdb::CheckOptions::default()).is_empty());
    let subtree = tx.check(boltdb::CheckOptions {
        page_id: Some(root_b),
        ..Default::default()
    });
    assert!(
        subtree.is_empty(),
        "subtree check leaked errors: {subtree:?}"
    );
    let out_of_range = tx.check(boltdb::CheckOptions {
        page_id: Some(high_water),
        ..Default::default()
    });
    assert_eq!(out_of_range.len(), 1);
    assert_eq!(
        out_of_range[0].message,
        format!("page ID ({high_water}) out of range [2, {high_water})")
    );
    tx.rollback().unwrap();
    db.close().unwrap();
}

#[test]
fn check_custom_stringers_render_keys() {
    fn custom_key(bytes: &[u8]) -> String {
        format!("custom:{}", String::from_utf8_lossy(bytes))
    }
    let t = common::TempDb::new();
    let base_path = t.dir().join("custom-base.db");
    build_check_base(&base_path);
    let bytes = std::fs::read(&base_path).unwrap();
    let db = DB::open_with(&base_path, opts().page_size(4096)).unwrap();
    let tx = db.begin().unwrap();
    let root = tx.bucket(b"data").unwrap().root();
    tx.rollback().unwrap();
    let leaf = branch_children(&bytes, root, 4096)[1];
    let corrupt = corrupt_leaf_page(&bytes, 4096, leaf, "order");
    let corrupt_path = t.dir().join("custom-corrupt.db");
    std::fs::write(&corrupt_path, corrupt).unwrap();
    let messages = rust_check_messages(
        &corrupt_path,
        boltdb::CheckOptions {
            key_to_string: custom_key,
            ..Default::default()
        },
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("(hex)custom:")),
        "{messages:?}"
    );
}

#[test]
fn strict_mode_commit_returns_check_failed_and_preserves_prior_state() {
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "strict_mode_strict_commit_child", "--nocapture"])
        .env("BOLTDB_TEST_STRICT_CORRUPT", "key_order")
        .env("BOLTDB_TEST_STRICT_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success(), "strict-mode corruption child test failed");
}

#[test]
fn strict_mode_strict_commit_child() {
    if std::env::var("BOLTDB_TEST_STRICT_CHILD").ok().as_deref() != Some("1") {
        eprintln!("strict-mode child test skipped without parent env");
        return;
    }
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"prior", b"committed")?;
        Ok(())
    })
    .unwrap();
    assert!(!db.strict_mode());
    db.set_strict_mode(true);
    assert!(db.strict_mode());

    let result = db.update(|tx| {
        let bucket = tx.bucket(b"b").unwrap();
        bucket.put(b"new", b"value")?;
        // The corruption hook operates on a physical leaf.
        bucket.put(b"second", &[1; 2048])?;
        Ok(())
    });
    match &result {
        Err(Error::CheckFailed(message)) => {
            assert!(!message.is_empty());
            assert!(
                message.contains("needs to be >"),
                "unexpected check failure: {message}"
            );
        }
        other => panic!("expected CheckFailed, got {other:?}"),
    }

    db.view(|tx| {
        let bucket = tx.bucket(b"b").unwrap();
        assert_eq!(bucket.get(b"prior"), Some(b"committed".as_slice()));
        assert_eq!(bucket.get(b"new"), None);
        assert_eq!(bucket.get(b"second"), None);
        assert!(tx.check(boltdb::CheckOptions::default()).is_empty());
        Ok(())
    })
    .unwrap();

    db.update(|tx| {
        tx.bucket(b"b").unwrap().put(b"clean", b"ok")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"b").unwrap().get(b"clean"),
            Some(b"ok".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn strict_mode_is_inert_on_clean_commits() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.set_strict_mode(true);
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for index in 0..50u32 {
            b.put(format!("k{index:02}").as_bytes(), b"value")?;
        }
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"b").unwrap().get(b"k00"),
            Some(b"value".as_slice())
        );
        assert!(tx.check(boltdb::CheckOptions::default()).is_empty());
        Ok(())
    })
    .unwrap();
}

#[test]
fn strict_mode_is_inert_for_read_only_databases() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }
    let db = DB::open_with(t.path(), opts().read_only(true)).unwrap();
    db.set_strict_mode(true);
    assert!(db.strict_mode());
    assert!(matches!(db.begin_writable(), Err(Error::DatabaseReadOnly)));
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

fn go_dump(bin: &str, path: &std::path::Path) -> serde_json::Value {
    let output = std::process::Command::new(bin)
        .args(["dump", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "go dump failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn seed_compact_source(path: &std::path::Path) {
    let db = DB::open_with(path, opts().page_size(4096)).unwrap();
    db.update(|tx| {
        let alpha = tx.create_bucket(b"alpha")?;
        alpha.set_sequence(42)?;
        for index in 0..30u32 {
            alpha.put(
                format!("a{index:02}").as_bytes(),
                format!("value-{index}").as_bytes(),
            )?;
        }
        let beta = alpha.create_bucket(b"beta")?;
        beta.set_sequence(99)?;
        beta.put(b"k1", b"v1")?;
        beta.put(b"k2", b"v2")?;
        let empty = alpha.create_bucket(b"empty")?;
        empty.set_sequence(7)?;
        let gamma = tx.create_bucket(b"gamma")?;
        gamma.set_sequence(5)?;
        gamma.put(b"g", b"gv")?;
        Ok(())
    })
    .unwrap();
}

fn max_meta_txid(path: &std::path::Path, page_size: usize) -> u64 {
    let bytes = std::fs::read(path).unwrap();
    (0..2)
        .map(|slot| read_u64_at(&bytes, slot * page_size + 64))
        .max()
        .unwrap_or(0)
}

#[test]
fn compact_output_is_logically_equal_and_go_readable() {
    let bin = common::interop_bin();
    let t = common::TempDb::new();
    let src_path = t.dir().join("compact-src.db");
    let dst_path = t.dir().join("compact-dst.db");
    seed_compact_source(&src_path);
    let src = DB::open_with(&src_path, opts().page_size(4096)).unwrap();
    let dst = DB::open_with(&dst_path, opts().page_size(4096)).unwrap();
    boltdb::compact(&dst, &src, 0).unwrap();
    src.close().unwrap();
    dst.close().unwrap();
    common::go_check(&dst_path);
    assert_eq!(
        go_dump(bin, &src_path),
        go_dump(bin, &dst_path),
        "compacted database is not logically equal to source"
    );
}

#[test]
fn compact_reclaims_space_after_churn() {
    let t = common::TempDb::new();
    let src_path = t.dir().join("churn-src.db");
    let dst_path = t.dir().join("churn-dst.db");
    let db = DB::open_with(&src_path, opts().page_size(1024)).unwrap();
    let value = vec![b'c'; 512];
    db.update(|tx| {
        let b = tx.create_bucket(b"data")?;
        for index in 0..240u32 {
            b.put(format!("k{index:04}").as_bytes(), &value)?;
        }
        Ok(())
    })
    .unwrap();
    db.update(|tx| {
        let b = tx.bucket(b"data").unwrap();
        for index in 0..240u32 {
            b.delete(format!("k{index:04}").as_bytes())?;
        }
        b.put(b"survivor", b"payload")?;
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    let before = std::fs::metadata(&src_path).unwrap().len();
    let src = DB::open_with(&src_path, opts().page_size(1024)).unwrap();
    let dst = DB::open_with(&dst_path, opts().page_size(1024)).unwrap();
    boltdb::compact(&dst, &src, 0).unwrap();
    src.close().unwrap();
    dst.close().unwrap();
    let after = std::fs::metadata(&dst_path).unwrap().len();
    assert!(
        after < before,
        "compaction did not reclaim space: before={before} after={after}"
    );
    common::go_check(&dst_path);
}

#[test]
fn compact_honors_tx_max_size_with_multiple_commits() {
    let t = common::TempDb::new();
    let src_path = t.dir().join("batch-src.db");
    let dst_path = t.dir().join("batch-dst.db");
    let db = DB::open_with(&src_path, opts().page_size(4096)).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"data")?;
        for index in 0..80u32 {
            b.put(format!("k{index:03}").as_bytes(), &[b'v'; 32])?;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    let src = DB::open_with(&src_path, opts().page_size(4096)).unwrap();
    let dst = DB::open_with(&dst_path, opts().page_size(4096)).unwrap();
    boltdb::compact(&dst, &src, 160).unwrap();
    src.close().unwrap();
    dst.close().unwrap();
    assert!(
        max_meta_txid(&dst_path, 4096) > 1,
        "small tx_max_size must produce multiple destination commits"
    );
    common::go_check(&dst_path);
}

#[test]
fn compact_into_non_empty_destination_fails_like_reference() {
    let t = common::TempDb::new();
    let src_path = t.dir().join("nonempty-src.db");
    let dst_path = t.dir().join("nonempty-dst.db");
    seed_compact_source(&src_path);
    {
        let dst = DB::open_with(&dst_path, opts().page_size(4096)).unwrap();
        dst.update(|tx| {
            tx.create_bucket(b"alpha")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }
    let src = DB::open_with(&src_path, opts().page_size(4096)).unwrap();
    let dst = DB::open_with(&dst_path, opts().page_size(4096)).unwrap();
    assert!(matches!(
        boltdb::compact(&dst, &src, 0),
        Err(Error::BucketExists)
    ));
    dst.view(|tx| {
        assert_eq!(
            tx.bucket(b"alpha").unwrap().get(b"k"),
            Some(b"v".as_slice())
        );
        assert!(tx.bucket(b"gamma").is_none());
        Ok(())
    })
    .unwrap();
    src.close().unwrap();
    dst.close().unwrap();
    common::go_check(&dst_path);
}

#[test]
fn compact_preserves_sequences_and_nested_buckets() {
    let t = common::TempDb::new();
    let src_path = t.dir().join("seq-src.db");
    let dst_path = t.dir().join("seq-dst.db");
    seed_compact_source(&src_path);
    let src = DB::open_with(&src_path, opts().page_size(4096)).unwrap();
    let dst = DB::open_with(&dst_path, opts().page_size(4096)).unwrap();
    boltdb::compact(&dst, &src, 0).unwrap();
    src.close().unwrap();
    dst.close().unwrap();
    let dst = DB::open_with(&dst_path, opts().page_size(4096)).unwrap();
    dst.view(|tx| {
        let alpha = tx.bucket(b"alpha").unwrap();
        assert_eq!(alpha.sequence()?, 42);
        let beta = alpha.bucket(b"beta").unwrap();
        assert_eq!(beta.sequence()?, 99);
        assert_eq!(beta.get(b"k1"), Some(b"v1".as_slice()));
        assert_eq!(beta.get(b"k2"), Some(b"v2".as_slice()));
        assert_eq!(alpha.bucket(b"empty").unwrap().sequence()?, 7);
        assert_eq!(tx.bucket(b"gamma").unwrap().sequence()?, 5);
        Ok(())
    })
    .unwrap();
}

fn flag_harmless() -> i32 {
    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        0x1000000
    }
    #[cfg(target_os = "linux")]
    {
        0x80000
    }
    #[cfg(not(unix))]
    {
        0x4000
    }
}

fn recording_open_hook(calls: Arc<Mutex<Vec<(PathBuf, i32, u32)>>>) -> OpenFileHook {
    Arc::new(move |path, flags, mode| {
        calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((path.to_path_buf(), flags, mode));
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        if flags & open_flags::O_RDWR != 0 {
            options.write(true).create(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(mode);
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let extra = flags & !(open_flags::O_RDWR | open_flags::O_CREAT);
            if extra != 0 {
                options.custom_flags(extra);
            }
        }
        options.open(path)
    })
}

fn seed_write_flag_tree(db: &DB) {
    db.update(|tx| {
        let bucket = tx.create_bucket(b"data")?;
        for index in 0..300u32 {
            bucket.put(format!("k{index:04}").as_bytes(), &[index as u8; 100])?;
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn write_flag_zero_keeps_snapshot_bytes() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    seed_write_flag_tree(&db);
    let tx = db.begin().unwrap();
    let mut before = Vec::new();
    tx.write_to(&mut before).unwrap();
    db.update(|tx| {
        tx.bucket(b"data")
            .unwrap()
            .put(b"k0000", b"changed value")?;
        Ok(())
    })
    .unwrap();
    let mut after = Vec::new();
    tx.write_to(&mut after).unwrap();
    assert_eq!(before, after);
    tx.rollback().unwrap();
    db.close().unwrap();
}

#[test]
fn write_flag_nonzero_reopens_path_with_custom_flags() {
    let t = common::TempDb::new();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let hook = recording_open_hook(calls.clone());
    let db = DB::open_with(t.path(), opts().open_file(hook)).unwrap();
    seed_write_flag_tree(&db);
    calls.lock().unwrap().clear();
    let flag = flag_harmless();
    let tx = db.begin().unwrap();
    tx.set_write_flag(flag);
    let mut copy = Vec::new();
    tx.write_to(&mut copy).unwrap();
    let calls = calls.lock().unwrap();
    assert!(
        calls
            .iter()
            .any(|(_, flags, mode)| *mode == 0 && *flags == (open_flags::O_RDONLY | flag)),
        "{calls:?}"
    );
    let copy_path = t.dir().join("custom-flags-copy.db");
    std::fs::write(&copy_path, &copy).unwrap();
    common::go_check(&copy_path);
    tx.rollback().unwrap();
    db.close().unwrap();
}

#[test]
fn write_flag_nonzero_streams_live_data_pages() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    seed_write_flag_tree(&db);
    let tx = db.begin().unwrap();
    tx.set_write_flag(flag_harmless());
    let mut copy = Vec::new();
    tx.write_to(&mut copy).unwrap();
    tx.rollback().unwrap();
    db.close().unwrap();
    let copy_path = t.dir().join("live-data-copy.db");
    std::fs::write(&copy_path, &copy).unwrap();
    common::go_check(&copy_path);
    let copy = DB::open_with(&copy_path, opts()).unwrap();
    copy.view(|tx| {
        assert_eq!(
            tx.bucket(b"data").unwrap().get(b"k0001"),
            Some([1u8; 100].as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn write_flag_is_per_transaction() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let first = db.begin().unwrap();
    assert_eq!(first.write_flag(), 0);
    first.set_write_flag(flag_harmless());
    assert_eq!(first.write_flag(), flag_harmless());
    let second = db.begin().unwrap();
    assert_eq!(second.write_flag(), 0);
    second.rollback().unwrap();
    first.rollback().unwrap();
    let third = db.begin().unwrap();
    assert_eq!(third.write_flag(), 0);
    third.rollback().unwrap();
}

#[test]
fn write_flag_platform_parity() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    seed_write_flag_tree(&db);
    let tx = db.begin().unwrap();
    tx.set_write_flag(flag_harmless());
    let mut copy = Vec::new();
    tx.write_to(&mut copy).unwrap();
    assert!(!copy.is_empty());
    tx.rollback().unwrap();
    db.close().unwrap();
}

#[test]
fn backup_isolation_preserves_unowned_siblings() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("source.db");
    let db = DB::open(&src).unwrap();
    let sibling = dir.path().join("copy.bolttmp");
    let dest = dir.path().join("copy.db");
    std::fs::write(&sibling, b"unrelated").unwrap();
    db.view(|tx| tx.copy_file(&dest)).unwrap();
    assert_eq!(std::fs::read(&sibling).unwrap(), b"unrelated");
    std::fs::remove_file(&sibling).unwrap();
    std::fs::hard_link(&src, &sibling).unwrap();
    let before = std::fs::read(&src).unwrap();
    thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| db.view(|tx| tx.copy_file(&dest)).unwrap());
        }
    });
    assert_eq!(std::fs::read(&src).unwrap(), before);
    assert!(same_file::is_same_file(&src, &sibling).unwrap());
    DB::open(&dest).unwrap();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
}

#[test]
fn backup_readonly_freelist_matrix() {
    for size in [4096, 8192, 16384, 65536] {
        for backend in [boltdb::FreelistType::Array, boltdb::FreelistType::HashMap] {
            for absent in [true, false] {
                let dir = tempfile::tempdir().unwrap();
                let src = dir.path().join("db");
                let copy = dir.path().join("backup.bolttmp");
                let options = Options::default().page_size(size).freelist_type(backend);
                DB::open_with(&src, options.clone().no_freelist_sync(absent))
                    .unwrap()
                    .update(|tx| tx.create_bucket(b"b")?.put(b"k", b"value"))
                    .unwrap();
                for preload in [false, true] {
                    let db = DB::open_with(
                        &src,
                        options.clone().read_only(true).pre_load_freelist(preload),
                    )
                    .unwrap();
                    db.view(|tx| {
                        let mut bytes = Vec::new();
                        tx.write_to(&mut bytes)?;
                        tx.copy_file(&copy)?;
                        assert_eq!(std::fs::read(&copy)?, bytes);
                        DB::open_with(&copy, options.clone().read_only(true))?.view(|r| {
                            assert_eq!(r.bucket(b"b").unwrap().get(b"k"), Some(&b"value"[..]));
                            Ok(())
                        })
                    })
                    .unwrap();
                }
            }
        }
    }
}

#[test]
fn backup_and_compact_bound_heap() {
    let dir = tempfile::tempdir().unwrap();
    let src = DB::open(dir.path().join("src")).unwrap();
    let dst = DB::open(dir.path().join("dst")).unwrap();
    src.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for i in 0u32..128 {
            b.put(&i.to_be_bytes(), &[7; 16384])?;
        }
        Ok(())
    })
    .unwrap();
    let export =
        allocation_counter::measure(|| src.view(|tx| tx.write_to(std::io::sink())).unwrap());
    let compact = allocation_counter::measure(|| boltdb::compact(&dst, &src, 65536).unwrap());
    assert!(
        export.bytes_max < 256 * 1024 && compact.bytes_max < 2 * 1024 * 1024,
        "{export:?} {compact:?}"
    );
}

#[test]
fn compact_failure_retains_only_committed_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let src = DB::open(dir.path().join("src")).unwrap();
    src.update(|tx| {
        for name in [b"a", b"b", b"c"] {
            tx.create_bucket(name)?;
        }
        Ok(())
    })
    .unwrap();
    for limit in [0, 2] {
        let dst = DB::open(dir.path().join(limit.to_string())).unwrap();
        dst.update(|tx| tx.create_bucket(b"c")?.put(b"k", b"existing"))
            .unwrap();
        assert!(matches!(
            boltdb::compact(&dst, &src, limit),
            Err(Error::BucketExists)
        ));
        dst.view(|tx| {
            for name in [b"a", b"b"] {
                assert_eq!(tx.bucket(name).is_some(), limit == 2);
            }
            assert_eq!(tx.bucket(b"c").unwrap().get(b"k"), Some(&b"existing"[..]));
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn damaged_scan_never_commits_a_successful_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source");
    let db = DB::open_with(&path, opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"data")?;
        for i in 0u32..120 {
            b.put(&i.to_be_bytes(), &[i as u8; 128])?;
        }
        Ok(())
    })
    .unwrap();
    let root = db.begin().unwrap().bucket(b"data").unwrap().root();
    db.close().unwrap();
    let image = std::fs::read(&path).unwrap();
    let leaf = branch_children(&image, root, 4096)[1] as usize * 4096;
    assert_eq!(read_u16_at(&image, leaf + 8), 2);
    let mut failures = Vec::new();
    for case in ["valid", "value", "id", "key", "cycle", "two_page_cycle"] {
        let mut bytes = image.clone();
        match case {
            "two_page_cycle" => {
                // Redirect the second leaf through a branch back to its parent.
                bytes[leaf + 8..leaf + 10].copy_from_slice(&1u16.to_le_bytes());
                bytes[leaf + 10..leaf + 12].copy_from_slice(&1u16.to_le_bytes());
                bytes[leaf + 16..leaf + 20].copy_from_slice(&16u32.to_le_bytes());
                bytes[leaf + 20..leaf + 24].copy_from_slice(&4u32.to_le_bytes());
                bytes[leaf + 24..leaf + 32].copy_from_slice(&root.to_le_bytes());
                let key = image[leaf + 16..leaf + 20].try_into().unwrap();
                let pos = leaf + 16 + u32::from_le_bytes(key) as usize;
                bytes[leaf + 32..leaf + 36].copy_from_slice(&image[pos..pos + 4]);
            }
            "cycle" => {
                let child = root as usize * 4096 + 16 + 16 + 8;
                bytes[child..child + 8].copy_from_slice(&root.to_le_bytes());
            }
            "value" => bytes[leaf + 44..leaf + 48].fill(0xff),
            "id" => bytes[leaf..leaf + 8].fill(0),
            "key" => bytes[leaf + 24..leaf + 28].fill(0xff),
            _ => {}
        }
        std::fs::write(&path, &bytes).unwrap();
        let src = DB::open_with(&path, opts().read_only(true).pre_load_freelist(true)).unwrap();
        let tx = src.begin().unwrap();
        let b = tx.bucket(b"data").unwrap();
        let mut seen = 0;
        let scan = b.for_each(|_, _| {
            seen += 1;
            Ok(())
        });
        let children = b.for_each_bucket(|_, _| Ok(()));
        let errors = tx.check(Default::default());
        let valid = case == "valid";
        if scan.is_ok() != valid || children.is_ok() != valid || errors.is_empty() != valid {
            failures.push(format!(
                "{case} scan={scan:?} seen={seen} children={children:?} check={errors:?}"
            ));
        }
        for limit in [0, 512] {
            let dst = DB::open_with(dir.path().join(format!("{case}-{limit}")), opts()).unwrap();
            let result = boltdb::compact(&dst, &src, limit);
            let copy = dst.begin().unwrap();
            let data = copy.bucket(b"data");
            // Three 132-byte records fit each 512-byte batch. Only starting
            // the next batch commits the previous one.
            let expected = if valid {
                assert_eq!(seen, 120);
                120
            } else if limit == 0 {
                0
            } else {
                assert!(seen > 3 && seen < 120);
                (seen - 1) / 3 * 3
            };
            for i in 0u32..120 {
                let value = [i as u8; 128];
                assert_eq!(
                    data.as_ref().and_then(|b| b.get(&i.to_be_bytes())),
                    (i < expected).then_some(value.as_slice()),
                    "{case} limit={limit} record={i}"
                );
            }
            if result.is_ok() != valid || (!valid && limit == 0 && data.is_some()) {
                failures.push(format!(
                    "{case} limit={limit} result={result:?} expected={expected}/120"
                ));
            }
        }
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn damaged_inline_value_fails_check_and_compaction() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let db = DB::open_with(&path, opts()).unwrap();
    db.update(|tx| tx.create_bucket(b"tiny")?.put(b"k", b"v"))
        .unwrap();
    let root = db.begin().unwrap().cursor().bucket().root() as usize * 4096;
    db.close().unwrap();
    assert!(root >= 8192);
    let image = std::fs::read(&path).unwrap();
    let slot = root + 16;
    let inline = slot + read_u32_at(&image, slot + 4) as usize + 4 + 16;
    assert_eq!(read_u16_at(&image, inline + 8), 2);
    let offset = inline + 28;
    let mut bytes = image.clone();
    bytes[offset..offset + 4].fill(0xff);
    std::fs::write(&path, bytes).unwrap();
    let db = DB::open_with(&path, opts().read_only(true)).unwrap();
    let tx = db.begin().unwrap();
    assert!(!tx.check(Default::default()).is_empty());
    let dst = DB::open(dir.path().join(format!("{offset}"))).unwrap();
    assert!(boltdb::compact(&dst, &db, 0).is_err());
}

#[test]
fn damaged_top_level_leaf_aborts_transaction_iteration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let db = DB::open_with(&path, opts()).unwrap();
    db.update(|tx| {
        for i in 0u32..160 {
            tx.create_bucket(&i.to_be_bytes())?;
        }
        Ok(())
    })
    .unwrap();
    let root = db.begin().unwrap().cursor().bucket().root();
    db.close().unwrap();
    let mut image = std::fs::read(&path).unwrap();
    let leaf = branch_children(&image, root, 4096)[1] as usize * 4096;
    image[leaf..leaf + 8].fill(0);
    std::fs::write(&path, image).unwrap();
    let db = DB::open_with(&path, opts().read_only(true)).unwrap();
    let dst = DB::open(dir.path().join("dst")).unwrap();
    assert!(db.view(|tx| tx.for_each(|_, _| Ok(()))).is_err());
    assert!(boltdb::compact(&dst, &db, 0).is_err());
}
