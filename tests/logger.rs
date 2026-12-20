mod common;

use std::fmt::Arguments;
use std::io::{self, Write};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use boltdb::{DB, DefaultLogger, Error, Logger, Options};

#[derive(Clone, Default)]
struct RecordingLogger {
    lines: Arc<Mutex<Vec<String>>>,
}

impl RecordingLogger {
    fn new() -> Self {
        Self::default()
    }

    fn lines(&self) -> Vec<String> {
        self.lines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn record(&self, level: &str, args: Arguments<'_>) {
        self.lines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(format!("{level}: {args}"));
    }
}

impl Logger for RecordingLogger {
    fn debug(&self, args: Arguments<'_>) {
        self.record("DEBUG", args);
    }
    fn error(&self, args: Arguments<'_>) {
        self.record("ERROR", args);
    }
    fn info(&self, args: Arguments<'_>) {
        self.record("INFO", args);
    }
    fn warning(&self, args: Arguments<'_>) {
        self.record("WARN", args);
    }
    fn fatal(&self, args: Arguments<'_>) {
        self.record("FATAL", args);
        std::process::exit(1);
    }
    fn panic(&self, args: Arguments<'_>) {
        let message = args.to_string();
        self.record("PANIC", args);
        panic!("{message}");
    }
}

#[derive(Clone, Default)]
struct CapturedWriter(Arc<Mutex<Vec<u8>>>);

impl CapturedWriter {
    fn text(&self) -> String {
        String::from_utf8_lossy(
            &self
                .0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
        .into_owned()
    }
}

impl Write for CapturedWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct ProbeLogger;

impl Logger for ProbeLogger {
    fn debug(&self, _args: Arguments<'_>) {
        panic!("discard probe debug called");
    }
    fn error(&self, _args: Arguments<'_>) {
        panic!("discard probe error called");
    }
    fn info(&self, _args: Arguments<'_>) {
        panic!("discard probe info called");
    }
    fn warning(&self, _args: Arguments<'_>) {
        panic!("discard probe warning called");
    }
    fn fatal(&self, _args: Arguments<'_>) {
        panic!("discard probe fatal called");
    }
    fn panic(&self, _args: Arguments<'_>) {
        panic!("discard probe panic called");
    }
    fn is_discard(&self) -> bool {
        true
    }
}

#[test]
fn logger_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<DefaultLogger>();
    assert_send_sync::<Arc<dyn Logger>>();
}

#[test]
fn default_logger_header_and_debug_gating() {
    let writer = CapturedWriter::default();
    let logger = DefaultLogger::with_writer(writer.clone());
    logger.info(format_args!("x"));
    logger.warning(format_args!("w"));
    logger.error(format_args!("e"));
    logger.debug(format_args!("d"));
    assert_eq!(writer.text(), "INFO: x\nWARN: w\nERROR: e\n");
    logger.enable_debug();
    logger.debug(format_args!("d"));
    assert_eq!(writer.text(), "INFO: x\nWARN: w\nERROR: e\nDEBUG: d\n");
}

fn utc_stamp_now() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!(
        "{year:04}/{month:02}/{day:02} {:02}:{:02}:{:02}",
        seconds_of_day / 3600,
        (seconds_of_day % 3600) / 60,
        seconds_of_day % 60
    )
}

#[test]
fn default_logger_timestamp_shape_is_utc() {
    let writer = CapturedWriter::default();
    let logger = DefaultLogger::with_writer(Box::new(writer.clone()));
    logger.enable_timestamps();
    let before = utc_stamp_now();
    logger.info(format_args!("x"));
    let after = utc_stamp_now();
    let text = writer.text();
    let line = text.strip_suffix('\n').expect("newline-terminated line");
    let (stamp, rest) = line.split_at(19);
    assert_eq!(rest, " INFO: x");
    assert!(
        stamp == before || stamp == after,
        "unexpected timestamp {stamp:?}"
    );
    assert!(stamp.bytes().enumerate().all(|(index, byte)| match index {
        4 | 7 | 10 | 13 | 16 => byte == b'/' || byte == b':' || byte == b' ',
        _ => byte.is_ascii_digit(),
    }));
}

