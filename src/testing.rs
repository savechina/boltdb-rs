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

/// Thread-local measurements for the single-threaded performance probe.
pub(crate) mod timing {
    use std::cell::Cell;
    use std::time::Instant;

    thread_local! {
        static SAMPLE: Cell<(u64,u64)> = const { Cell::new((0,0)) };
        static WRITER: Cell<Option<Held>> = const { Cell::new(None) };
    }

    /// Start an independent operation sample.
    pub(crate) fn reset() {
        SAMPLE.set((0, 0));
    }

    /// Return total acquisition and hold durations in nanoseconds.
    pub(crate) fn sample() -> (u64, u64) {
        SAMPLE.get()
    }

    /// Ends immediately before its corresponding lock guard drops.
    pub(crate) struct Held(Instant);

    impl Held {
        /// Record acquisition latency and start the critical section.
        pub(crate) fn acquired(start: Instant) -> Self {
            let now = Instant::now();
            let (wait, hold) = sample();
            SAMPLE.set((wait + (now - start).as_nanos() as u64, hold));
            Self(now)
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            let (wait, hold) = sample();
            SAMPLE.set((wait, hold + self.0.elapsed().as_nanos() as u64));
        }
    }

    /// Track the writer across begin and close in a synchronous update.
    pub(crate) fn writer(timer: Option<Held>) {
        WRITER.set(timer);
    }
}

type PinGate = (std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>);
thread_local! {
    static PIN_GATE: std::cell::Cell<Option<PinGate>> = const { std::cell::Cell::new(None) };
}

/// Only the reader armed by the test pauses, exactly once under the meta lock.
pub(crate) fn before_reader_pin() {
    if let Some((entered, resume)) = PIN_GATE.take() {
        entered.send(()).unwrap();
        resume
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
    }
}

#[test]
fn pending_release_waits_for_an_in_flight_reader_begin() {
    use std::{sync::mpsc, thread, time::Duration};
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open_with(
        dir.path().join("pin.db"),
        Options::default().page_size(1024),
    )
    .unwrap();
    db.update(|tx| tx.create_bucket(b"b")?.put(b"k", b"old"))
        .unwrap();
    let (entered, paused) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let (started, starting) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    let timeout = Duration::from_secs(3);
    let reader_db = db.clone();
    let reader = thread::spawn(move || {
        PIN_GATE.set(Some((entered, resume)));
        let tx = reader_db.begin().unwrap();
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"old".as_slice()));
        tx.rollback().unwrap();
    });
    paused.recv_timeout(timeout).unwrap();
    assert!(db.0.meta_lock.try_write().is_none());
    let writer = thread::spawn(move || {
        started.send(()).unwrap();
        db.begin_writable().unwrap().rollback().unwrap();
        done.send(()).unwrap();
    });
    starting.recv_timeout(timeout).unwrap();
    assert_eq!(
        finished.recv_timeout(Duration::from_secs(2)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    release.send(()).unwrap();
    finished.recv_timeout(timeout).unwrap();
    reader.join().unwrap();
    writer.join().unwrap();
}
