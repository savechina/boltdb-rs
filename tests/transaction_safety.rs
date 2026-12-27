mod common;
use boltdb::{DB, Error, FreelistType, Options};

#[test]
fn views_cannot_escape_their_owner() {
    for expr in [
        "b.get(b\"k\").unwrap()",
        "c.first().unwrap().key()",
        "c.first().unwrap().value().unwrap()",
    ] {
        for begin in ["begin", "begin_writable"] {
            common::assert_external_compile_fails(
                &format!(
                    r#"fn escape(db:&boltdb::DB)->&[u8]{{
 let tx=db.{begin}().unwrap();let b=tx.bucket(b"b").unwrap();let c=b.cursor();let v={expr};tx.rollback().unwrap();v
 }} fn main(){{}}"#
                ),
                "E0515",
            );
        }
    }
}

#[test]
fn managed_clones_cannot_finish() {
    let tmp = common::TempDb::new();
    let db = DB::open(tmp.path()).unwrap();
    let attempt = db.update(|tx| {
        let b = tx.create_bucket(b"unexpected")?;
        assert!(b.tx().commit().is_err());
        assert!(tx.clone().rollback().is_err());
        Err(Error::Invalid)
    });
    assert!(matches!(attempt, Err(Error::Invalid)));
    db.view(|tx| {
        assert!(tx.bucket(b"unexpected").is_none());
        assert!(tx.clone().commit().is_err());
        assert!(tx.clone().rollback().is_err());
        Ok(())
    })
    .unwrap();
    db.batch(|tx| {
        assert!(tx.clone().commit().is_err());
        Ok(())
    })
    .unwrap();
}

#[test]
fn moved_grandchild_survives_ancestor_deletion() {
    for backend in [FreelistType::Array, FreelistType::HashMap] {
        let tmp = common::TempDb::new();
        let path = tmp.path();
        let open = || {
            DB::open_with(
                &path,
                Options::default().page_size(1024).freelist_type(backend),
            )
            .unwrap()
        };
        let db = open();
        db.update(|tx| {
            tx.create_bucket(b"p")?
                .create_bucket(b"m")?
                .create_bucket(b"c")?
                .put(b"k", &[42; 4096])
        })
        .unwrap();
        let reader = db.begin().unwrap();
        db.update(|tx| {
            let m = tx.bucket(b"p").unwrap().bucket(b"m").unwrap();
            tx.move_bucket(b"c", Some(&m), None)?;
            tx.delete_bucket(b"p")
        })
        .unwrap();
        assert!(
            reader
                .bucket(b"p")
                .unwrap()
                .bucket(b"m")
                .unwrap()
                .bucket(b"c")
                .is_some()
        );
        reader.rollback().unwrap();
        drop(db);
        common::go_check(&path);
        let db = open();
        db.update(|tx| tx.create_bucket(b"reuse")?.put(b"k", &[1; 4096]))
            .unwrap();
        db.view(|tx| {
            assert!(tx.check(Default::default()).is_empty());
            assert_eq!(
                tx.bucket(b"c").unwrap().get(b"k"),
                Some([42; 4096].as_slice())
            );
            Ok(())
        })
        .unwrap();
        drop(db);
        common::go_check(&path);
    }
}

#[test]
fn aborted_writes_leave_pages_reusable_only_when_unreachable() {
    for backend in [FreelistType::Array, FreelistType::HashMap] {
        for explicit in [true, false] {
            let t = common::TempDb::new();
            let path = t.path();
            let db = DB::open_with(
                &path,
                Options::default().page_size(1024).freelist_type(backend),
            )
            .unwrap();
            db.update(|tx| tx.create_bucket(b"p")?.put(b"k", &[42; 4096]))
                .unwrap();
            let tx = db.begin_writable().unwrap();
            tx.delete_bucket(b"p").unwrap();
            if explicit {
                tx.rollback().unwrap();
            } else {
                drop(tx);
            }
            db.update(|tx| {
                tx.create_bucket(b"next")?;
                Ok(())
            })
            .unwrap();
            drop(db);
            common::go_check(&path);
            let db = DB::open(&path).unwrap();
            db.view(|tx| {
                assert!(tx.check(Default::default()).is_empty());
                assert_eq!(
                    tx.bucket(b"p").unwrap().get(b"k"),
                    Some([42; 4096].as_slice())
                );
                Ok(())
            })
            .unwrap();
        }
    }
}

