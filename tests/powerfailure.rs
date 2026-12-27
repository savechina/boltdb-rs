use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use boltdb::{CheckOptions, DB, Error, Options};

mod common;

use common::powerfailure::{drop_writes, error_writes, short_writes, with_faulty_file};

const PAGE_SIZE: usize = 4096;
const CHILD_DB: &str = "BOLTDB_POWERFAIL_DB";

fn opts() -> Options {
    Options::default().page_size(PAGE_SIZE)
}

fn run_child(test: &str, path: &Path, env: &[(&str, String)]) {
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
            bucket.put(format!("base-{index}").as_bytes(), b"base")?;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
}

fn verify_base(path: &Path) {
    let db = DB::open_with(path, opts()).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
        for index in 0..10 {
            let key = format!("base-{index}");
            assert_eq!(bucket.get(key.as_bytes()), Some(b"base".as_slice()));
        }
        Ok(())
    })
    .unwrap();
    assert_clean(&db);
    db.close().unwrap();
}

fn assert_clean(db: &DB) {
    db.view(|tx| {
        let errors = tx.check(CheckOptions::default());
        assert!(errors.is_empty(), "check errors: {errors:?}");
        Ok(())
    })
    .unwrap();
}

fn assert_one_committed_generation(path: &Path) {
    let db = DB::open_with(path, opts()).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
        for index in 0..10 {
            let key = format!("base-{index}");
            assert_eq!(bucket.get(key.as_bytes()), Some(b"base".as_slice()));
        }
        let mut present = 0;
        for index in 0..20 {
            if let Some(value) = bucket.get(format!("new-{index}").as_bytes()) {
                assert_eq!(value, &[9u8; 100]);
                present += 1;
            }
        }
        assert!(
            matches!(present, 0 | 20),
            "partially durable generation: {present} keys"
        );
        Ok(())
    })
    .unwrap();
    assert_clean(&db);
    db.close().unwrap();
    common::go_check(path);
}

fn write_new_keys(db: &DB) -> boltdb::Result<()> {
    db.update(|tx| {
        let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
        for index in 0..20 {
            let key = format!("new-{index}");
            bucket.put(key.as_bytes(), &[9u8; 100])?;
        }
        Ok(())
    })
}

fn grow_attempt(db: &DB) -> boltdb::Result<()> {
    db.update(|tx| {
        let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
        for index in 0..500 {
            let key = format!("large-{index:03}");
            bucket.put(key.as_bytes(), &[5u8; 100])?;
        }
        Ok(())
    })
}

#[test]
#[should_panic(expected = "partially durable generation")]
fn missing_first_key_cannot_hide_a_partial_generation() {
    let t = common::TempDb::new();
    seed(&t.path());
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| tx.bucket(b"data").unwrap().put(b"new-1", &[9u8; 100]))
        .unwrap();
    db.close().unwrap();
    assert_one_committed_generation(&t.path());
}

#[test]
fn basic_reopens_after_faults() {
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, opts()).unwrap();
        db.update(|tx| {
            let bucket = tx.create_bucket(b"data")?;
            bucket.put(b"hello", b"world")?;
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
    }
    let db = DB::open_with(&path, opts()).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
        assert_eq!(bucket.get(b"hello"), Some(b"world".as_slice()));
        Ok(())
    })
    .unwrap();
    assert_clean(&db);
    db.close().unwrap();
    common::go_check(&path);
}

#[test]
fn drop_writes_schedule_preserves_committed_state() {
    for after_writes in [0usize, 1, 2, 3] {
        let t = common::TempDb::new();
        let source = t.dir().join("seed.db");
        seed(&source);
        let path = t.path();
        std::fs::copy(&source, &path).unwrap();
        let result = with_faulty_file(&path, drop_writes(after_writes), write_new_keys);
        assert!(result.is_ok(), "drop schedule {after_writes}: {result:?}");
        assert_one_committed_generation(&path);
    }
}