#[test]
fn default_logger_panic_payload_is_the_message() {
    let writer = CapturedWriter::default();
    let logger = DefaultLogger::with_writer(Box::new(writer.clone()));
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        logger.panic(format_args!("kaboom"));
    }));
    std::panic::set_hook(previous);
    let payload = result.expect_err("panic expected");
    let message = if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else {
        panic!("unexpected panic payload type");
    };
    assert_eq!(message, "kaboom");
    assert_eq!(writer.text(), "kaboom\n");
}

#[test]
fn default_logger_fatal_child() {
    if std::env::var_os("BOLTDB_LOGGER_FATAL_CHILD").is_none() {
        return;
    }
    let logger = DefaultLogger::with_writer(Box::new(std::io::stderr()));
    logger.fatal(format_args!("boom"));
}

#[test]
fn default_logger_fatal_exits_with_status_one() {
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "default_logger_fatal_child", "--nocapture"])
        .env("BOLTDB_LOGGER_FATAL_CHILD", "1")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("FATAL: boom"), "stderr: {stderr}");
}

#[test]
fn default_open_emits_no_output_child() {
    let Ok(path) = std::env::var("BOLTDB_LOGGER_QUIET_CHILD") else {
        return;
    };
    let db = DB::open_with(path, Options::default()).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"widgets")?;
        bucket.put(b"foo", b"bar")?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn default_open_emits_no_output_and_discards() {
    let t = common::TempDb::new();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "default_open_emits_no_output_child",
            "--nocapture",
        ])
        .env("BOLTDB_LOGGER_QUIET_CHILD", t.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        out.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let db = DB::open_with(t.path(), Options::default()).unwrap();
    assert!(db.logger().is_discard());
}

#[test]
fn installed_logger_receives_open_begin_commit_lines() {
    let t = common::TempDb::new();
    let logger = RecordingLogger::new();
    let db = DB::open_with(
        t.path(),
        Options::default()
            .page_size(4096)
            .logger(Arc::new(logger.clone())),
    )
    .unwrap();
    let tx = db.begin_writable().unwrap();
    let bucket = tx.create_bucket(b"widgets").unwrap();
    bucket.put(b"foo", b"bar").unwrap();
    bucket.delete(b"foo").unwrap();
    tx.commit().unwrap();
    drop(bucket);
    db.sync().unwrap();
    db.close().unwrap();
    let lines = logger.lines();
    for needle in [
        "Opening db file (",
        "Opening bbolt db (",
        "successfully",
        "Starting a new transaction [writable: true]",
        "Creating bucket \"widgets\"",
        "Putting key \"foo\"",
        "Deleting key \"foo\"",
        "Committing transaction",
        "Syncing bbolt db",
    ] {
        assert!(
            lines.iter().any(|line| line.contains(needle)),
            "missing {needle:?} in lines:\n{}",
            lines.join("\n")
        );
    }
}

