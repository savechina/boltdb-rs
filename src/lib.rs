//! A pure-Rust port of [etcd-io/bbolt](https://github.com/etcd-io/bbolt) (BoltDB):
//! an embedded, single-file key/value store with ACID transactions, nested
//! buckets, and ordered cursors. Files are byte-compatible with Go bbolt v1.4.0.
//!
//! The Cargo package is `boltdb-rs`; this library target is intentionally named
//! `boltdb`, so imports use [`DB`], [`Options`], and the other public exports
//! without Rust underscore normalization.
//!
//! # Model
//!
//! A [`DB`] is a single file holding named [`Bucket`]s. Each bucket is an ordered
//! map of byte keys to byte values, and may contain nested buckets. Access is
//! through transactions ([`Tx`]): many concurrent readers, one serialized writer.
//! Reads are zero-copy views bounded by the transaction lifetime; writes are
//! copy-on-write and become durable atomically on commit.
//!
//! # Example
//!
//! ```
//! use boltdb::{DB, Options};
//!
//! let dir = tempfile::tempdir().unwrap();
//! let db = DB::open_with(dir.path().join("example.db"), Options::default()).unwrap();
//!
//! db.update(|tx| {
//!     let b = tx.create_bucket(b"greetings")?;
//!     b.put(b"hello", b"world")?;
//!     Ok(())
//! }).unwrap();
//!
//! db.view(|tx| {
//!     let b = tx.bucket(b"greetings").unwrap();
//!     assert_eq!(b.get(b"hello"), Some(b"world".as_slice()));
//!     Ok(())
//! }).unwrap();
//! ```
//!
//! # Caveats
//!
//! Keys and values returned by `get`/cursors borrow the transaction and must not
//! outlive it. Expected failures return [`Error`]; absent lookups return `None`.
//!
//! # Concurrency & lock ordering
//!
//! `DB`/`Tx`/`Bucket`/`Cursor` are `Send + Sync`. Writers are serialized by a
//! writer lock; the internal lock order is
//! **writer → trees → node_arena → meta → {freelist, dataref, file, stats}**.
//! Leaf locks are held briefly. Each read transaction owns an immutable
//! mapping snapshot; the database mapping lock is used only for clone/swap
//! and the short coherent replacement-publication boundary.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::todo,
        clippy::unimplemented,
        clippy::indexing_slicing
    )
)]

mod bucket;
mod check;
mod common;
mod errors;
mod freelist;
#[cfg(kani)]
#[path = "../verify/formal/kani/bucket_header.rs"]
mod kani_bucket_header;
#[cfg(kani)]
#[path = "../verify/formal/kani/freelist_format.rs"]
mod kani_freelist_format;
#[cfg(kani)]
#[path = "../verify/formal/kani/inode_format.rs"]
mod kani_inode_format;
#[cfg(kani)]
#[path = "../verify/formal/kani/meta_format.rs"]
mod kani_meta_format;
#[cfg(kani)]
#[path = "../verify/formal/kani/node_arena.rs"]
mod kani_node_arena;
#[cfg(kani)]
#[path = "../verify/formal/kani/page_format.rs"]
mod kani_page_format;
#[cfg(kani)]
#[path = "../verify/formal/kani/tx_state.rs"]
mod kani_tx_state;
mod logger;
mod node;
mod os;

//Public modules
mod cursor;
mod db;
#[cfg(feature = "surgery")]
pub mod surgery;
mod tx;

#[cfg(test)]
#[path = "../tests/reference/stats.rs"]
mod stats_observations;

#[cfg(test)]
mod testing;

#[cfg(test)]
mod formal_pin;

pub use bucket::{Bucket, BucketStats, BucketStructure, MAX_KEY_SIZE, MAX_VALUE_SIZE};
pub use common::types::DEFAULT_FILL_PERCENT;
pub use cursor::{Cursor, Entry};
#[cfg(any(test, debug_assertions))]
#[doc(hidden)]
pub use db::PowerFailSchedule;
pub use db::{DB, FreelistType, Info, OpenFileHook, Options, Stats, compact, open_flags};
pub use errors::{Error, Result};
pub use logger::{DefaultLogger, Logger};
pub use tx::{CheckError, CheckOptions, PageInfo, Tx, TxStats, hex_kv_stringer};

#[cfg(test)]
mod tests {

    use crate::testing::temp_file;

    #[test]
    fn it_works() {
        let db_file = temp_file().unwrap();

        println!("{}", db_file.path().display());
    }
}

#[cfg(test)]
#[path = "../tests/reference/batch.rs"]
mod batch_observations;

#[cfg(test)]
#[path = "../tests/reference/namespace.rs"]
mod namespace_observations;

#[cfg(test)]
#[path = "../tests/reference/concurrency.rs"]
mod concurrency_observations;

#[cfg(test)]
#[path = "../tests/reference/volume.rs"]
mod volume_observations;

#[cfg(test)]
#[path = "../tests/reference/harness.rs"]
mod harness_observations;
