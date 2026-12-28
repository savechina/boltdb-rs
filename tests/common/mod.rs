//! Shared integration-test helpers (T003): temporary database paths, open
//! wrappers, and error assertions. `Error` is not `PartialEq`, so assert
//! variants with `matches!` or [`assert_err`].
#![allow(dead_code)]

pub mod fixture_manifest;
pub mod ordered_model;
pub mod page_graph;
pub mod powerfailure;
pub mod regime;
pub mod replay;

use std::path::PathBuf;
use tempfile::TempDir;

/// Pinned etcd-io/bbolt reference revision (FR-027 / SC-013).
pub const PINNED_REVISION: &str = "0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb";

/// A temporary directory holding a test database file.
pub struct TempDb {
    dir: TempDir,
}

impl TempDb {
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("create temp dir"),
        }
    }
    pub fn path(&self) -> PathBuf {
        self.dir.path().join("test.db")
    }

    /// The underlying temporary directory (for negative path tests).
    pub fn dir(&self) -> PathBuf {
        self.dir.path().to_path_buf()
    }
}

impl Default for TempDb {
    fn default() -> Self {
        Self::new()
    }
}

/// Open a database at `path` with default options.
pub fn open(path: impl AsRef<std::path::Path>) -> boltdb::Result<boltdb::DB> {
    boltdb::DB::open(path)
}

/// Assert a `Result` is an error matching `pred` (Error is not PartialEq).
pub fn assert_err<T>(r: boltdb::Result<T>, pred: impl FnOnce(&boltdb::Error) -> bool) {
    match r {
        Err(e) => assert!(pred(&e), "unexpected error variant: {e:?}"),
        Ok(_) => panic!("expected an error, got Ok"),
    }
}

pub fn interop_bin() -> &'static str {
    static BIN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    BIN.get_or_init(|| {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let bin = root.join("tests/go/bin/interop");
        let tmp = root.join(format!("tests/go/bin/interop.{}.tmp", std::process::id()));
        let status = std::process::Command::new("go")
            .args([
                "build",
                "-o",
                tmp.to_str().expect("interop temp path is UTF-8"),
                "./interop",
            ])
            .current_dir(root.join("tests/go"))
            .status()
            .expect("go build tests/go/interop");
        assert!(status.success(), "go build tests/go/interop failed");
        std::fs::rename(&tmp, &bin).expect("install tests/go/bin/interop");
        bin.to_str().expect("interop path is UTF-8").to_string()
    })
}

pub fn go_check(path: &std::path::Path) {
    let bin = interop_bin();
    let out = std::process::Command::new(bin)
        .args(["check", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "go tx.Check failed for {}: stdout={} stderr={}",
        path.display(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("\"ok\":true")
    );
}

pub fn newest_boltdb_rlib() -> std::path::PathBuf {
    let executable = std::env::current_exe().expect("locate running test");
    let deps = executable.parent().expect("test binary directory");
    let mut candidates: Vec<_> = std::fs::read_dir(deps)
        .unwrap_or_else(|error| panic!("read {}: {error}", deps.display()))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("libboltdb-") && name.ends_with(".rlib"))
        })
        .collect();
    candidates.sort_by_key(|path| {
        std::fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok()
    });
    candidates
        .pop()
        .unwrap_or_else(|| panic!("no libboltdb rlib under {}", deps.display()))
}

pub fn assert_external_compile_fails(snippet: &str, expected_fragment: &str) {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("probe.rs");
    std::fs::write(&source, snippet).expect("write compile-fail probe");
    let rlib = newest_boltdb_rlib();
    let deps = rlib.parent().expect("rlib directory");
    let output = std::process::Command::new("rustc")
        .args([
            "--edition=2024",
            "--crate-type=bin",
            "--emit=metadata",
            "-L",
            &format!("dependency={}", deps.display()),
            "--extern",
            &format!("boltdb={}", rlib.display()),
        ])
        .arg(&source)
        .output()
        .expect("run rustc compile-fail probe");
    assert!(
        !output.status.success(),
        "probe unexpectedly compiled: {snippet}"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(expected_fragment),
        "probe `{snippet}` failed for the wrong reason (wanted {expected_fragment:?}):\n{stderr}"
    );
}
