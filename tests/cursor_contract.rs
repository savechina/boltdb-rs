//! T080: cursor/entry/root-cursor contract wiring (api-contract §4–§6).
mod common;

use boltdb::{DB, Error, Options};

fn opts() -> Options {
    Options::default().page_size(4096)
}

#[test]
fn root_cursor_iterates_top_level_buckets() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"zeta")?.put(b"k", b"v")?;
        tx.create_bucket(b"alpha")?;
        tx.create_bucket(b"mid")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let c = tx.cursor();
        let mut names = Vec::new();
        let mut e = c.first();
        while let Some(entry) = e {
            assert!(entry.value().is_none(), "root entries are buckets");
            names.push(entry.key().to_vec());
            e = c.next();
        }
        assert_eq!(
            names,
            vec![b"alpha".to_vec(), b"mid".to_vec(), b"zeta".to_vec()]
        );
        // reverse traversal
        let mut rev = Vec::new();
        let mut e = c.last();
        while let Some(entry) = e {
            rev.push(entry.key().to_vec());
            e = c.prev();
        }
        assert_eq!(
            rev,
            vec![b"zeta".to_vec(), b"mid".to_vec(), b"alpha".to_vec()]
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn mapped_read_cursor_traverses_multipage_and_nested_buckets() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    db.update(|tx| {
        let root = tx.create_bucket(b"root")?;
        for index in 0..100u32 {
            root.put(
                format!("key-{index:03}").as_bytes(),
                vec![7_u8; 32].as_slice(),
            )?;
        }
        root.create_bucket(b"nested")?.put(b"inner", b"value")?;
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let root = tx.bucket(b"root").unwrap();
        assert!(root.bucket(b"nested").is_some(), "pre-traversal visibility");
        let cursor = root.cursor();

        let mut keys = Vec::new();
        let mut entry = cursor.first();
        while let Some(item) = entry {
            if item.key() == b"nested" {
                assert!(item.value().is_none(), "nested buckets expose no value");
            } else {
                assert!(item.value().is_some());
            }
            keys.push(item.key().to_vec());
            entry = cursor.next();
        }
        let mut expected = (0..100u32)
            .map(|index| format!("key-{index:03}").into_bytes())
            .collect::<Vec<_>>();
        expected.push(b"nested".to_vec());
        assert_eq!(
            keys, expected,
            "forward traversal must cover every leaf page"
        );

        let mut reverse = Vec::new();
        let mut entry = cursor.last();
        while let Some(item) = entry {
            assert_eq!(item.value().is_none(), item.key() == b"nested");
            reverse.push(item.key().to_vec());
            entry = cursor.prev();
        }
        reverse.reverse();
        assert_eq!(reverse, expected);

        assert_eq!(cursor.seek(b"key-041").unwrap().key(), b"key-041");
        assert_eq!(cursor.seek(b"key-041a").unwrap().key(), b"key-042");
        assert!(cursor.seek(b"zz").is_none());

        let nested = root
            .bucket(b"nested")
            .expect("nested bucket remains visible");
        let nested_cursor = nested.cursor();
        let inner = nested_cursor.first().unwrap();
        assert_eq!(inner.key(), b"inner");
        assert_eq!(inner.value(), Some(b"value".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn mapped_cursor_is_invalidated_when_read_transaction_ends() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"a", b"1")?;
        Ok(())
    })
    .unwrap();

    let tx = db.begin().unwrap();
    let bucket = tx.bucket(b"b").unwrap();
    let cursor = bucket.cursor();
    assert_eq!(cursor.first().unwrap().key(), b"a");
    let stale = cursor.clone();
    tx.rollback().unwrap();

    assert!(stale.first().is_none());
    assert!(stale.last().is_none());
    assert!(stale.next().is_none());
    assert!(stale.prev().is_none());
    assert!(stale.seek(b"a").is_none());
    assert!(matches!(stale.delete(), Err(Error::TxClosed)));
}

#[test]
fn cursor_interleaves_records_and_nested_buckets() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        b.put(b"a", b"1")?;
        b.create_bucket(b"child")?;
        b.put(b"z", b"2")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let c = tx.bucket(b"b").unwrap().cursor();
        assert!(
            tx.bucket(b"b").unwrap().bucket(b"child").is_some(),
            "child lookup should work before mapped traversal"
        );
        let e = c.first().unwrap();
        assert_eq!(e.key(), b"a");
        assert_eq!(e.value(), Some(b"1".as_slice()));
        let e = c.next().unwrap();
        assert_eq!(e.key(), b"child");
        assert_eq!(e.value(), None, "nested bucket entry has nil value");
        let e = c.next().unwrap();
        assert_eq!(e.key(), b"z");
        assert_eq!(e.value(), Some(b"2".as_slice()));
        assert!(c.next().is_none());
        // seek lands on nearest >= key
        let e = c.seek(b"b").unwrap();
        assert_eq!(e.key(), b"child");
        Ok(())
    })
    .unwrap();
}

