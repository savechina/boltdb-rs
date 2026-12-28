//! Platform and file-lifecycle failure parity (T113 / FR-002 / FR-003 /
//! FR-014 / FR-015 / FR-019). External dmflakey/power-cut devices and failpoint
//! binaries are represented by deterministic open/rejection/close-resource
//! checks; device-specific power loss remains excluded by the foundation scope.
mod common;

use boltdb::{DB, Error, Options};
use std::thread;

fn opts() -> Options {
    Options::default().page_size(4096)
}

fn seed(path: impl AsRef<std::path::Path>) -> DB {
    let db = DB::open_with(path, opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"platform")?.put(b"stable", b"value")?;
        Ok(())
    })
    .unwrap();
    db
}

#[test]
fn null_device_open_mapping_fails_without_database_handle() {
    let result = DB::open_with("/dev/null", opts());
    let error = match result {
        Err(error) => error,
        Ok(_) => panic!("character-device mapping must fail"),
    };
    assert!(
        matches!(error, Error::Io(_)),
        "expected actionable Io error, got {error:?}"
    );
}

#[test]
fn concurrent_open_attempts_serialize_or_fail_without_corruption() {
    let temp = common::TempDb::new();
    {
        let _db = seed(temp.path());
        let path = temp.path();
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let path = path.clone();
                thread::spawn(move || {
                    let result =
                        DB::open_with(&path, opts().timeout(std::time::Duration::from_millis(20)));
                    match result {
                        Ok(db) => {
                            db.view(|tx| {
                                assert_eq!(
                                    tx.bucket(b"platform").unwrap().get(b"stable"),
                                    Some(b"value".as_slice())
                                );
                                Ok(())
                            })
                            .unwrap();
                            true
                        }
                        Err(Error::Timeout) => false,
                        Err(error) => panic!("unexpected concurrent-open error: {error:?}"),
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
    }
    let db = DB::open_with(temp.path(), opts()).unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"platform").unwrap().get(b"stable"),
            Some(b"value".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn metadata_corruption_is_rejected_and_preserves_file() {
    let temp = common::TempDb::new();
    {
        let _db = seed(temp.path());
    }
    let mut bytes = std::fs::read(temp.path()).unwrap();
    // Invalidate checksums on both metadata generations. A single corrupt copy
    // must recover; only two invalid copies reject the database.
    bytes[16 + 56..16 + 64].iter_mut().for_each(|b| *b ^= 0xff);
    bytes[4096 + 16 + 56..4096 + 16 + 64]
        .iter_mut()
        .for_each(|b| *b ^= 0xff);
    std::fs::write(temp.path(), bytes).unwrap();
    let before = std::fs::read(temp.path()).unwrap();
    let result = DB::open_with(temp.path(), opts());
    assert!(
        matches!(result, Err(Error::Checksum)),
        "expected Checksum, got unexpected result"
    );
    assert_eq!(std::fs::read(temp.path()).unwrap(), before);
}

#[test]
fn dual_meta_version_and_checksum_errors_are_reference_exact() {
    let version_temp = common::TempDb::new();
    {
        let _db = seed(version_temp.path());
    }

    // Version errors are retained rather than collapsed into Invalid.
    let mut bytes = std::fs::read(version_temp.path()).unwrap();
    bytes[16 + 4..16 + 8].copy_from_slice(&(u32::MAX - 1).to_le_bytes());
    bytes[4096 + 16 + 4..4096 + 16 + 8].copy_from_slice(&(u32::MAX - 1).to_le_bytes());
    std::fs::write(version_temp.path(), bytes).unwrap();
    let result = DB::open_with(version_temp.path(), opts());
    assert!(
        matches!(result, Err(Error::VersionMismatch)),
        "expected VersionMismatch from two bad versions"
    );

    let checksum_temp = common::TempDb::new();
    {
        let _db = seed(checksum_temp.path());
    }
    let mut bytes = std::fs::read(checksum_temp.path()).unwrap();
    bytes[16 + 56..16 + 64].iter_mut().for_each(|b| *b ^= 0xff);
    bytes[4096 + 16 + 56..4096 + 16 + 64]
        .iter_mut()
        .for_each(|b| *b ^= 0xff);
    std::fs::write(checksum_temp.path(), bytes).unwrap();
    let result = DB::open_with(checksum_temp.path(), opts());
    assert!(
        matches!(result, Err(Error::Checksum)),
        "expected Checksum from two bad checksums"
    );
}

#[test]
fn file_too_small_is_rejected_without_panic() {
    let temp = common::TempDb::new();
    std::fs::write(temp.path(), [0_u8; 64]).unwrap();
    let before = std::fs::read(temp.path()).unwrap();
    let result = DB::open_with(temp.path(), opts());
    assert!(
        matches!(result, Err(Error::Invalid)),
        "got unexpected result"
    );
    assert_eq!(
        std::fs::read(temp.path()).unwrap().len(),
        before.len(),
        "open may not expand a malformed file"
    );
}

#[test]
fn open_mapping_construction_failure_is_actionable_io() {
    let t = tempfile::tempdir().unwrap();
    let result = DB::open_with(
        t.path().join("mapping-a-directory"),
        Options::default().read_only(true),
    );
    assert!(matches!(result, Err(Error::Io(_))));
}

#[test]
fn meta_initialization_io_failure_preserves_parent_and_reports_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing/meta.db");
    let result = DB::open_with(&path, opts());
    assert!(
        matches!(&result, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound),
        "expected meta-init path failure"
    );
    assert!(!dir.path().join("missing").exists());
}

#[test]
fn close_unmaps_and_post_close_handles_fail_without_panics() {
    let temp = common::TempDb::new();
    let db = seed(temp.path());
    let live_clone = db.clone();

    // Explicit close consumes only one handle; another clone proves shared
    // state is closed, while ownership prevents post-close tx/cursor use.
    db.close().unwrap();
    assert!(!live_clone.is_open());
    assert!(matches!(live_clone.sync(), Err(Error::DatabaseNotOpen)));

    // Reopening proves the file lock and mapping were released safely.
    let reopened = DB::open_with(temp.path(), opts()).unwrap();
    reopened
        .view(|tx| {
            assert_eq!(
                tx.bucket(b"platform").unwrap().get(b"stable"),
                Some(b"value".as_slice())
            );
            Ok(())
        })
        .unwrap();
}

#[test]
fn mlock_growth_and_remap_remain_resource_safe() {
    let temp = common::TempDb::new();
    let db = DB::open_with(temp.path(), opts().mlock(true).initial_mmap_size(32 * 1024)).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"grow")?;
        for key in 0..2_000_u32 {
            bucket.put(format!("{key:05}").as_bytes(), vec![b'x'; 96].as_slice())?;
        }
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"grow").unwrap();
        assert_eq!(bucket.get(b"01999"), Some(&[b'x'; 96][..]));
        Ok(())
    })
    .unwrap();
}

