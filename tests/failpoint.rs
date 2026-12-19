use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use boltdb::{DB, Error, Options};

mod common;

const PAGE_SIZE: usize = 4096;
const CHILD_DB: &str = "BOLTDB_FAILPOINT_DB";

fn opts() -> Options {
    Options::default().page_size(PAGE_SIZE)
}

fn run_child(test: &str, path: &Path, env: &[(&str, &str)]) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", test, "--nocapture"])
        .env(CHILD_DB, path);
    for (key, value) in env {
        command.env(key, value);
    }
    let status = command.status().unwrap();
    assert!(status.success(), "child {test} failed");
}

fn seed(path: &Path) {
    let db = DB::open_with(path, opts()).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"data")?;
        for index in 0..10 {
            bucket.put(format!("k{index}").as_bytes(), b"seed")?;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
}

fn verify_seed(path: &Path) {
    let db = DB::open_with(path, opts()).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
        for index in 0..10 {
            let key = format!("k{index}");
            assert_eq!(bucket.get(key.as_bytes()), Some(b"seed".as_slice()));
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
}

fn grow_update(db: &DB) -> boltdb::Result<()> {
    db.update(|tx| {
        let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
        for index in 0..2000 {
            let key = format!("large-{index:04}");
            bucket.put(key.as_bytes(), &[7u8; 100])?;
        }
        Ok(())
    })
}

#[test]
fn map_fail() {
    let t = common::TempDb::new();
    run_child(
        "failpoint_map_fail_child",
        &t.path(),
        &[("BOLTDB_TEST_MAPPING_FAILURE", "open")],
    );
}

#[test]
fn failpoint_map_fail_child() {
    let Ok(path) = std::env::var(CHILD_DB) else {
        return;
    };
    let result = DB::open_with(path, opts());
    assert!(matches!(result, Err(Error::Io(_))));
}

#[test]
fn unmap_fail_db_close() {
    let t = common::TempDb::new();
    run_child(
        "failpoint_unmap_fail_child",
        &t.path(),
        &[("BOLTDB_TEST_IO_FAILURE", "unmap")],
    );
    let db = DB::open_with(t.path(), opts().timeout(Duration::from_millis(500))).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
        assert_eq!(bucket.get(b"k0"), Some(b"seed".as_slice()));
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
}

#[test]
fn failpoint_unmap_fail_child() {
    let Ok(path) = std::env::var(CHILD_DB) else {
        return;
    };
    let db = DB::open_with(path, opts()).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"data")?;
        for index in 0..10 {
            bucket.put(format!("k{index}").as_bytes(), b"seed")?;
        }
        Ok(())
    })
    .unwrap();
    let error = db.close().unwrap_err();
    assert!(matches!(error, Error::Io(_)));
}

#[cfg(unix)]
#[test]
fn mlock_fail() {
    let t = common::TempDb::new();
    run_child(
        "failpoint_mlock_open_child",
        &t.path(),
        &[("BOLTDB_TEST_MLOCK_FAILURE", "open")],
    );
    let db = DB::open_with(t.path(), opts().mlock(true)).unwrap();
    db.close().unwrap();
}

#[cfg(unix)]
#[test]
fn failpoint_mlock_open_child() {
    let Ok(path) = std::env::var(CHILD_DB) else {
        return;
    };
    let result = DB::open_with(path, opts().mlock(true));
    assert!(matches!(result, Err(Error::Io(_))));
}

#[cfg(unix)]
#[test]
fn mlock_fail_when_remap() {
    let t = common::TempDb::new();
    seed(&t.path());
    run_child(
        "failpoint_mlock_remap_child",
        &t.path(),
        &[("BOLTDB_TEST_MLOCK_FAILURE", "remap")],
    );
    verify_seed(&t.path());
    let db = DB::open_with(t.path(), opts()).unwrap();
    grow_update(&db).unwrap();
    db.close().unwrap();
    common::go_check(&t.path());
}

#[cfg(unix)]
#[test]
fn failpoint_mlock_remap_child() {
    let Ok(path) = std::env::var(CHILD_DB) else {
        return;
    };
    let db = DB::open_with(path, opts().mlock(true)).unwrap();
    let result = grow_update(&db);
    assert!(matches!(result, Err(Error::Io(_))));
}

#[test]
fn resize_file_fail() {
    let t = common::TempDb::new();
    seed(&t.path());
    run_child(
        "failpoint_resize_child",
        &t.path(),
        &[("BOLTDB_TEST_IO_FAILURE", "resize")],
    );
    verify_seed(&t.path());
    let db = DB::open_with(t.path(), opts()).unwrap();
    grow_update(&db).unwrap();
    db.close().unwrap();
    common::go_check(&t.path());
}

#[test]
fn failpoint_resize_child() {
    let Ok(path) = std::env::var(CHILD_DB) else {
        return;
    };
    let db = DB::open_with(path, opts()).unwrap();
    let result = grow_update(&db);
    assert!(matches!(result, Err(Error::Io(_))));
}

#[test]
fn lack_of_disk_space() {
    let t = common::TempDb::new();
    seed(&t.path());
    run_child(
        "failpoint_enospc_child",
        &t.path(),
        &[("BOLTDB_TEST_IO_FAILURE", "enospc")],
    );
    common::go_check(&t.path());
    verify_seed(&t.path());
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
        bucket.put(b"after-enospc", b"ok")?;
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    common::go_check(&t.path());
}

#[test]
fn failpoint_enospc_child() {
    let Ok(path) = std::env::var(CHILD_DB) else {
        return;
    };
    let db = DB::open_with(path, opts()).unwrap();
    let result = db.update(|tx| {
        let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
        bucket.put(b"new", b"value")?;
        Ok(())
    });
    match result {
        Err(Error::Io(error)) => {
            assert_eq!(error.kind(), ErrorKind::StorageFull);
        }
        other => panic!("expected StorageFull, got {other:?}"),
    }
}

#[test]
fn issue72() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"issue72")?;
        Ok(())
    })
    .unwrap();
    db.update(|tx| {
        let bucket = tx.bucket(b"issue72").ok_or(Error::BucketNotFound)?;
        for id in [1u32, 2, 3, 4, 10, 11, 12] {
            bucket.put(&id.to_be_bytes(), &[0u8; 1000])?;
        }
        Ok(())
    })
    .unwrap();
    db.update(|tx| {
        let bucket = tx.bucket(b"issue72").ok_or(Error::BucketNotFound)?;
        bucket.put(&13u32.to_be_bytes(), &[0u8; 100])?;
        Ok(())
    })
    .unwrap();
    db.update(|tx| {
        let bucket = tx.bucket(b"issue72").ok_or(Error::BucketNotFound)?;
        for id in [100u32, 101, 102, 103, 104, 105] {
            bucket.put(&id.to_be_bytes(), &[0u8; 100])?;
        }
        Ok(())
    })
    .unwrap();
    db.update(|tx| {
        let bucket = tx.bucket(b"issue72").ok_or(Error::BucketNotFound)?;
        for id in [101u32, 102, 103, 104, 105] {
            bucket.put(&id.to_be_bytes(), &[0u8; 1000])?;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    common::go_check(&t.path());
}
