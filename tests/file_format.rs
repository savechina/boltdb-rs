//! US1 (T016): open/create/reopen and invalid-file rejection.
mod common;

use boltdb::{DB, Error, FreelistType, Options};

fn opts() -> Options {
    Options::default().page_size(4096)
}

#[test]
fn open_creates_new_file_with_four_pages() {
    let t = common::TempDb::new();
    let _db = DB::open_with(t.path(), opts()).unwrap();
    assert!(t.path().exists());
    assert_eq!(
        std::fs::metadata(t.path()).unwrap().len(),
        (4096 * 4) as u64
    );
}

#[test]
fn open_reopens_existing_file() {
    let t = common::TempDb::new();
    {
        let _db = DB::open_with(t.path(), opts()).unwrap();
    } // drop releases the file lock
    let _db2 = DB::open_with(t.path(), opts()).unwrap();
    assert_eq!(
        std::fs::metadata(t.path()).unwrap().len(),
        (4096 * 4) as u64
    );
}

#[test]
fn open_rejects_invalid_file_without_mutation() {
    let t = common::TempDb::new();
    let garbage = b"this is not a bolt database";
    std::fs::write(t.path(), garbage).unwrap();
    let r = DB::open_with(t.path(), opts());
    assert!(matches!(r, Err(Error::Invalid)));
    // file unchanged
    assert_eq!(std::fs::read(t.path()).unwrap(), garbage);
}

#[test]
fn open_rejects_wrong_magic() {
    let t = common::TempDb::new();
    let mut buf = vec![0u8; 4096 * 4];
    buf[16..20].copy_from_slice(&0xDEADBEEFu32.to_le_bytes());
    std::fs::write(t.path(), &buf).unwrap();
    let r = DB::open_with(t.path(), opts());
    assert!(matches!(r, Err(Error::Invalid)));
}

fn fixture(name: &str) -> std::path::PathBuf {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/bbolt/v1.4.0")
        .join(name);
    assert!(
        path.is_file(),
        "missing pinned bbolt fixture {}; run tests/fixtures/bbolt/v1.4.0/generate.sh",
        path.display()
    );
    path
}

