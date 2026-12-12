//! Compact parity suite for standard public-API edge/error behavior surfaced by
//! the pinned bbolt v1.4.0 `bucket`, `cursor`, `db`, `tx`, and `movebucket`
//! tests (T111 / FR-010 / FR-013 / FR-015 / FR-018 / FR-020).
//!
//! Rust ownership replaces some bbolt runtime checks: a managed closure receives
//! `&Tx`, while `commit`/`rollback` consume an owned `Tx`, so the compiler
//! prevents a managed transaction from being manually completed.
mod common;

use boltdb::{DB, Error, Options, Stats, Tx, TxStats};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn opts() -> Options {
    Options::default().page_size(4096)
}

fn open_seeded(path: impl AsRef<std::path::Path>) -> DB {
    let db = DB::open_with(path, opts()).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"parity")?;
        for key in 0..16_u32 {
            bucket.put(format!("{key:04}").as_bytes(), format!("v{key}").as_bytes())?;
        }
        Ok(())
    })
    .unwrap();
    db
}

#[test]
fn read_only_open_does_not_create_missing_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("absent.db");
    let result = DB::open_with(&path, opts().read_only(true));
    assert!(
        matches!(&result, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound),
        "expected missing-file Io error"
    );
    assert!(!path.exists(), "read-only open created a database");
}

#[test]
fn open_path_errors_are_actionable_without_partial_database() {
    let result = DB::open_with("", opts());
    assert!(
        matches!(&result, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound),
        "empty path must map to a missing-path Io error"
    );

    let dir = tempfile::tempdir().unwrap();
    let result = DB::open_with(dir.path().join("missing/root.db"), opts());
    assert!(
        matches!(&result, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound),
        "missing parent must map to Io error"
    );
    assert!(!dir.path().join("missing").exists());
}

