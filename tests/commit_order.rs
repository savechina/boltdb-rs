use boltdb::{DB, Error, Options};
use std::process::Command;

const PAGE_SIZE: usize = 1024;

fn read_trace(path: &std::path::Path) -> Vec<(String, u64, u64)> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((
                parts.next()?.to_string(),
                parts.next()?.parse().ok()?,
                parts.next()?.parse().ok()?,
            ))
        })
        .collect()
}

fn seed(db: &DB) {
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for index in 0..20u32 {
            b.put(format!("k{index:02}").as_bytes(), &[index as u8; 80][..])?;
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn commit_order_child() {
    let Ok(db_path) = std::env::var("BOLTDB_COMMIT_ORDER_DB") else {
        return;
    };
    let mode = std::env::var("BOLTDB_COMMIT_ORDER_MODE").unwrap_or_default();
    let options = Options::default().page_size(PAGE_SIZE);
    let options = match std::env::var("BOLTDB_ORDER_BACKEND").as_deref() {
        Ok("hashmap") => options.freelist_type(boltdb::FreelistType::HashMap),
        Ok("array") => options.freelist_type(boltdb::FreelistType::Array),
        _ => options,
    };
    let db = DB::open_with(&db_path, options).unwrap();
    let result = db.update(|tx| {
        tx.bucket(b"b").unwrap().put(b"k05", &[77u8; 80][..])?;
        Ok(())
    });
    if mode == "sync_failure" {
        assert!(matches!(result, Err(Error::Io(_))));
    } else {
        result.unwrap();
    }
}

fn spawn_child(db_path: &std::path::Path, mode: &str, extra: &[(&str, &str)]) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "commit_order_child", "--nocapture"])
        .env("BOLTDB_COMMIT_ORDER_DB", db_path)
        .env("BOLTDB_COMMIT_ORDER_MODE", mode);
    for (key, value) in extra {
        command.env(key, value);
    }
    let status = command.status().unwrap();
    assert!(status.success(), "commit_order_child mode {mode} failed");
}

#[test]
fn non_growing_commit_syncs_data_before_meta() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("order.db");
    let trace_path = dir.path().join("io.trace");
    {
        let db = DB::open_with(&db_path, Options::default().page_size(PAGE_SIZE)).unwrap();
        seed(&db);
    }
    let len_before = std::fs::metadata(&db_path).unwrap().len();
    spawn_child(
        &db_path,
        "trace",
        &[("BOLTDB_TEST_IO_TRACE", trace_path.to_str().unwrap())],
    );
    assert_eq!(std::fs::metadata(&db_path).unwrap().len(), len_before);
    let trace = read_trace(&trace_path);
    assert!(!trace.is_empty(), "trace must record commit I/O");
    let meta_index = trace
        .iter()
        .position(|(kind, offset, _)| kind == "write" && *offset < 2 * PAGE_SIZE as u64)
        .expect("commit records a meta write");
    let last_data_before_meta = trace[..meta_index]
        .iter()
        .rposition(|(kind, offset, _)| kind == "write" && *offset >= 2 * PAGE_SIZE as u64)
        .expect("commit records data writes before meta");
    let data_sync = trace[last_data_before_meta + 1..meta_index]
        .iter()
        .any(|(kind, _, _)| kind == "sync");
    assert!(
        data_sync,
        "data pages/freelist must be synced before the meta write: {trace:?}"
    );
    assert!(
        trace[meta_index + 1..]
            .iter()
            .any(|(kind, _, _)| kind == "sync"),
        "the meta write must be followed by a sync: {trace:?}"
    );
}

#[test]
fn data_sync_failure_keeps_previous_state() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("sync_failure.db");
    for backend in [boltdb::FreelistType::Array, boltdb::FreelistType::HashMap] {
        let options = || {
            Options::default()
                .page_size(PAGE_SIZE)
                .freelist_type(backend)
        };
        let db = DB::open_with(&db_path, options()).unwrap();
        seed(&db);
        let id = db.begin().unwrap().id();
        db.close().unwrap();
        spawn_child(
            &db_path,
            "sync_failure",
            &[
                ("BOLTDB_TEST_IO_FAILURE", "fsync"),
                (
                    "BOLTDB_ORDER_BACKEND",
                    if backend == boltdb::FreelistType::Array {
                        "array"
                    } else {
                        "hashmap"
                    },
                ),
            ],
        );
        for _ in 0..2 {
            let db = DB::open_with(&db_path, options()).unwrap();
            db.view(|tx| {
                assert_eq!(tx.id(), id);
                assert!(tx.check(Default::default()).is_empty());
                let bucket = tx.bucket(b"b").unwrap();
                for i in 0..20u32 {
                    assert_eq!(
                        bucket.get(format!("k{i:02}").as_bytes()),
                        Some(&[i as u8; 80][..])
                    );
                }
                Ok(())
            })
            .unwrap();
            db.close().unwrap();
        }
        std::fs::remove_file(&db_path).unwrap();
    }
}
