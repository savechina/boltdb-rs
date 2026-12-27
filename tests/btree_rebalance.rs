mod common;

use boltdb::{DB, Options};

fn opts() -> Options {
    Options::default().page_size(1024).no_sync(true)
}

fn seed(t: &common::TempDb, count: u32) {
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"b")?;
        for index in 0..count {
            bucket.put(format!("k{index:04}").as_bytes(), &[index as u8; 47][..])?;
        }
        Ok(())
    })
    .unwrap();
}

fn keys_in_tx(db: &DB) -> Vec<Vec<u8>> {
    let mut keys = Vec::new();
    db.view(|tx| {
        let cursor = tx.bucket(b"b").unwrap().cursor();
        let mut entry = cursor.first();
        while let Some(item) = entry {
            keys.push(item.key().to_vec());
            entry = cursor.next();
        }
        Ok(())
    })
    .unwrap();
    keys
}

fn assert_valid(path: &std::path::Path) {
    common::go_check(path);
    let image = std::fs::read(path).unwrap();
    common::page_graph::check_image(&image, common::page_graph::Mode::Strict).unwrap();
}

#[test]
fn sibling_merge_uses_key_order_after_out_of_order_reads() {
    let t = common::TempDb::new();
    seed(&t, 60);
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.bucket(b"b").unwrap();
        assert!(b.get(b"k0059").is_some());
        for index in 16..=20u32 {
            b.delete(format!("k{index:04}").as_bytes())?;
        }
        Ok(())
    })
    .unwrap();
    drop(db);
    assert_valid(&t.path());
    let db = DB::open_with(t.path(), opts()).unwrap();
    let keys = keys_in_tx(&db);
    assert_eq!(keys.len(), 55);
    assert!(keys.contains(&b"k0014".to_vec()));
    assert!(keys.contains(&b"k0015".to_vec()));
}

#[test]
fn merge_survivor_is_rewritten() {
    let t = common::TempDb::new();
    seed(&t, 60);
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.bucket(b"b").unwrap();
        assert!(b.get(b"k0003").is_some());
        for index in 16..=28u32 {
            b.delete(format!("k{index:04}").as_bytes())?;
        }
        let cursor = b.cursor();
        let mut count = 0;
        let mut entry = cursor.first();
        while entry.is_some() {
            count += 1;
            entry = cursor.next();
        }
        assert_eq!(
            count, 47,
            "same-transaction cursor view must retain every survivor"
        );
        Ok(())
    })
    .unwrap();
    drop(db);
    assert_valid(&t.path());
    let db = DB::open_with(t.path(), opts()).unwrap();
    assert_eq!(keys_in_tx(&db).len(), 47);
}

#[test]
fn prepend_split_writes_no_page_zero_separator() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            let bucket = tx.create_bucket(b"b")?;
            for index in 0..200u32 {
                bucket.put(format!("k{index:04}").as_bytes(), &[index as u8; 70][..])?;
            }
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            let bucket = tx.bucket(b"b").unwrap();
            for index in 0..500u32 {
                bucket.put(format!("a{index:04}").as_bytes(), &[index as u8; 16][..])?;
            }
            Ok(())
        })
        .unwrap();
    }
    assert_valid(&t.path());
    let db = DB::open_with(t.path(), opts()).unwrap();
    assert_eq!(keys_in_tx(&db).len(), 700);
}

#[test]
fn deep_delete_inlines_empty_bucket_without_losing_sequence() {
    let t = common::TempDb::new();
    seed(&t, 8192);
    let db = DB::open_with(t.path(), opts()).unwrap();
    let reader = db.begin().unwrap();
    assert!(reader.bucket(b"b").unwrap().stats().depth >= 3);
    db.update(|tx| {
        let b = tx.bucket(b"b").unwrap();
        b.set_sequence(73)?;
        let c = b.cursor();
        let mut next = c.first();
        while next.is_some() {
            c.delete()?;
            next = c.next();
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(
        reader.bucket(b"b").unwrap().get(b"k0000").unwrap().len(),
        47
    );
    reader.rollback().unwrap();
    db.close().unwrap();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        assert_eq!(b.sequence()?, 73);
        let s = b.stats();
        assert_eq!(
            (s.key_n, s.inline_bucket_n, s.leaf_page_n),
            (0, 1, 0),
            "{s:?}"
        );
        assert!(tx.check(Default::default()).is_empty());
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
}
