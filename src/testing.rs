use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};

use tempfile::{Builder, NamedTempFile};

use crate::{DB, Logger, db::Options};

/// Test-only logger that records rendered `LEVEL: message` lines.
#[derive(Clone, Default)]
pub(crate) struct RecordingLogger {
    /// Shared lines recorded by every clone of this logger.
    lines: Arc<Mutex<Vec<String>>>,
}

impl RecordingLogger {
    /// Create an empty recording logger.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Return a snapshot of the recorded lines.
    pub(crate) fn lines(&self) -> Vec<String> {
        self.lines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn record(&self, level: &str, args: std::fmt::Arguments<'_>) {
        self.lines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(format!("{level}: {args}"));
    }
}

impl Logger for RecordingLogger {
    fn debug(&self, args: std::fmt::Arguments<'_>) {
        self.record("DEBUG", args);
    }

    fn error(&self, args: std::fmt::Arguments<'_>) {
        self.record("ERROR", args);
    }

    fn info(&self, args: std::fmt::Arguments<'_>) {
        self.record("INFO", args);
    }

    fn warning(&self, args: std::fmt::Arguments<'_>) {
        self.record("WARN", args);
    }

    fn fatal(&self, args: std::fmt::Arguments<'_>) {
        self.record("FATAL", args);
        std::process::exit(1);
    }

    fn panic(&self, args: std::fmt::Arguments<'_>) {
        let message = args.to_string();
        self.record("PANIC", args);
        panic!("{message}");
    }
}

pub(crate) fn temp_file() -> crate::Result<NamedTempFile> {
    let temp_file = Builder::new().prefix("boltdb-").suffix(".db").tempfile()?;

    Ok(temp_file)
}

pub(crate) struct TestDb {
    /// RAII guard: keeps the temp file alive for the test duration.
    _temp_file: NamedTempFile,
    pub(crate) db: Option<DB>,
}

impl Deref for TestDb {
    type Target = DB;

    fn deref(&self) -> &Self::Target {
        self.db.as_ref().unwrap()
    }
}

impl DerefMut for TestDb {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.db.as_mut().unwrap()
    }
}

impl TestDb {
    pub(crate) fn new() -> crate::Result<Self> {
        Self::with_options(Options::default())
    }
    pub(crate) fn with_options(options: Options) -> crate::Result<Self> {
        let temp_file = temp_file()?;

        let db = DB::open_with(temp_file.path(), options.clone())?;

        Ok(Self {
            _temp_file: temp_file,
            db: Some(db),
        })
    }
}
