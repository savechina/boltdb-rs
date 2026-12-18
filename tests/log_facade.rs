mod common;

use std::fmt::Arguments;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};

use boltdb::{DB, Logger, Options};

#[derive(Clone, Debug)]
struct CapturedRecord {
    target: String,
    level: log::Level,
    message: String,
}

struct CaptureLogger {
    records: Arc<Mutex<Vec<CapturedRecord>>>,
}

impl log::Log for CaptureLogger {
    fn enabled(&self, _metadata: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        self.records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(CapturedRecord {
                target: record.target().to_owned(),
                level: record.level(),
                message: record.args().to_string(),
            });
    }

    fn flush(&self) {}
}

static RECORDS: OnceLock<Arc<Mutex<Vec<CapturedRecord>>>> = OnceLock::new();
static TEST_LOCK: Mutex<()> = Mutex::new(());

fn install_capture() -> Arc<Mutex<Vec<CapturedRecord>>> {
    RECORDS
        .get_or_init(|| {
            let records = Arc::new(Mutex::new(Vec::new()));
            let logger = Box::new(CaptureLogger {
                records: records.clone(),
            });
            let _ = log::set_boxed_logger(logger);
            log::set_max_level(log::LevelFilter::Trace);
            records
        })
        .clone()
}

struct NoopLogger;

impl Logger for NoopLogger {
    fn debug(&self, _args: Arguments<'_>) {}
    fn error(&self, _args: Arguments<'_>) {}
    fn info(&self, _args: Arguments<'_>) {}
    fn warning(&self, _args: Arguments<'_>) {}
    fn fatal(&self, _args: Arguments<'_>) {}
    fn panic(&self, _args: Arguments<'_>) {}
}

#[test]
fn facade_receives_engine_lines_at_target_boltdb() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let records = install_capture();
    records.lock().unwrap().clear();
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), Options::default().page_size(4096)).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"widgets")?;
        bucket.put(b"foo", b"bar")?;
        Ok(())
    })
    .unwrap();
    db.sync().unwrap();
    let tx = db.begin().unwrap();
    assert!(tx.commit().is_err());
    log::log!(target: "boltdb", log::Level::Warn, "warning reference");
    let records = records.lock().unwrap().clone();
    let target: Vec<&CapturedRecord> = records
        .iter()
        .filter(|record| record.target == "boltdb")
        .collect();
    assert!(
        target
            .iter()
            .any(|record| record.level == log::Level::Info
                && record.message.contains("Opening db file")),
        "{target:#?}"
    );
    assert!(
        target.iter().any(|record| record.level == log::Level::Debug
            && record
                .message
                .contains("Starting a new transaction [writable: true]")),
        "{target:#?}"
    );
    assert!(
        target.iter().any(|record| record.level == log::Level::Error
            && record.message.contains("Committing transaction failed")),
        "{target:#?}"
    );
    assert!(
        target.iter().any(|record| record.level == log::Level::Warn
            && record.message.contains("warning reference")),
        "{target:#?}"
    );
}

#[test]
fn installed_logger_suppresses_facade_output() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let records = install_capture();
    records.lock().unwrap().clear();
    let t = common::TempDb::new();
    let db = DB::open_with(
        t.path(),
        Options::default()
            .page_size(4096)
            .logger(Arc::new(NoopLogger)),
    )
    .unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"widgets")?;
        bucket.put(b"foo", b"bar")?;
        Ok(())
    })
    .unwrap();
    let records = records.lock().unwrap().clone();
    assert!(records.is_empty(), "{records:#?}");
}

#[test]
fn facade_silent_child() {
    let Ok(path) = std::env::var("BOLTDB_FACADE_SILENT_CHILD") else {
        return;
    };
    let db = DB::open_with(path, Options::default().page_size(4096)).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"widgets")?;
        bucket.put(b"foo", b"bar")?;
        Ok(())
    })
    .unwrap();
    db.sync().unwrap();
}

#[test]
fn facade_is_silent_without_a_backend() {
    let t = common::TempDb::new();
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "facade_silent_child", "--nocapture"])
        .env("BOLTDB_FACADE_SILENT_CHILD", t.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        out.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