#[test]
fn cursor_bucket_clone_and_entry_lifetimes() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        let c = b.cursor();
        // Cursor::bucket addresses the same namespace.
        assert_eq!(c.bucket().name(), b"b");
        assert_eq!(c.bucket().get(b"k"), Some(b"v".as_slice()));
        // Clone shares state and copies position.
        let c2 = c.clone();
        let _ = c.first();
        assert_eq!(c2.next().unwrap().key(), b"k");
        // Entry key/value outlive the Entry borrow (bounded by 'tx).
        let key: &[u8] = {
            let e = c.first().unwrap();
            e.key()
        };
        assert_eq!(key, b"k");
        // Tx/Bucket/DB handles are cloneable and share state.
        let tx2 = tx.clone();
        assert_eq!(tx2.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        let b2 = b.clone();
        assert_eq!(b2.get(b"k"), Some(b"v".as_slice()));
        assert_eq!(tx.db().path(), db.path());
        Ok(())
    })
    .unwrap();
}

#[test]
fn cursor_delete_rejects_nested_bucket_and_readonly() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        b.put(b"a", b"1")?;
        b.create_bucket(b"child")?;
        Ok(())
    })
    .unwrap();
    // Read-only delete rejected.
    db.view(|tx| {
        let c = tx.bucket(b"b").unwrap().cursor();
        c.first();
        assert!(matches!(c.delete(), Err(Error::TxNotWritable)));
        Ok(())
    })
    .unwrap();
    // Positioned nested bucket rejected; record delete works.
    db.update(|tx| {
        let b = tx.bucket(b"b").unwrap();
        let c = b.cursor();
        c.seek(b"child");
        assert!(matches!(c.delete(), Err(Error::IncompatibleValue)));
        assert!(b.bucket(b"child").is_some());
        c.seek(b"a");
        c.delete().unwrap();
        assert!(b.get(b"a").is_none());
        Ok(())
    })
    .unwrap();
}

#[test]
fn cursor_delete_preserves_position_for_next_and_prev() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for key in ["a", "b", "c", "d"] {
            b.put(key.as_bytes(), b"v")?;
        }
        let c = b.cursor();
        assert_eq!(c.first().unwrap().key(), b"a");
        c.delete()?;
        assert_eq!(c.next().unwrap().key(), b"b");
        c.delete()?;
        assert_eq!(c.next().unwrap().key(), b"c");

        assert_eq!(c.last().unwrap().key(), b"d");
        c.delete()?;
        assert_eq!(c.prev().unwrap().key(), b"c");
        c.delete()?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn cursor_delete_does_not_restart_traversal() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        b.put(b"a", b"1")?;
        b.put(b"b", b"2")?;
        b.put(b"c", b"3")?;

        let c = b.cursor();
        assert_eq!(c.seek(b"b").unwrap().key(), b"b");
        c.delete()?;
        assert_eq!(c.next().unwrap().key(), b"c");
        assert_eq!(c.seek(b"b").unwrap().key(), b"c");

        let c = b.cursor();
        assert_eq!(c.seek(b"b").unwrap().key(), b"c");
        c.delete()?;
        assert_eq!(c.prev().unwrap().key(), b"a");
        Ok(())
    })
    .unwrap();
}

#[test]
fn cloned_cursor_is_rejected_after_commit() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let tx = db.begin_writable().unwrap();
    let bucket = tx.create_bucket(b"b").unwrap();
    bucket.put(b"a", b"1").unwrap();
    bucket.put(b"b", b"2").unwrap();
    let cursor = bucket.cursor();
    assert_eq!(cursor.first().unwrap().key(), b"a");
    let stale = cursor.clone();
    let stale_bucket = cursor.bucket();

    tx.commit().unwrap();

    assert!(stale.first().is_none());
    assert!(stale.last().is_none());
    assert!(stale.next().is_none());
    assert!(stale.prev().is_none());
    assert!(stale.seek(b"a").is_none());
    assert!(matches!(stale.delete(), Err(Error::TxClosed)));
    assert_eq!(stale_bucket.get(b"a"), None);
}

