//! Shared integration-test helpers (T003): temporary database paths, open
//! wrappers, and error assertions. `Error` is not `PartialEq`, so assert
//! variants with `matches!` or [`assert_err`].
#![allow(dead_code)]

pub mod fixture_manifest;
pub mod ordered_model;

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
