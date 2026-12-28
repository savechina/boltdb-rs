//! Public error and result types for the Bolt foundation (api-contract.md §8).
//!
//! Expected operational failures return `Err(Error)`; absent lookups return
//! `Option::None`. I/O errors preserve their source via `std::io::Error`.

use std::io;
use thiserror::Error;

/// The error type for Bolt operations. Maps the pinned bbolt v1.4.0 error
/// variables to idiomatic Rust variants. Not `PartialEq` because the `Io`
/// payload (`std::io::Error`) is not comparable; use `matches!` in tests.
#[derive(Debug, Error)]
pub enum Error {
    /// I/O failure; preserves the underlying source.
    #[error(transparent)]
    Io(#[from] io::Error),

    /// Returned when a DB is accessed before it is opened or after it is closed.
    #[error("database not open")]
    DatabaseNotOpen,

    /// Returned when both meta pages are invalid (typically not a Bolt file).
    #[error("invalid database")]
    Invalid,

    /// Returned when the database file fails to be mapped.
    #[error("database isn't correctly mapped")]
    InvalidMapping,

    /// Returned when the data file was created with a different Bolt version.
    #[error("version mismatch")]
    VersionMismatch,

    /// Returned when a meta page checksum does not match.
    #[error("checksum error")]
    Checksum,

    /// Returned when a file lock cannot be obtained within the timeout.
    #[error("timeout")]
    Timeout,

    /// Returned when performing a write operation on a read-only transaction.
    #[error("tx not writable")]
    TxNotWritable,

    /// Returned when committing or rolling back an already-closed transaction.
    #[error("tx closed")]
    TxClosed,

    /// Only the enclosing view, update or batch may finish a managed transaction.
    #[error("managed transaction cannot be manually committed or rolled back")]
    TxManaged,

    /// Returned by [`crate::Tx::page`] when the database has no loaded freelist.
    #[error("free pages are not pre-loaded")]
    FreePagesNotLoaded,

    /// Returned when a mutating transaction is started on a read-only database.
    #[error("database is in read-only mode")]
    DatabaseReadOnly,

    /// Returned when accessing a bucket that has not been created.
    #[error("bucket not found")]
    BucketNotFound,

    /// Returned when creating a bucket that already exists.
    #[error("bucket already exists")]
    BucketExists,

    /// Returned when creating a bucket with a blank name.
    #[error("bucket name required")]
    BucketNameRequired,

    /// Returned when inserting a zero-length key.
    #[error("key required")]
    KeyRequired,

    /// Returned when inserting a key larger than `MAX_KEY_SIZE`.
    #[error("key too large")]
    KeyTooLarge,

    /// Returned when inserting a value larger than `MAX_VALUE_SIZE`.
    #[error("value too large")]
    ValueTooLarge,

    /// Returned on a bucket/non-bucket kind mismatch for create/delete.
    #[error("incompatible value")]
    IncompatibleValue,

    /// Returned when moving a bucket whose source and target are the same.
    #[error("the source and target are the same bucket")]
    SameBuckets,

    /// Returned when moving a bucket across different database files.
    #[error("the source and target buckets are in different database files")]
    DifferentDB,

    /// Strict-mode commit consistency-check failure, carrying the
    /// newline-joined reference check messages.
    #[error("check fail: {0}")]
    CheckFailed(String),

    /// Returned for an option unsupported on the current platform (e.g. mlock).
    #[error("unsupported platform option")]
    UnsupportedPlatform,
}

impl Error {
    /// Duplicate an error for multi-caller batch fan-out (FR-037). All
    /// variants except `Io` are unit variants; `Io` preserves kind + message.
    pub(crate) fn duplicate(&self) -> Error {
        match self {
            Error::Io(e) => Error::Io(io::Error::new(e.kind(), e.to_string())),
            Error::DatabaseNotOpen => Error::DatabaseNotOpen,
            Error::Invalid => Error::Invalid,
            Error::InvalidMapping => Error::InvalidMapping,
            Error::VersionMismatch => Error::VersionMismatch,
            Error::Checksum => Error::Checksum,
            Error::Timeout => Error::Timeout,
            Error::TxNotWritable => Error::TxNotWritable,
            Error::TxClosed => Error::TxClosed,
            Error::TxManaged => Error::TxManaged,
            Error::FreePagesNotLoaded => Error::FreePagesNotLoaded,
            Error::DatabaseReadOnly => Error::DatabaseReadOnly,
            Error::BucketNotFound => Error::BucketNotFound,
            Error::BucketExists => Error::BucketExists,
            Error::BucketNameRequired => Error::BucketNameRequired,
            Error::KeyRequired => Error::KeyRequired,
            Error::KeyTooLarge => Error::KeyTooLarge,
            Error::ValueTooLarge => Error::ValueTooLarge,
            Error::IncompatibleValue => Error::IncompatibleValue,
            Error::SameBuckets => Error::SameBuckets,
            Error::DifferentDB => Error::DifferentDB,
            Error::CheckFailed(message) => Error::CheckFailed(message.clone()),
            Error::UnsupportedPlatform => Error::UnsupportedPlatform,
        }
    }
}

/// Convenience result alias for Bolt operations.
pub type Result<T> = std::result::Result<T, Error>;