#[test]
fn bucket_delete_rejects_nested_bucket_but_allows_absent_key() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        b.create_bucket(b"child")?.put(b"k", b"v")?;
        assert!(matches!(b.delete(b"child"), Err(Error::IncompatibleValue)));
        assert!(b.delete(b"missing").is_ok());
        assert!(b.bucket(b"child").is_some());
        b.delete(b"record")?;
        b.put(b"record", b"1")?;
        b.delete(b"record")?;
        assert_eq!(b.get(b"record"), None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn cursor_repeat_next_prev_keeps_working_at_boundaries() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for index in 0..1_000u32 {
            let key = format!("{index:05}");
            b.put(key.as_bytes(), key.as_bytes())?;
        }
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        let cursor = b.cursor();
        assert_eq!(cursor.seek(b"00002").unwrap().key(), b"00002");
        for index in 3..1_000u32 {
            assert_eq!(
                cursor.next().unwrap().key(),
                format!("{index:05}").as_bytes()
            );
        }
        for _ in 0..10 {
            assert!(cursor.next().is_none(), "Next must stay exhausted");
        }
        for index in (0..999u32).rev() {
            assert_eq!(
                cursor.prev().unwrap().key(),
                format!("{index:05}").as_bytes()
            );
        }
        for _ in 0..10 {
            assert!(cursor.prev().is_none(), "Prev must stay exhausted");
        }
        for index in 1..1_000u32 {
            assert_eq!(
                cursor.next().unwrap().key(),
                format!("{index:05}").as_bytes()
            );
        }

        let cursor = b.cursor();
        assert_eq!(cursor.seek(b"00998").unwrap().key(), b"00998");
        for index in (0..998u32).rev() {
            assert_eq!(
                cursor.prev().unwrap().key(),
                format!("{index:05}").as_bytes()
            );
        }
        for _ in 0..10 {
            assert!(cursor.prev().is_none(), "Prev must stay exhausted");
        }
        for index in 1..1_000u32 {
            assert_eq!(
                cursor.next().unwrap().key(),
                format!("{index:05}").as_bytes()
            );
        }
        for _ in 0..10 {
            assert!(cursor.next().is_none(), "Next must stay exhausted");
        }
        for index in (0..999u32).rev() {
            assert_eq!(
                cursor.prev().unwrap().key(),
                format!("{index:05}").as_bytes()
            );
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn cursor_skips_empty_pages_after_prefix_and_suffix_deletes() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let prefix = tx.create_bucket(b"prefix")?;
        let suffix = tx.create_bucket(b"suffix")?;
        for index in 0..1_000u32 {
            let key = format!("{index:05}");
            prefix.put(key.as_bytes(), b"")?;
            suffix.put(key.as_bytes(), b"")?;
        }
        for index in 0..600u32 {
            prefix.delete(format!("{index:05}").as_bytes())?;
        }
        for index in 200..1_000u32 {
            suffix.delete(format!("{index:05}").as_bytes())?;
        }

        let cursor = prefix.cursor();
        let mut count = 0;
        let mut entry = cursor.first();
        while let Some(current) = entry {
            assert_eq!(current.key(), format!("{:05}", count + 600).as_bytes());
            count += 1;
            entry = cursor.next();
        }
        assert_eq!(count, 400);

        let cursor = suffix.cursor();
        let mut count = 0;
        let mut entry = cursor.last();
        while let Some(current) = entry {
            assert_eq!(current.key(), format!("{:05}", 199 - count).as_bytes());
            count += 1;
            entry = cursor.prev();
        }
        assert_eq!(count, 200);
        Ok(())
    })
    .unwrap();
}

