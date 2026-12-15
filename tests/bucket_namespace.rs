mod common;

use boltdb::{DB, Error, Options};

fn opts() -> Options {
    Options::default().page_size(1024)
}

fn seed(t: &common::TempDb) {
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let parent = tx.create_bucket(b"p")?;
        for index in 0..60u32 {
            parent.put(format!("pk{index:03}").as_bytes(), &[index as u8; 32][..])?;
        }
        let child = parent.create_bucket(b"c")?;
        for index in 0..30u32 {
            child.put(format!("ck{index:03}").as_bytes(), &[index as u8; 32][..])?;
        }
        Ok(())
    })
    .unwrap();
    drop(db);
    common::go_check(&t.path());
}

#[test]
fn delete_child_then_parent_frees_each_page_once() {
    let t = common::TempDb::new();
    seed(&t);
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.bucket(b"p").unwrap().delete_bucket(b"c")?;
        tx.delete_bucket(b"p")?;
        Ok(())
    })
    .unwrap();
    drop(db);
    common::go_check(&t.path());
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        assert!(tx.bucket(b"p").is_none());
        Ok(())
    })
    .unwrap();
}

#[test]
fn moved_bucket_then_deleted_source_keeps_live_pages() {
    let t = common::TempDb::new();
    seed(&t);
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let p = tx.bucket(b"p").unwrap();
        tx.move_bucket(b"c", Some(&p), None)?;
        assert!(tx.bucket(b"c").is_some());
        tx.delete_bucket(b"p")?;
        let c = tx
            .bucket(b"c")
            .expect("moved bucket survives source delete");
        assert_eq!(c.get(b"ck000"), Some(&[0u8; 32][..]));
        Ok(())
    })
    .unwrap();
    drop(db);
    common::go_check(&t.path());
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        assert!(tx.bucket(b"p").is_none());
        assert_eq!(
            tx.bucket(b"c").unwrap().get(b"ck029"),
            Some(&[29u8; 32][..])
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn promoted_persisted_nested_bucket_is_found_in_tx_and_after_reopen() {
    let t = common::TempDb::new();
    seed(&t);
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let p = tx.bucket(b"p").unwrap();
        tx.move_bucket(b"c", Some(&p), None)?;
        let c = tx.bucket(b"c").expect("promoted bucket visible in tx");
        assert_eq!(c.get(b"ck000"), Some(&[0u8; 32][..]));
        Ok(())
    })
    .unwrap();
    drop(db);
    common::go_check(&t.path());
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        assert!(tx.bucket(b"p").is_some());
        assert_eq!(
            tx.bucket(b"c").unwrap().get(b"ck029"),
            Some(&[29u8; 32][..])
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn move_into_own_descendant_is_rejected_without_change() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let a = tx.create_bucket(b"a")?;
        a.put(b"k", b"v")?;
        let d = a.create_bucket(b"d")?;
        d.put(b"nested", b"value")?;
        Ok(())
    })
    .unwrap();
    db.update(|tx| {
        let a = tx.bucket(b"a").unwrap();
        let d = a.bucket(b"d").unwrap();
        assert!(matches!(
            tx.move_bucket(b"a", None, Some(&d)),
            Err(Error::SameBuckets)
        ));
        assert!(tx.bucket(b"a").is_some());
        assert!(tx.bucket(b"a").unwrap().bucket(b"d").is_some());
        Ok(())
    })
    .unwrap();
    drop(db);
    common::go_check(&t.path());
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"a").unwrap().get(b"k"), Some(b"v".as_slice()));
        assert_eq!(
            tx.bucket(b"a")
                .unwrap()
                .bucket(b"d")
                .unwrap()
                .get(b"nested"),
            Some(b"value".as_slice())
        );
        Ok(())
    })
    .unwrap();
}