#[test]
fn closed_clone_retains_borrowed_pages() {
    let t = common::TempDb::new();
    let db = DB::open(t.path()).unwrap();
    db.update(|tx| tx.create_bucket(b"p")?.put(b"k", &[42; 4096]))
        .unwrap();
    let tx = db.begin().unwrap();
    let b = tx.bucket(b"p").unwrap();
    let c = b.cursor();
    let bytes = b.get(b"k").unwrap();
    let entry = c.first().unwrap();
    tx.clone().rollback().unwrap();
    drop(tx);
    for n in 0..5 {
        db.update(|w| w.bucket(b"p").unwrap().put(b"k", &[n; 4096]))
            .unwrap();
    }
    assert_eq!(bytes, &[42; 4096]);
    assert_eq!(entry.value(), Some(bytes));
}

#[test]
fn closed_reader_holds_file_lock_until_last_borrow_drops() {
    let tmp = common::TempDb::new();
    let db = DB::open(tmp.path()).unwrap();
    db.update(|tx| tx.create_bucket(b"p")?.put(b"k", b"value"))
        .unwrap();
    let tx = db.begin().unwrap();
    let b = tx.bucket(b"p").unwrap();
    let view = b.get(b"k").unwrap();
    tx.rollback().unwrap();
    db.clone().close().unwrap();
    let reopen = || {
        DB::open_with(
            tmp.path(),
            Options::default().timeout(std::time::Duration::from_millis(100)),
        )
    };
    assert!(matches!(reopen(), Err(Error::Timeout)));
    assert_eq!(view, b"value");
    drop(b);
    reopen().unwrap().close().unwrap();
}

#[test]
fn unwinding_manager_discards_staged_deletion() {
    for backend in [FreelistType::Array, FreelistType::HashMap] {
        let tmp = common::TempDb::new();
        let db = DB::open_with(tmp.path(), Options::default().freelist_type(backend)).unwrap();
        db.update(|tx| tx.create_bucket(b"p")?.put(b"k", &[42; 4096]))
            .unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            db.update(|tx| {
                tx.delete_bucket(b"p")?;
                panic!("interrupt after staging");
            })
        }));
        assert!(result.is_err());
        db.update(|tx| tx.create_bucket(b"next")?.put(b"k", &[1; 4096]))
            .unwrap();
        drop(db);
        common::go_check(&tmp.path());
        DB::open(tmp.path())
            .unwrap()
            .view(|tx| {
                assert_eq!(
                    tx.bucket(b"p").unwrap().get(b"k"),
                    Some([42; 4096].as_slice())
                );
                Ok(())
            })
            .unwrap();
    }
}

#[test]
fn top_level_inline_limit_includes_exact_quarter_page() {
    let tmp = common::TempDb::new();
    let db = DB::open_with(tmp.path(), Options::default().page_size(4096)).unwrap();
    // One page header, one leaf element, a one-byte key and the value.
    for size in [991, 992, 991] {
        db.update(|tx| {
            tx.create_bucket_if_not_exists(b"top")?
                .put(b"k", &vec![7; size])
        })
        .unwrap();
        db.view(|tx| {
            let b = tx.bucket(b"top").unwrap();
            assert_eq!(b.root() == 0, size == 991);
            assert_eq!(b.get(b"k").unwrap(), vec![7; size]);
            assert!(tx.check(Default::default()).is_empty());
            Ok(())
        })
        .unwrap();
    }
    drop(db);
    common::go_check(&tmp.path());
}

#[test]
fn staged_inline_stats_track_live_leaf_size() {
    let tmp = common::TempDb::new();
    let db = DB::open(tmp.path()).unwrap();
    db.update(|tx| tx.create_bucket(b"b")?.put(b"k", b"v"))
        .unwrap();
    db.update(|tx| {
        let b = tx.bucket(b"b").unwrap();
        let before = b.stats();
        b.put(b"n", b"2")?;
        let after = b.stats();
        assert_eq!(after.inline_bucket_inuse, before.inline_bucket_inuse + 18);
        assert_eq!(after.leaf_inuse, 0);
        Ok(())
    })
    .unwrap();
}