#[test]
fn short_writes_schedule_preserves_committed_state() {
    for (after_writes, bytes) in [(0usize, 1usize), (0, 7), (1, 16), (2, 128)] {
        let t = common::TempDb::new();
        let source = t.dir().join("seed.db");
        seed(&source);
        let path = t.path();
        std::fs::copy(&source, &path).unwrap();
        let result = with_faulty_file(&path, short_writes(after_writes, bytes), write_new_keys);
        assert!(
            result.is_ok(),
            "short schedule after={after_writes} bytes={bytes}: {result:?}"
        );
        assert_one_committed_generation(&path);
    }
}

#[test]
fn error_writes_schedule_preserves_committed_state() {
    let t = common::TempDb::new();
    seed(&t.path());
    let result = with_faulty_file(t.path(), error_writes(), write_new_keys);
    match result {
        Err(Error::Io(error)) => {
            if error.kind() != ErrorKind::Other {
                assert_eq!(error.kind(), ErrorKind::StorageFull);
            }
        }
        other => panic!("expected injected error, got {other:?}"),
    }
    verify_base(&t.path());
    common::go_check(&t.path());
}

#[test]
fn restart_from_power_failure_drop_writes() {
    let t = common::TempDb::new();
    let source = t.dir().join("source.db");
    let mut snapshots = Vec::new();
    {
        let db = DB::open_with(&source, opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"data")?;
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
        snapshots.push(std::fs::read(&source).unwrap());
        for generation in 0..6 {
            let db = DB::open_with(&source, opts()).unwrap();
            db.update(|tx| {
                let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
                let key = format!("gen-{generation}");
                bucket.put(key.as_bytes(), &[generation as u8; 64])?;
                Ok(())
            })
            .unwrap();
            db.close().unwrap();
            snapshots.push(std::fs::read(&source).unwrap());
        }
    }
    for (generation, snapshot) in snapshots.iter().enumerate() {
        let path = t.dir().join(format!("generation-{generation}.db"));
        std::fs::write(&path, snapshot).unwrap();
        let db = DB::open_with(&path, opts()).unwrap();
        db.view(|tx| {
            let bucket = tx.bucket(b"data").ok_or(Error::BucketNotFound)?;
            for g in 0..generation {
                let key = format!("gen-{g}");
                assert!(
                    bucket.get(key.as_bytes()).is_some(),
                    "generation {generation} lost committed {key}"
                );
            }
            Ok(())
        })
        .unwrap();
        assert_clean(&db);
        db.close().unwrap();
        common::go_check(&path);
    }
}

#[test]
fn restart_from_power_failure_error_writes() {
    for stage in ["write", "fsync", "resize", "enospc"] {
        let t = common::TempDb::new();
        seed(&t.path());
        run_child(
            "powerfailure_stage_child",
            &t.path(),
            &[("BOLTDB_TEST_IO_FAILURE", stage.to_string())],
        );
        verify_base(&t.path());
        common::go_check(&t.path());
    }
}

#[test]
fn powerfailure_stage_child() {
    let Ok(path) = std::env::var(CHILD_DB) else {
        return;
    };
    let db = DB::open_with(path, opts()).unwrap();
    let result = grow_attempt(&db);
    match result {
        Err(Error::Io(_)) => {}
        other => panic!("expected injected error, got {other:?}"),
    }
}

#[path = "reference/power.rs"]
mod power;

#[test]
fn ordinary_open_ignores_neighboring_fault_files() {
    for contents in ["drop 0", "unrelated"] {
        let t = common::TempDb::new();
        let path = t.path();
        let mut neighbor = path.as_os_str().to_owned();
        neighbor.push(".powerfail");
        std::fs::write(&neighbor, contents).unwrap();
        seed(&path);
        assert_eq!(std::fs::read_to_string(&neighbor).unwrap(), contents);
        let db = DB::open_with(&path, opts()).unwrap();
        db.view(|tx| {
            assert!(tx.bucket(b"data").is_some());
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
    }
}