#[test]
fn go_quote_bytes_matches_go_percent_q() {
    let t = common::TempDb::new();
    let logger = RecordingLogger::new();
    let db = DB::open_with(
        t.path(),
        Options::default().logger(Arc::new(logger.clone())),
    )
    .unwrap();
    let cases: [(&[u8], &str); 11] = [
        (b"foo", r#""foo""#),
        (b"a\"b", r#""a\"b""#),
        (b"a\\b", r#""a\\b""#),
        (b"\n", r#""\n""#),
        (&[0x00, 0xff], r#""\x00\xff""#),
        (&[0x07, 0x08, 0x0b, 0x0c], r#""\a\b\v\f""#),
        (&[0x1b, 0x7f], r#""\x1b\x7f""#),
        ("\u{0085}".as_bytes(), r#""\u0085""#),
        ("héllo".as_bytes(), r#""héllo""#),
        (&[], r#""""#),
        ("😀".as_bytes(), r#""😀""#),
    ];
    db.update(|tx| {
        let bucket = tx.create_bucket(b"keys")?;
        for (key, _) in cases.iter() {
            let _ = bucket.put(key, b"v");
        }
        Ok(())
    })
    .unwrap();
    let lines = logger.lines();
    for (_, expected) in cases.iter() {
        let wanted = format!("DEBUG: Putting key {expected}");
        assert!(
            lines.iter().any(|line| line == &wanted),
            "missing {wanted:?} in lines:\n{}",
            lines.join("\n")
        );
    }
}

#[test]
fn go_os_child() {
    let Ok(path) = std::env::var("BOLTDB_LOGGER_GOOS_CHILD") else {
        return;
    };
    let logger = DefaultLogger::new();
    let db = DB::open_with(
        path,
        Options::default().no_sync(true).logger(Arc::new(logger)),
    )
    .unwrap();
    assert!(db.sync().is_err());
}

#[test]
fn go_os_and_go_arch_use_go_names() {
    let t = common::TempDb::new();
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "go_os_child", "--nocapture"])
        .env("BOLTDB_LOGGER_GOOS_CHILD", t.path())
        .env("BOLTDB_TEST_IO_FAILURE", "fsync")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "child failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let expected_os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    let expected_arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "386",
        "loongarch64" => "loong64",
        other => other,
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(&format!("[GOOS: {expected_os}, GOARCH: {expected_arch}]")),
        "stderr: {stderr}"
    );
}

#[test]
fn engine_error_sites_log_reference_text() {
    let t = common::TempDb::new();
    let missing_dir = t.dir().join("missing-dir");
    let _ = std::fs::create_dir_all(&missing_dir);
    let missing_path = missing_dir.join("missing.db");
    let _ = std::fs::remove_dir_all(&missing_dir);
    let logger = RecordingLogger::new();
    assert!(
        DB::open_with(
            &missing_path,
            Options::default().logger(Arc::new(logger.clone()))
        )
        .is_err()
    );
    let lines = logger.lines().join("\n");
    assert!(lines.contains("failed to open db file ("), "{lines}");
    assert!(lines.contains("Opening bbolt db ("), "{lines}");

    let t2 = common::TempDb::new();
    let holder = DB::open_with(t2.path(), Options::default()).unwrap();
    let logger = RecordingLogger::new();
    let lock_result = DB::open_with(
        t2.path(),
        Options::default()
            .timeout(Duration::from_millis(20))
            .logger(Arc::new(logger.clone())),
    );
    assert!(matches!(lock_result, Err(Error::Timeout)));
    drop(holder);
    let lines = logger.lines().join("\n");
    assert!(lines.contains("failed to lock db file ("), "{lines}");
    assert!(lines.contains("readonly: false"), "{lines}");
    assert!(lines.contains("error: timeout"), "{lines}");

    let t3 = common::TempDb::new();
    let logger = RecordingLogger::new();
    let db = DB::open_with(
        t3.path(),
        Options::default().logger(Arc::new(logger.clone())),
    )
    .unwrap();
    db.update(|tx| {
        tx.create_bucket(b"widgets")?;
        Ok(())
    })
    .unwrap();
    let duplicate = db.update(|tx| {
        tx.create_bucket(b"widgets")?;
        Ok(())
    });
    assert!(matches!(duplicate, Err(Error::BucketExists)));
    let empty_key = db.update(|tx| {
        tx.bucket(b"widgets").unwrap().put(b"", b"v")?;
        Ok(())
    });
    assert!(matches!(empty_key, Err(Error::KeyRequired)));
    let tx = db.begin().unwrap();
    assert!(matches!(tx.commit(), Err(Error::TxNotWritable)));
    let lines = logger.lines().join("\n");
    assert!(
        lines.contains("Creating bucket \"widgets\" failed: bucket already exists"),
        "{lines}"
    );
    assert!(
        lines.contains("Putting key \"\" failed: key required"),
        "{lines}"
    );
    assert!(
        lines.contains("Committing transaction failed: tx not writable"),
        "{lines}"
    );
}

#[test]
fn discard_logger_skips_debug_formatting() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), Options::default().logger(Arc::new(ProbeLogger))).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"widgets")?;
        bucket.put(b"foo", b"bar")?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn installing_a_logger_changes_no_durable_byte() {
    let with_logger = common::TempDb::new();
    let without_logger = common::TempDb::new();
    let logger = RecordingLogger::new();
    {
        let db = DB::open_with(
            with_logger.path(),
            Options::default().page_size(4096).logger(Arc::new(logger)),
        )
        .unwrap();
        db.update(|tx| {
            let bucket = tx.create_bucket(b"widgets")?;
            bucket.put(b"foo", b"bar")?;
            Ok(())
        })
        .unwrap();
    }
    {
        let db = DB::open_with(without_logger.path(), Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            let bucket = tx.create_bucket(b"widgets")?;
            bucket.put(b"foo", b"bar")?;
            Ok(())
        })
        .unwrap();
    }
    assert_eq!(
        std::fs::read(with_logger.path()).unwrap(),
        std::fs::read(without_logger.path()).unwrap()
    );
}

fn replace_pointer(line: &str, field: &str) -> String {
    let needle = format!("{field}: 0x");
    let Some(start) = line.find(&needle).map(|index| index + needle.len()) else {
        return line.to_owned();
    };
    let bytes = line.as_bytes();
    let mut end = start;
    while end < bytes.len() && (bytes[end] as char).is_ascii_hexdigit() {
        end += 1;
    }
    let mut out = String::new();
    out.push_str(&line[..start]);
    out.push_str("PTR");
    out.push_str(&line[end..]);
    out
}

fn normalize_line(line: &str, paths: &[&str]) -> String {
    let mut line = line.to_owned();
    for path in paths {
        if !path.is_empty() {
            line = line.replace(path, "<PATH>");
        }
    }
    line = line.replace("open <PATH>: ", "");
    while let Some(start) = line.find(" (os error ") {
        let Some(end) = line[start..].find(')') else {
            break;
        };
        line.replace_range(start..start + end + 1, "");
    }
    let line = replace_pointer(&line, "OpenFile");
    replace_pointer(&line, "Logger")
}

fn go_log_lines(path: &std::path::Path) -> (Vec<String>, Vec<String>) {
    let out = Command::new(common::interop_bin())
        .args(["log", path.to_str().unwrap()])
        .output()
        .expect("run Go oracle log mode");
    assert!(
        out.status.success(),
        "go log failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<String> = stdout
        .lines()
        .filter_map(|line| line.strip_prefix("LOG ").map(str::to_owned))
        .collect();
    let split = lines
        .iter()
        .position(|line| line.contains("missing-dir"))
        .expect("missing-dir failure line");
    (lines[..split].to_vec(), lines[split..].to_vec())
}

#[test]
fn engine_log_lines_are_go_equal_for_the_standard_script() {
    let go_temp = common::TempDb::new();
    let (go_standard, _) = go_log_lines(&go_temp.path());
    let rust_temp = common::TempDb::new();
    let logger = RecordingLogger::new();
    let db = DB::open_with(
        rust_temp.path(),
        Options::default().logger(Arc::new(logger.clone())),
    )
    .unwrap();
    let tx = db.begin_writable().unwrap();
    let bucket = tx.create_bucket(b"widgets").unwrap();
    bucket.put(b"foo", b"bar").unwrap();
    bucket.delete(b"foo").unwrap();
    tx.commit().unwrap();
    drop(bucket);
    db.sync().unwrap();
    db.close().unwrap();
    let rust_lines = logger.lines();
    let go_path = go_temp.path().to_string_lossy().into_owned();
    let rust_path = rust_temp.path().to_string_lossy().into_owned();
    let go_norm: Vec<String> = go_standard
        .iter()
        .map(|line| normalize_line(line, &[&go_path]))
        .collect();
    let rust_norm: Vec<String> = rust_lines
        .iter()
        .map(|line| normalize_line(line, &[&rust_path]))
        .collect();
    assert_eq!(rust_norm, go_norm);
}

#[test]
fn open_failure_log_lines_are_go_equal() {
    let go_temp = common::TempDb::new();
    let go_path = go_temp.path();
    let go_path_text = go_path.to_string_lossy().into_owned();
    let (_, go_failures) = go_log_lines(&go_path);
    let go_missing_path = go_path
        .parent()
        .unwrap()
        .join("missing-dir")
        .join(go_path.file_name().unwrap())
        .to_string_lossy()
        .into_owned();

    let rust_temp = common::TempDb::new();
    let rust_path = rust_temp.path();
    let rust_path_text = rust_path.to_string_lossy().into_owned();
    let rust_missing_path = rust_path
        .parent()
        .unwrap()
        .join("missing-dir")
        .join(rust_path.file_name().unwrap());
    let rust_missing_text = rust_missing_path.to_string_lossy().into_owned();

    let logger = RecordingLogger::new();
    assert!(
        DB::open_with(
            &rust_missing_path,
            Options::default().logger(Arc::new(logger.clone()))
        )
        .is_err()
    );
    let holder = DB::open_with(&rust_path, Options::default()).unwrap();
    let lock_logger = RecordingLogger::new();
    assert!(matches!(
        DB::open_with(
            &rust_path,
            Options::default()
                .timeout(Duration::from_millis(50))
                .logger(Arc::new(lock_logger.clone()))
        ),
        Err(Error::Timeout)
    ));
    drop(holder);
    let mut rust_failures = logger.lines();
    rust_failures.extend(lock_logger.lines());

    let go_norm: Vec<String> = go_failures
        .iter()
        .map(|line| normalize_line(line, &[&go_missing_path, &go_path_text]))
        .collect();
    let rust_norm: Vec<String> = rust_failures
        .iter()
        .map(|line| normalize_line(line, &[&rust_missing_text, &rust_path_text]))
        .collect();
    assert_eq!(rust_norm, go_norm);
}

fn run_additional_case(case: &str, path: Option<&std::path::Path>, envs: &[(&str, &str)]) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "engine_additional_failpoint_sites_child",
            "--nocapture",
        ])
        .env("BOLTDB_LOGGER_CASE", case);
    if let Some(path) = path {
        command.env("BOLTDB_LOGGER_PATH", path);
    }
    for (key, value) in envs {
        command.env(key, value);
    }
    let output = command.output().expect("spawn logger child");
    assert!(
        output.status.success(),
        "child case {case} failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn additional_catalog_sites_record_reference_text() {
    // Both meta slots invalid.
    let invalid = common::TempDb::new();
    {
        let db = DB::open_with(invalid.path(), Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
    }
    let mut bytes = std::fs::read(invalid.path()).unwrap();
    bytes[..8192].fill(0);
    std::fs::write(invalid.path(), bytes).unwrap();
    let logger = RecordingLogger::new();
    assert!(
        DB::open_with(
            invalid.path(),
            Options::default()
                .page_size(4096)
                .logger(Arc::new(logger.clone()))
        )
        .is_err()
    );
    let lines = logger.lines().join("\n");
    assert!(
        lines.contains(
            "both meta pages are invalid, meta0: invalid database, meta1: invalid database"
        ),
        "{lines}"
    );

    // Seeds for cases that mutate an existing database.
    let seed = common::TempDb::new();
    {
        let db = DB::open_with(seed.path(), Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"data")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
    }
    for (case, extra) in [
        (
            "page_write_enospc",
            vec![("BOLTDB_TEST_IO_FAILURE", "enospc")],
        ),
        ("fdatasync", vec![("BOLTDB_TEST_IO_FAILURE", "fsync")]),
        ("meta_write", vec![("BOLTDB_TEST_IO_FAILURE", "meta_write")]),
    ] {
        run_additional_case(case, Some(seed.path().as_path()), &extra);
    }

    let no_fl_sync = common::TempDb::new();
    {
        let db = DB::open_with(
            no_fl_sync.path(),
            Options::default().page_size(4096).no_freelist_sync(true),
        )
        .unwrap();
        db.update(|tx| {
            tx.create_bucket(b"data")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
    }
    run_additional_case(
        "starting_rw",
        Some(no_fl_sync.path().as_path()),
        &[("BOLTDB_TEST_IO_FAILURE", "meta_write")],
    );

    run_additional_case(
        "map_size",
        None,
        &[("BOLTDB_TEST_MAP_SIZE_FAILURE", "commit")],
    );
    run_additional_case("unmap", None, &[("BOLTDB_TEST_IO_FAILURE", "unmap")]);
    run_additional_case("alloc", None, &[("BOLTDB_TEST_ALLOC_FAILURE", "1")]);
    run_additional_case("map_open", None, &[("BOLTDB_TEST_MAPPING_FAILURE", "open")]);
    run_additional_case("mlock_open", None, &[("BOLTDB_TEST_MLOCK_FAILURE", "open")]);
    run_additional_case(
        "mlock_remap",
        None,
        &[("BOLTDB_TEST_MLOCK_FAILURE", "remap")],
    );
    run_additional_case("init_write", None, &[]);
    run_additional_case("init_sync", None, &[("BOLTDB_TEST_INIT_SYNC_FAILURE", "1")]);
}

#[test]
fn engine_additional_failpoint_sites_child() {
    let Ok(case) = std::env::var("BOLTDB_LOGGER_CASE") else {
        return;
    };
    let logger = RecordingLogger::new();
    let attach = |options: Options| options.logger(Arc::new(logger.clone()));
    let seed_path = std::env::var_os("BOLTDB_LOGGER_PATH").map(std::path::PathBuf::from);
    let grow = |db: &DB| {
        db.update(|tx| {
            let bucket = tx.create_bucket(b"growth")?;
            for index in 0..300u32 {
                bucket.put(
                    format!("key-{index:04}").as_bytes(),
                    vec![9u8; 512].as_slice(),
                )?;
            }
            Ok(())
        })
    };
    match case.as_str() {
        "map_size" => {
            let t = common::TempDb::new();
            let db = DB::open_with(t.path(), attach(Options::default().page_size(4096))).unwrap();
            assert!(grow(&db).is_err());
            let lines = logger.lines().join("\n");
            assert!(lines.contains("getting map size failed: "), "{lines}");
            assert!(lines.contains("growing db size failed, pgid: "), "{lines}");
        }
        "unmap" => {
            let t = common::TempDb::new();
            let db = DB::open_with(t.path(), attach(Options::default().page_size(4096))).unwrap();
            db.update(|tx| {
                tx.create_bucket(b"b")?.put(b"k", b"v")?;
                Ok(())
            })
            .unwrap();
            assert!(db.close().is_err());
            let lines = logger.lines().join("\n");
            assert!(lines.contains("munlock failed, fileSize: "), "{lines}");
        }
        "alloc" => {
            let t = common::TempDb::new();
            let db = DB::open_with(t.path(), attach(Options::default().page_size(4096))).unwrap();
            let result = db.update(|tx| {
                tx.create_bucket(b"b")?.put(b"k", b"v")?;
                Ok(())
            });
            assert!(result.is_err());
            let lines = logger.lines().join("\n");
            assert!(lines.contains("allocating failed, txid: "), "{lines}");
            assert!(
                lines.contains("spilling data onto dirty pages failed: "),
                "{lines}"
            );
            assert!(lines.contains("Committing transaction failed: "), "{lines}");
        }
        "map_open" => {
            let t = common::TempDb::new();
            assert!(DB::open_with(t.path(), attach(Options::default().page_size(4096))).is_err());
            let lines = logger.lines().join("\n");
            assert!(lines.contains("failed to map db file ("), "{lines}");
        }
        "mlock_open" => {
            let t = common::TempDb::new();
            assert!(
                DB::open_with(
                    t.path(),
                    attach(Options::default().page_size(4096).mlock(true))
                )
                .is_err()
            );
            let lines = logger.lines().join("\n");
            assert!(lines.contains("mlock failed, fileSize: "), "{lines}");
        }
        "mlock_remap" => {
            let t = common::TempDb::new();
            let db = DB::open_with(
                t.path(),
                attach(Options::default().page_size(4096).mlock(true)),
            )
            .unwrap();
            assert!(grow(&db).is_err());
            let lines = logger.lines().join("\n");
            assert!(lines.contains("mlock failed, fileSize: "), "{lines}");
        }
        "starting_rw" => {
            let path = seed_path.expect("starting_rw path");
            assert!(DB::open_with(&path, attach(Options::default().page_size(4096))).is_err());
            let lines = logger.lines().join("\n");
            assert!(
                lines.contains("starting readwrite transaction failed: "),
                "{lines}"
            );
        }
        "page_write_enospc" => {
            let path = seed_path.expect("enospc path");
            let db = DB::open_with(&path, attach(Options::default().page_size(4096))).unwrap();
            let result = db.update(|tx| {
                tx.bucket(b"data")
                    .ok_or(Error::BucketNotFound)?
                    .put(b"new", b"value")?;
                Ok(())
            });
            assert!(result.is_err());
            let lines = logger.lines().join("\n");
            assert!(lines.contains("writeAt failed, offset: "), "{lines}");
            assert!(lines.contains(": no space left on device"), "{lines}");
            let _ = db.close();
        }
        "fdatasync" => {
            let path = seed_path.expect("fdatasync path");
            let db = DB::open_with(&path, attach(Options::default().page_size(4096))).unwrap();
            let result = db.update(|tx| {
                tx.bucket(b"data")
                    .ok_or(Error::BucketNotFound)?
                    .put(b"sync", b"value")?;
                Ok(())
            });
            assert!(result.is_err());
            let lines = logger.lines().join("\n");
            assert!(lines.contains("fdatasync failed: "), "{lines}");
            assert!(lines.contains("writing data failed: "), "{lines}");
            let _ = db.close();
        }
        "meta_write" => {
            let path = seed_path.expect("meta_write path");
            let db = DB::open_with(&path, attach(Options::default().page_size(4096))).unwrap();
            let result = db.update(|tx| {
                tx.bucket(b"data")
                    .ok_or(Error::BucketNotFound)?
                    .put(b"meta", b"value")?;
                Ok(())
            });
            assert!(result.is_err());
            let lines = logger.lines().join("\n");
            assert!(lines.contains("writeMeta failed: "), "{lines}");
            let _ = db.close();
        }
        "init_write" => {
            let t = common::TempDb::new();
            std::fs::write(t.path(), b"").unwrap();
            let hook: boltdb::OpenFileHook =
                Arc::new(|path, _flags, _mode| std::fs::File::open(path));
            assert!(
                DB::open_with(
                    t.path(),
                    attach(Options::default().page_size(4096).open_file(hook))
                )
                .is_err()
            );
            let lines = logger.lines().join("\n");
            assert!(lines.contains("writeAt failed: "), "{lines}");
            assert!(lines.contains("failed to initialize db file ("), "{lines}");
        }
        "init_sync" => {
            let t = common::TempDb::new();
            assert!(DB::open_with(t.path(), attach(Options::default().page_size(4096))).is_err());
            let lines = logger.lines().join("\n");
            assert!(
                lines.contains("fdatasync failed: injected fdatasync failure"),
                "{lines}"
            );
            assert!(lines.contains("failed to initialize db file ("), "{lines}");
        }
        other => panic!("unknown logger case {other}"),
    }
    let lines = logger.lines().join("\n");
    assert!(
        lines.contains("ERROR: "),
        "child must capture error lines through the installed logger: {lines}"
    );
}