#[test]
fn update_panic_rolls_back_and_releases_writer() {
    let temp = common::TempDb::new();
    let db = open_seeded(temp.path());

    let result = catch_unwind(AssertUnwindSafe(|| {
        db.update(|tx| {
            let bucket = tx.bucket(b"parity").unwrap();
            bucket.put(b"panic", b"must-not-commit")?;
            bucket.delete(b"0000")?;
            panic!("callback panic")
        })
    }));
    assert!(result.is_err(), "expected callback panic to propagate");

    // A subsequent writable transaction proves the writer lock was released and
    // that the panic path rolled back all staged changes.
    db.update(|tx| {
        let bucket = tx.bucket(b"parity").unwrap();
        assert_eq!(bucket.get(b"panic"), None);
        assert_eq!(bucket.get(b"0000"), Some(b"v0".as_slice()));
        bucket.put(b"after-panic", b"ok")?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn view_error_and_panic_propagate_without_commit() {
    let temp = common::TempDb::new();
    let db = open_seeded(temp.path());
    let before = db.stats().open_tx_n;

    let error = db.view(|_tx| Err(Error::Invalid)).unwrap_err();
    assert!(matches!(error, Error::Invalid));
    let panic = catch_unwind(AssertUnwindSafe(|| {
        db.view(|_tx| panic!("view panic")).unwrap();
    }));
    assert!(panic.is_err(), "expected view panic to propagate");
    assert_eq!(db.stats().open_tx_n, before, "read tx leaked after failure");

    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"parity").unwrap().get(b"0000"),
            Some(b"v0".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn for_each_errors_short_circuit_at_the_first_callback() {
    let temp = common::TempDb::new();
    let db = open_seeded(temp.path());

    db.view(|tx| {
        let calls = AtomicUsize::new(0);
        let result = tx.bucket(b"parity").unwrap().for_each(|_key, _value| {
            calls.fetch_add(1, Ordering::SeqCst);
            Err(Error::Invalid)
        });
        assert!(matches!(result, Err(Error::Invalid)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let calls = AtomicUsize::new(0);
        let result = tx.for_each(|_name, _value| {
            calls.fetch_add(1, Ordering::SeqCst);
            Err(Error::Invalid)
        });
        assert!(matches!(result, Err(Error::Invalid)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        Ok(())
    })
    .unwrap();
}

#[test]
fn sequence_errors_and_persistence_match_reference() {
    let temp = common::TempDb::new();
    let db = DB::open_with(temp.path(), opts()).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"seq")?;
        assert_eq!(bucket.sequence().unwrap(), 0);
        assert_eq!(bucket.next_sequence()?, 1);
        assert_eq!(bucket.next_sequence()?, 2);
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let bucket = tx.bucket(b"seq").unwrap();
        assert_eq!(bucket.sequence().unwrap(), 2);
        assert!(matches!(bucket.next_sequence(), Err(Error::TxNotWritable)));
        Ok(())
    })
    .unwrap();

    drop(db);
    let db = DB::open_with(temp.path(), opts()).unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"seq").unwrap().sequence().unwrap(), 2);
        Ok(())
    })
    .unwrap();
}

#[test]
fn copy_file_failure_preserves_source_database() {
    let temp = common::TempDb::new();
    let db = open_seeded(temp.path());
    let tx = db.begin_writable().unwrap();
    let result = tx.copy_file(temp.dir().join("missing-parent/source.db"));
    assert!(
        matches!(&result, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound),
        "copy-file I/O failure must preserve source"
    );
    drop(tx);
    assert!(!temp.dir().join("missing-parent").exists());

    db.view(|tx| {
        let bucket = tx.bucket(b"parity").unwrap();
        assert_eq!(bucket.get(b"0000"), Some(b"v0".as_slice()));
        assert_eq!(bucket.get(b"0015"), Some(b"v15".as_slice()));
        Ok(())
    })
    .unwrap();
}

/// Test-local writer that fails once its byte budget is exhausted (bbolt's
/// `failWriter` behind `TestTx_CopyFile_Error_Meta` / `_Normal`).
struct FailWriter {
    remaining: usize,
}

impl std::io::Write for FailWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.remaining.min(buf.len());
        self.remaining -= n;
        if self.remaining == 0 {
            // `Error::other` is `Error::new(ErrorKind::Other, …)`, as clippy requires.
            Err(std::io::Error::other("injected write failure"))
        } else {
            Ok(n)
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn write_to_propagates_meta_writer_error() {
    let temp = common::TempDb::new();
    let db = open_seeded(temp.path());

    let result = db.view(|tx| tx.write_to(FailWriter { remaining: 0 }));
    assert!(
        matches!(&result, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::Other
            && e.to_string().contains("injected write failure")),
        "expected injected meta-page write failure, got {result:?}"
    );
}

#[test]
fn write_to_propagates_data_writer_error() {
    let temp = common::TempDb::new();
    let db = open_seeded(temp.path());

    let result = db.view(|tx| {
        // Budget covers both meta pages (2 * 4096) plus one byte, so the
        // injected error can only fire while writing the data segment.
        assert!(
            tx.size() > 2 * 4096 + 1,
            "seeded database must have a data segment beyond both meta pages"
        );
        tx.write_to(FailWriter {
            remaining: 2 * 4096 + 1,
        })
    });
    assert!(
        matches!(&result, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::Other
            && e.to_string().contains("injected write failure")),
        "expected injected data-page write failure, got {result:?}"
    );
}

#[test]
fn stats_difference_matches_component_wise_reference_semantics() {
    let base = Stats {
        free_page_n: 12,
        pending_page_n: 4,
        tx_n: 7,
        open_tx_n: 2,
        ..Stats::default()
    };
    let next = Stats {
        free_page_n: 10,
        pending_page_n: 7,
        tx_n: 9,
        open_tx_n: 3,
        ..Stats::default()
    };

    let delta = next.difference(&base);
    // bbolt Stats.Sub copies free-list gauges from `self`; only transaction
    // counters subtract. `OpenTxN` is intentionally not a delta.
    assert_eq!(delta.free_page_n, 10);
    assert_eq!(delta.pending_page_n, 7);
    assert_eq!(delta.tx_n, 2);
    assert_eq!(delta.open_tx_n, 3);

    let tx_base = TxStats {
        page_count: 8,
        ..Default::default()
    };
    let tx_next = TxStats {
        page_count: 3,
        ..Default::default()
    };
    assert_eq!(tx_next.difference(&tx_base).page_count, -5);
}

#[test]
fn cursor_boundaries_and_reverse_traversal_cover_empty_and_multipage() {
    let temp = common::TempDb::new();
    let db = DB::open_with(temp.path(), opts()).unwrap();

    db.update(|tx| {
        let empty = tx.create_bucket(b"empty")?;
        let cursor = empty.cursor();
        assert!(cursor.first().is_none());
        assert!(cursor.last().is_none());
        assert!(cursor.next().is_none());
        assert!(cursor.prev().is_none());
        Ok(())
    })
    .unwrap();

    db.update(|tx| {
        let bucket = tx.create_bucket(b"large")?;
        for key in 0..500_u32 {
            bucket.put(
                format!("{key:05}").as_bytes(),
                format!("{key:05}").as_bytes(),
            )?;
        }
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let cursor = tx.bucket(b"large").unwrap().cursor();
        assert_eq!(cursor.first().unwrap().key(), b"00000");
        assert_eq!(cursor.last().unwrap().key(), b"00499");
        assert_eq!(cursor.seek(b"00250").unwrap().key(), b"00250");
        assert_eq!(cursor.seek(b"00250x").unwrap().key(), b"00251");
        assert!(cursor.seek(b"99999").is_none());

        let mut backward = Vec::new();
        let mut entry = cursor.last();
        while let Some(current) = entry {
            backward.push(current.key().to_vec());
            entry = cursor.prev();
        }
        let expected: Vec<_> = (0..500_u32)
            .rev()
            .map(|k| format!("{k:05}").into_bytes())
            .collect();
        assert_eq!(backward, expected);
        Ok(())
    })
    .unwrap();
}

#[test]
fn managed_closure_tx_handles_are_not_owned_after_callback() {
    let temp = common::TempDb::new();
    let db = open_seeded(temp.path());

    // This is the ownership-level replacement for bbolt's runtime
    // ErrTxManaged checks: managed closures receive only a shared `Tx`, while
    // completing methods consume an owned handle. The closure therefore cannot
    // commit or rollback, and the managed wrapper remains the sole finisher.
    let probe = |tx: &Tx<'_>| {
        let _shared_handle = tx;
        let _ = tx.bucket(b"parity").unwrap().get(b"0000");
        Ok(())
    };
    db.view(probe).unwrap();
    db.update(probe).unwrap();

    db.update(|tx| {
        tx.bucket(b"parity").unwrap().put(b"after-managed", b"ok")?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn on_commit_not_invoked_after_rollback() {
    let temp = common::TempDb::new();
    let db = open_seeded(temp.path());
    let committed = std::sync::Arc::new(AtomicUsize::new(0));

    {
        let tx = db.begin_writable().unwrap();
        let callback = committed.clone();
        tx.on_commit(move || {
            callback.fetch_add(1, Ordering::SeqCst);
        });
        tx.bucket(b"parity")
            .unwrap()
            .put(b"rollback", b"must-not-commit")
            .unwrap();
        tx.rollback().unwrap();
    }

    assert_eq!(committed.load(Ordering::SeqCst), 0);
    db.view(|tx| {
        let bucket = tx.bucket(b"parity").unwrap();
        assert_eq!(bucket.get(b"rollback"), None);
        assert_eq!(bucket.get(b"0000"), Some(b"v0".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn failed_write_child() {
    let Ok(path) = std::env::var("BOLTDB_FAILURE_CHILD_DB") else {
        return;
    };
    let db = DB::open_with(path, opts()).unwrap();
    let result = db.update(|tx| {
        tx.bucket(b"parity").unwrap().put(b"new", b"value")?;
        Ok(())
    });
    assert!(matches!(result, Err(Error::Io(_))));
    db.view(|tx| {
        let bucket = tx.bucket(b"parity").unwrap();
        assert_eq!(bucket.get(b"new"), None);
        assert_eq!(bucket.get(b"0000"), Some(b"v0".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn failed_write_preserves_committed_state_through_public_api() {
    let temp = common::TempDb::new();
    drop(open_seeded(temp.path()));

    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "failed_write_child", "--nocapture"])
        .env("BOLTDB_FAILURE_CHILD_DB", temp.path())
        .env("BOLTDB_TEST_IO_FAILURE", "write")
        .status()
        .unwrap();
    assert!(status.success());

    let db = DB::open_with(temp.path(), opts()).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"parity").unwrap();
        assert_eq!(bucket.get(b"new"), None);
        assert_eq!(bucket.get(b"0000"), Some(b"v0".as_slice()));
        Ok(())
    })
    .unwrap();
}