#[test]
fn concurrent_blocking_opens_all_succeed() {
    let temp = common::TempDb::new();
    let path = temp.path();
    const INSTANCES: usize = 30;
    const ITERATIONS: usize = 10;

    for _ in 0..ITERATIONS {
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(INSTANCES));
        let mut handles = Vec::new();
        for _ in 0..INSTANCES {
            let path = path.clone();
            let barrier = barrier.clone();
            handles.push(thread::spawn(move || {
                barrier.wait();
                let db = DB::open_with(&path, opts()).expect("blocking open must succeed");
                db.close().expect("close must succeed");
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
    }

    let db = DB::open_with(&path, opts()).unwrap();
    assert!(db.is_open());
    db.close().unwrap();
}

#[test]
fn open_big_page_scales_file_size() {
    let temp = common::TempDb::new();
    let path2 = temp.dir().join("page-2x.db");
    let path4 = temp.dir().join("page-4x.db");

    {
        let db = DB::open_with(&path2, opts().page_size(8192)).unwrap();
        db.close().unwrap();
    }
    {
        let db = DB::open_with(&path4, opts().page_size(16384)).unwrap();
        db.close().unwrap();
    }

    let size2 = std::fs::metadata(&path2).unwrap().len();
    let size4 = std::fs::metadata(&path4).unwrap().len();
    assert!(
        size2 < size4,
        "larger page size must create a larger file: {size2} !< {size4}"
    );
}

#[test]
fn open_existing_large_file_reuses_space_without_growth() {
    let temp = common::TempDb::new();
    let page_size = 4096u64;
    {
        let db = DB::open_with(temp.path(), opts()).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"data")?;
            for index in 0..5_000u32 {
                b.put(
                    format!("{index:05}").as_bytes(),
                    vec![b'x'; 1_000].as_slice(),
                )?;
            }
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
    }
    let before = std::fs::metadata(temp.path()).unwrap().len();
    assert!(
        before > 4 * 1024 * 1024,
        "test data must exceed the 4 MiB minimum: {before}"
    );

    {
        let db = DB::open_with(temp.path(), opts()).unwrap();
        db.update(|tx| {
            tx.bucket(b"data").unwrap().put(b"small", b"value")?;
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
    }
    let after = std::fs::metadata(temp.path()).unwrap().len();
    assert!(
        after <= before + 5 * page_size,
        "reopening a large file grew it unnecessarily: {before} -> {after}"
    );
}

#[test]
fn recover_large_pages_from_alternate_meta_without_creation_options() {
    let temp = common::TempDb::new();
    let page = 128 * 1024;
    let db = DB::open_with(temp.path(), opts().page_size(page)).unwrap();
    db.update(|tx| tx.create_bucket(b"live")?.put(b"k", b"value"))
        .unwrap();
    db.update(|tx| tx.bucket(b"live").unwrap().put(b"k", b"latest"))
        .unwrap();
    db.close().unwrap();
    let mut bytes = std::fs::read(temp.path()).unwrap();
    bytes[16 + 56] ^= 1;
    std::fs::write(temp.path(), &bytes).unwrap();
    let db = DB::open_with(temp.path(), Options::default().read_only(true)).unwrap();
    assert_eq!(db.info().page_size, page);
    db.view(|tx| {
        assert_eq!(tx.bucket(b"live").unwrap().get(b"k").unwrap(), b"latest");
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    assert_eq!(std::fs::read(temp.path()).unwrap(), bytes);
}