#[test]
fn reads_go_flat_fixture() {
    let p = fixture("flat.db");
    let db = DB::open(&p).unwrap();
    db.view(|tx| {
        let users = tx.bucket(b"users").unwrap();
        assert_eq!(users.get(b"alice"), Some(b"1".as_slice()));
        assert_eq!(users.get(b"bob"), Some(b"2".as_slice()));
        assert_eq!(
            tx.bucket(b"nums").unwrap().get(b"n1"),
            Some(b"100".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn reads_go_nested_fixture() {
    let p = fixture("nested.db");
    let db = DB::open(&p).unwrap();
    db.view(|tx| {
        let root = tx.bucket(b"root").unwrap();
        assert_eq!(root.sequence().unwrap(), 7);
        assert_eq!(
            root.bucket(b"child").unwrap().get(b"ck"),
            Some(b"cv".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn reads_go_large_fixture() {
    let p = fixture("large.db");
    let db = DB::open(&p).unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"big").unwrap();
        assert_eq!(b.get(b"key000500"), Some(b"value000500".as_slice()));
        let c = b.cursor();
        let mut count = 0;
        let mut e = c.first();
        while e.is_some() {
            count += 1;
            e = c.next();
        }
        assert_eq!(count, 1000);
        Ok(())
    })
    .unwrap();
}

#[test]
fn rust_write_reopen_roundtrip() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"rt")?;
            for i in 0..200u32 {
                b.put(format!("k{i:04}").as_bytes(), format!("v{i}").as_bytes())?;
            }
            b.set_sequence(42)?;
            Ok(())
        })
        .unwrap();
    }
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"rt").unwrap();
        assert_eq!(b.sequence().unwrap(), 42);
        for i in 0..200u32 {
            assert_eq!(
                b.get(format!("k{i:04}").as_bytes()),
                Some(format!("v{i}").as_bytes())
            );
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn deleted_space_is_reused() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"d")?;
        for i in 0..100u32 {
            b.put(format!("k{i:03}").as_bytes(), b"v")?;
        }
        Ok(())
    })
    .unwrap();
    let size_after_insert = std::fs::metadata(t.path()).unwrap().len();
    // delete all then re-insert; freelist should reuse space
    db.update(|tx| {
        let b = tx.bucket(b"d").unwrap();
        for i in 0..100u32 {
            b.delete(format!("k{i:03}").as_bytes())?;
        }
        Ok(())
    })
    .unwrap();
    db.update(|tx| {
        let b = tx.bucket(b"d").unwrap();
        for i in 0..100u32 {
            b.put(format!("k{i:03}").as_bytes(), b"v")?;
        }
        Ok(())
    })
    .unwrap();
    let size_after_reuse = std::fs::metadata(t.path()).unwrap().len();
    assert!(
        size_after_reuse <= size_after_insert * 2,
        "space should be reused: {size_after_insert} -> {size_after_reuse}"
    );
    db.view(|tx| {
        assert_eq!(tx.bucket(b"d").unwrap().get(b"k050"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

const PAGE_SIZE: usize = 4096;
const META_BODY_OFFSET: usize = 16;
const META_TXID_OFFSET: usize = 48;

fn meta_txid(buf: &[u8], slot: usize) -> u64 {
    let offset = slot * PAGE_SIZE + META_BODY_OFFSET + META_TXID_OFFSET;
    u64::from_le_bytes(buf[offset..offset + 8].try_into().unwrap())
}

fn meta_page_id(buf: &[u8], slot: usize) -> u64 {
    u64::from_le_bytes(
        buf[slot * PAGE_SIZE..slot * PAGE_SIZE + 8]
            .try_into()
            .unwrap(),
    )
}

#[test]
fn meta_slots_follow_commit_parity() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let mut previous_txid = 1u64;
    for round in 0..3 {
        db.update(|tx| {
            tx.create_bucket_if_not_exists(b"parity")?
                .put(format!("k{round}").as_bytes(), b"v")?;
            Ok(())
        })
        .unwrap();
        let buf = std::fs::read(t.path()).unwrap();
        let txids = [meta_txid(&buf, 0), meta_txid(&buf, 1)];
        for (slot, txid) in txids.iter().enumerate() {
            assert_eq!(
                txid % 2,
                meta_page_id(&buf, slot),
                "slot {slot} page id must encode txid parity"
            );
        }
        let newest = *txids.iter().max().unwrap();
        assert_eq!(newest, previous_txid + 1);
        assert_eq!(
            newest % 2,
            meta_page_id(&buf, newest as usize % 2),
            "newest txid must live in its parity slot"
        );
        previous_txid = newest;
    }
}

#[test]
fn freelist_type_switch_preserves_data() {
    let t = common::TempDb::new();
    let array = opts().freelist_type(FreelistType::Array);
    {
        let db = DB::open_with(t.path(), array.clone()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"switch")?.put(b"a", b"1")?;
            Ok(())
        })
        .unwrap();
    }
    {
        let hashmap = opts().freelist_type(FreelistType::HashMap);
        let db = DB::open_with(t.path(), hashmap).unwrap();
        db.view(|tx| {
            assert_eq!(
                tx.bucket(b"switch").unwrap().get(b"a"),
                Some(b"1".as_slice())
            );
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            tx.bucket(b"switch").unwrap().put(b"b", b"2")?;
            Ok(())
        })
        .unwrap();
    }
    let db = DB::open_with(t.path(), array).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"switch").unwrap();
        assert_eq!(bucket.get(b"a"), Some(b"1".as_slice()));
        assert_eq!(bucket.get(b"b"), Some(b"2".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn nested_bucket_transitions_between_inline_and_page() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let parent = tx.create_bucket(b"parent")?;
        let child = parent.create_bucket(b"child")?;
        child.put(b"seed", b"v")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let child = tx.bucket(b"parent").unwrap().bucket(b"child").unwrap();
        assert_eq!(child.stats().inline_bucket_n, 1);
        Ok(())
    })
    .unwrap();

    db.update(|tx| {
        let child = tx.bucket(b"parent").unwrap().bucket(b"child").unwrap();
        for i in 0..100u32 {
            child.put(format!("k{i:03}").as_bytes(), &[b'x'; 64])?;
        }
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let stats = tx
            .bucket(b"parent")
            .unwrap()
            .bucket(b"child")
            .unwrap()
            .stats();
        assert_eq!(stats.inline_bucket_n, 0);
        assert!(stats.leaf_page_n > 0);
        Ok(())
    })
    .unwrap();

    db.update(|tx| {
        let child = tx.bucket(b"parent").unwrap().bucket(b"child").unwrap();
        for i in 0..100u32 {
            child.delete(format!("k{i:03}").as_bytes())?;
        }
        Ok(())
    })
    .unwrap();
    drop(db);
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        let child = tx.bucket(b"parent").unwrap().bucket(b"child").unwrap();
        assert_eq!(child.get(b"seed"), Some(b"v".as_slice()));
        assert_eq!(child.stats().inline_bucket_n, 1);
        Ok(())
    })
    .unwrap();
}

#[test]
fn multi_page_overflow_span_is_contiguous_on_disk() {
    let t = common::TempDb::new();
    let large = vec![b'z'; PAGE_SIZE * 3 + 100];
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"overflow")?.put(b"large", &large)?;
            Ok(())
        })
        .unwrap();
    }

    let buf = std::fs::read(t.path()).unwrap();
    let pages = buf.len() / PAGE_SIZE;
    let mut found = false;
    for page in 0..pages {
        let offset = page * PAGE_SIZE;
        let flags = u16::from_le_bytes(buf[offset + 8..offset + 10].try_into().unwrap());
        let overflow = u32::from_le_bytes(buf[offset + 12..offset + 16].try_into().unwrap());
        if flags == 0x02 && overflow >= 2 {
            let id = u64::from_le_bytes(buf[offset..offset + 8].try_into().unwrap());
            assert!(
                id + u64::from(overflow) < pages as u64,
                "overflow span must stay inside the file"
            );
            found = true;
        }
    }
    assert!(
        found,
        "large value must produce a multi-page leaf overflow span"
    );

    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"overflow").unwrap().get(b"large"),
            Some(large.as_slice())
        );
        Ok(())
    })
    .unwrap();
}