#[test]
fn seek_at_leaf_end_continues_to_next_leaf() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for index in 0..100u32 {
            let key = format!("k{index:03}");
            b.put(key.as_bytes(), vec![index as u8; 40].as_slice())?;
        }
        Ok(())
    })
    .unwrap();

    let verify = |cursor: &boltdb::Cursor<'_>| {
        for index in 0..99u32 {
            let seek = format!("k{index:03}9");
            let found = cursor
                .seek(seek.as_bytes())
                .unwrap_or_else(|| panic!("seek {seek} must continue into the next leaf"));
            assert_eq!(found.key(), format!("k{:03}", index + 1).as_bytes());
        }
        assert!(cursor.seek(b"k0999").is_none());
    };
    db.view(|tx| {
        verify(&tx.bucket(b"b").unwrap().cursor());
        Ok(())
    })
    .unwrap();
    db.update(|tx| {
        verify(&tx.bucket(b"b").unwrap().cursor());
        Ok(())
    })
    .unwrap();
}

#[test]
fn traversal_skips_leaves_emptied_in_the_transaction() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for index in 0..60u32 {
            b.put(format!("k{index:04}").as_bytes(), &[index as u8; 47][..])?;
        }
        Ok(())
    })
    .unwrap();

    db.update(|tx| {
        let b = tx.bucket(b"b").unwrap();
        assert!(b.get(b"k0000").is_some());
        for index in 12..=24u32 {
            b.delete(format!("k{index:04}").as_bytes())?;
        }
        let expected = (0..60u32)
            .filter(|index| !(12..=24).contains(index))
            .map(|index| format!("k{index:04}").into_bytes())
            .collect::<Vec<_>>();
        let cursor = b.cursor();
        let mut forward = Vec::new();
        let mut entry = cursor.first();
        while let Some(current) = entry {
            forward.push(current.key().to_vec());
            entry = cursor.next();
        }
        assert_eq!(forward, expected);
        let mut reverse = Vec::new();
        let mut entry = cursor.last();
        while let Some(current) = entry {
            reverse.push(current.key().to_vec());
            entry = cursor.prev();
        }
        reverse.reverse();
        assert_eq!(reverse, expected);
        let count = b.cursor().first().map(|entry| entry.key().to_vec());
        assert_eq!(count.as_deref(), Some(b"k0000".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn cursor_boundary_matrix() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().page_size(1024)).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"empty")?;
        let b = tx.create_bucket(b"b")?;
        for key in ["a", "b", "c"] {
            b.put(key.as_bytes(), b"v")?;
        }
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let empty = tx.bucket(b"empty").unwrap();
        let c = empty.cursor();
        assert!(c.first().is_none());
        assert!(c.last().is_none());
        assert!(c.next().is_none());
        assert!(c.prev().is_none());
        assert!(c.seek(b"a").is_none());

        let b = tx.bucket(b"b").unwrap();
        let c = b.cursor();
        assert_eq!(c.seek(b"0").unwrap().key(), b"a");
        assert!(c.seek(b"z").is_none());
        assert_eq!(c.last().unwrap().key(), b"c");
        assert!(c.next().is_none());
        assert_eq!(c.prev().unwrap().key(), b"b");
        assert_eq!(c.first().unwrap().key(), b"a");
        assert!(c.prev().is_none());
        assert_eq!(c.next().unwrap().key(), b"b");
        Ok(())
    })
    .unwrap();

    db.update(|tx| {
        let b = tx.bucket(b"b").unwrap();
        let c = b.cursor();
        assert_eq!(c.first().unwrap().key(), b"a");
        c.delete()?;
        assert_eq!(c.next().unwrap().key(), b"b");
        Ok(())
    })
    .unwrap();
}

#[test]
fn cursor_buckets_only_forward_and_reverse() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"widgets")?;
        b.create_bucket(b"foo")?;
        b.create_bucket(b"bar")?;
        b.create_bucket(b"baz")?;
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let b = tx.bucket(b"widgets").unwrap();
        let cursor = b.cursor();
        let mut forward = Vec::new();
        let mut entry = cursor.first();
        while let Some(current) = entry {
            assert!(current.value().is_none(), "bucket entries expose no value");
            forward.push(current.key().to_vec());
            entry = cursor.next();
        }
        assert_eq!(
            forward,
            vec![b"bar".to_vec(), b"baz".to_vec(), b"foo".to_vec()]
        );

        let mut reverse = Vec::new();
        let mut entry = cursor.last();
        while let Some(current) = entry {
            assert!(current.value().is_none(), "bucket entries expose no value");
            reverse.push(current.key().to_vec());
            entry = cursor.prev();
        }
        assert_eq!(
            reverse,
            vec![b"foo".to_vec(), b"baz".to_vec(), b"bar".to_vec()]
        );
        Ok(())
    })
    .unwrap();
}
