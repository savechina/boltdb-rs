//! US1 (T016): open/create/reopen and invalid-file rejection.
mod common;

use boltdb::{DB, Error, Options};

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
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/bbolt/v1.4.0")
        .join(name)
}

#[test]
fn reads_go_flat_fixture() {
    let p = fixture("flat.db");
    if !p.exists() {
        eprintln!("skip: fixture absent (run generate.sh)");
        return;
    }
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
    if !p.exists() {
        eprintln!("skip: fixture absent");
        return;
    }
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
    if !p.exists() {
        eprintln!("skip: fixture absent");
        return;
    }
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
