# Public API Compatibility Contract: Bolt Foundation

**Status**: Normative for functional implementation
**Reference**: etcd-io/bbolt v1.4.0, commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`
**Spec**: [spec.md](spec.md)

This contract is the public source of truth for exports, signatures, ownership, errors, and sample shapes. No functional implementation slice is accepted while an affected entry is undefined.

> **Compatibility boundary (2026-12-11; counters updated 2026-12-18)**: this contract targets bbolt v1.4.0 only. It does not claim parity with bbolt `main`, later releases, or unreleased API. The compatibility boundary includes the standard engine plus inspection, consistency check (`Tx::check`), strict mode, page information, per-bucket fill percent, `Info`, `Bucket::root`/`move_bucket`, `Tx::copy`, and `boltdb::compact` (CD-10, FR-066); pluggable logging (`Logger`, `DefaultLogger`, `Options::logger`, `DB::logger`), `Options::open_file`, and `Tx::write_flag` are added by CD-12 (FR-067, Phase 43); the reference CLI, surgery feature, and fault-injection harnesses are ported outside the library surface by CD-15 (FR-068, Phase 44). `TxStats::split`, `rebalance`, and `rebalance_time_ns` are counted like the reference (CD-3, T340). The complete classification of every exported `bbolt` v1.4.0 symbol (241: 241 provided / 0 excluded) is the generated ledger `contracts/reference-symbols.md` (FR-065, CD-8, 2026-12-17); §§9–10 are its human-readable summary.

> **2026-12-01 design simplification (FR-034/FR-040, research §16)**: the public form is **concrete structs with inherent methods** (the bbolt-rs sealed-trait adoption was reverted as over-engineering for the single-backend foundation). The concrete-struct signatures in §§1–6 below are therefore the authoritative public form again. Read-only enforcement is a runtime check; one private backend seam internally; `bumpalo`/type-state deferred.

## 1. Public exports

Debug/test builds additionally expose the hidden test-only `PowerFailSchedule`
and `Options::test_write_fault` for integration harnesses. Neither is a supported
release API. Normal opens never consult neighboring schedule files.

```rust
pub use crate::bucket::{Bucket, BucketStats, BucketStructure};
pub use crate::cursor::{Cursor, Entry};
pub use crate::db::{compact, DB, FreelistType, Info, OpenFileHook, Options, Stats};
pub use crate::errors::{Error, Result};
pub use crate::logger::{DefaultLogger, Logger};
pub use crate::tx::{CheckError, CheckOptions, PageInfo, Tx, TxStats, hex_kv_stringer};

/// Go-style open flags passed to `OpenFileHook` (reference `syscall` values per host).
pub mod open_flags {
    pub const O_RDONLY: i32 = 0;
    pub const O_RDWR: i32 = 2;
    pub const O_CREAT: i32 = 0o100; // Linux; 0o400 on macOS (cfg per host)
}

pub const DEFAULT_FILL_PERCENT: f64 = 0.5;
pub const MAX_KEY_SIZE: usize = 32 * 1024;
pub const MAX_VALUE_SIZE: usize = (1usize << 31) - 2;

pub type Result<T> = std::result::Result<T, Error>;

// Opt-in raw-page repair/xray surface (FR-068b, CD-15); absent without the feature.
#[cfg(feature = "surgery")]
pub mod surgery;
```

The current `DbApi`, `TxApi`, `BucketApi`, `CursorApi`, `RawDB`, `RawTx`, `RawBucket`, `RawCursor`, `NodeArena`, `NodeId`, `Node`, `Page`, page IDs, and `Byte`/`Bytes` aliases are not public API.

## 2. Type ownership, lifetime, and thread contract

- `DB` is `Clone + Send + Sync`. Clones share database state; after successful close, use through any clone returns `Error::DatabaseNotOpen`.
- `Tx`, `Bucket`, and `Cursor` are `Send + Sync`. Clones share transaction state through sound internal synchronization. The implementation documents lock ordering; public operations serialize safely rather than racing.
- A value returned by `Bucket::get` borrows its bucket. An `Entry` and its key and value borrow the cursor. Bind the handle to a local or copy the bytes to retain them independently. See [migration notes](../../unsafe.md#migrating-borrowed-reads-002).
- `Entry` value is `None` for a nested bucket and `Some(value)` for a record.
- Dropping the last handle rolls back an unfinished transaction. Managed updates commit on callback success and roll back on error or unwind. Only the manager may finish a view, update or batch. Public `commit` and `rollback` on any open managed handle return `Error::TxManaged`.
- Expected public failures return `Result::Err`; absent lookup returns `Option::None`. No expected operational public path panics; the sole direct-call parity exception is `DefaultLogger::panic`/`panicf` (and `fatal`/`fatalf` process exit) under FR-067a and Constitution VI v1.3.0.

### Default zero-copy snapshot contract

- Every committed read transaction captures an immutable mapping snapshot when it begins. `Bucket::get`, `Tx::Cursor`, `Bucket::Cursor`, and `Entry::key/value` borrow bytes directly from that snapshot. The last handle retains the mapping, file lock and reader pin even after another clone closes the transaction. No committed read path clones the mapped bytes for each record.
- The snapshot remains fixed for the transaction lifetime. A writer may create and publish a new mapping while the read transaction remains open. Existing transaction views continue to observe the metadata generation and bytes captured at begin.
- Dropping the last transaction reference to a snapshot releases that mapping generation. A read transaction never holds the database mapping lock for its lifetime, and writer remapping never waits for old readers merely because those readers retain views.
- Mapping creation is mandatory on supported platforms. Opening returns `Error::Io` (preserving the OS source) if mapping cannot be created, without exposing a partially usable database. If commit-time remapping fails, the transaction returns `Error::Io`, does not publish its metadata/freelist generation, leaves the prior committed mapping current, and rolls back transactional state. Already-open readers keep their old snapshots. There is no silent file-read fallback.

## 3. Opening and options

```rust
#[derive(Clone, Debug)]
pub struct DB { /* private */ }

#[derive(Clone, Debug)]
pub struct Options { /* private fields */ }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FreelistType {
    Array,
    HashMap,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Info {
    pub page_size: usize,
    pub mapped_bytes: usize,
}

impl Default for Options { /* timeout zero, Array freelist, OS page size */ }

impl DB {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<DB>;
    pub fn open_with<P: AsRef<Path>>(path: P, options: Options) -> Result<DB>;

    pub fn view<F>(&self, f: F) -> Result<()>
    where
        F: FnOnce(&Tx<'_>) -> Result<()>;

    pub fn update<F>(&self, f: F) -> Result<()>
    where
        F: FnOnce(&Tx<'_>) -> Result<()>;

    pub fn batch<F>(&self, f: F) -> Result<()>
    where
        F: FnMut(&Tx<'_>) -> Result<()> + Send + Sync + Clone + 'static;

    pub fn begin(&self) -> Result<Tx<'_>>;
    pub fn begin_writable(&self) -> Result<Tx<'_>>;

    pub fn close(self) -> Result<()>;
    pub fn sync(&self) -> Result<()>;
    pub fn path(&self) -> &Path;
    pub fn is_read_only(&self) -> bool;
    /// Whether the database is currently open (convenience accessor).
    pub fn is_open(&self) -> bool;
    pub fn stats(&self) -> Stats;
    pub fn info(&self) -> Info;

    pub fn no_sync(&self) -> bool;
    pub fn set_no_sync(&self, enabled: bool);
    pub fn strict_mode(&self) -> bool;
    pub fn set_strict_mode(&self, enabled: bool);
    pub fn max_batch_size(&self) -> usize;
    pub fn set_max_batch_size(&self, value: usize) -> Result<()>;
    pub fn max_batch_delay(&self) -> Duration;
    pub fn set_max_batch_delay(&self, value: Duration) -> Result<()>;
    pub fn alloc_size(&self) -> u64;
    pub fn set_alloc_size(&self, value: u64) -> Result<()>;
}

pub fn compact(dst: &DB, src: &DB, tx_max_size: u64) -> Result<()>;
```

`DB` implements `Display` as `DB<"<path>">` (matching reference `DB.String()`), and `Debug` with the same text as a documented Rust-specific adaptation (the reference `DB.GoString()` returns `bolt.DB{path:"<path>"}`). `DB::info()` reports the selected page size and the current mapping length in bytes (CD-11). `DB::strict_mode()`/`set_strict_mode` control strict-mode commits; a clean writable commit passes, while a check finding returns `Error::CheckFailed` and rolls back without publishing metadata (CD-11). Read-only databases are unaffected. `compact(dst, src, tx_max_size)` walks `src` in one read transaction, recreates buckets with sequences and `fill_percent = 1.0`, commits `dst` in batches when the accumulated key+value bytes exceed a non-zero `tx_max_size`, and returns the first error (including `BucketExists` for an existing source bucket name) after rolling back the open destination transaction.

### Option builder

```rust
impl Options {
    pub fn timeout(self, value: Duration) -> Self;
    pub fn no_grow_sync(self, enabled: bool) -> Self;
    pub fn no_freelist_sync(self, enabled: bool) -> Self;
    pub fn pre_load_freelist(self, enabled: bool) -> Self;
    pub fn freelist_type(self, value: FreelistType) -> Self;
    pub fn read_only(self, enabled: bool) -> Self;
    pub fn mmap_flags(self, value: i32) -> Self;
    pub fn initial_mmap_size(self, value: u64) -> Self;
    pub fn page_size(self, value: usize) -> Self;
    pub fn no_sync(self, enabled: bool) -> Self;
    pub fn mlock(self, enabled: bool) -> Self;
    /// Creation mode for a new database file (Unix permission bits, umask-applied).
    pub fn mode(self, value: u32) -> Self;
    /// Per-database diagnostic sink (FR-067a). When unset, engine diagnostics go to
    /// the `log` facade (`target: "boltdb"`), silent until the app installs a backend (CD-14).
    pub fn logger(self, logger: std::sync::Arc<dyn Logger>) -> Self;
    /// Caller-supplied database file opener receiving Go-style flags and the creation mode (FR-067e).
    pub fn open_file(self, hook: OpenFileHook) -> Self;
}
```

Defaults are timeout zero (wait indefinitely), no grow-sync/freelist-sync/preload/read-only/no-sync/mlock, `FreelistType::Array`, no explicit initial mapping, the host page size, the discard logger, no open hook, and creation mode `0o666` (the reference `Open(path, mode, options)` takes the mode from the caller; `Options::mode` is that parameter — FR-064, implemented by Phase 41 T356). `mode` is applied only when a new file is created, is ignored on non-Unix hosts, and never changes an existing file or the destination of `Tx::copy_file`, which preserves the source mode. `mlock` returns `Error::UnsupportedPlatform` on platforms where the pinned reference does not support it. `mmap_flags` is raw because it intentionally maps host mmap behavior.

## 4. Transaction contract

```rust
#[derive(Clone)]
pub struct Tx<'tx> { /* private */ }

impl<'tx> Tx<'tx> {
    pub fn id(&self) -> u64;
    pub fn db(&self) -> DB;
    pub fn size(&self) -> u64;
    pub fn is_writable(&self) -> bool;
    /// Raw re-open flag used by `write_to`/`copy_file` (0 = pinned snapshot; reference `Tx.WriteFlag`, FR-067d).
    pub fn write_flag(&self) -> i32;
    pub fn set_write_flag(&self, flag: i32);

    pub fn bucket(&self, name: &[u8]) -> Option<Bucket<'tx>>;
    pub fn create_bucket(&self, name: &[u8]) -> Result<Bucket<'tx>>;
    pub fn create_bucket_if_not_exists(&self, name: &[u8]) -> Result<Bucket<'tx>>;
    pub fn delete_bucket(&self, name: &[u8]) -> Result<()>;
    pub fn move_bucket(
        &self,
        child: &[u8],
        source: Option<&Bucket<'tx>>,
        destination: Option<&Bucket<'tx>>,
    ) -> Result<()>;

    pub fn cursor(&self) -> Cursor<'tx>;
    /// Iterates top-level buckets in key order, passing each bucket handle
    /// (reference parity: Go `Tx.ForEach(name, *Bucket)`).
    pub fn for_each<F>(&self, f: F) -> Result<()>
    where
        F: FnMut(&[u8], &Bucket<'tx>) -> Result<()>;

    pub fn on_commit<F>(&self, f: F)
    where
        F: FnOnce() + Send + 'tx;
    pub fn stats(&self) -> TxStats;

    pub fn commit(self) -> Result<()>;
    pub fn rollback(self) -> Result<()>;
    pub fn write_to<W: io::Write>(&self, writer: W) -> Result<()>;
    #[deprecated(since = "0.0.1", note = "use `Tx::write_to` instead")]
    pub fn copy<W: io::Write>(&self, writer: W) -> Result<()>;
    pub fn copy_file<P: AsRef<Path>>(&self, path: P) -> Result<()>;

    pub fn check(&self, options: CheckOptions) -> Vec<CheckError>;
    pub fn page(&self, id: u64) -> Result<Option<PageInfo>>;
    pub fn inspect(&self) -> BucketStructure;
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct CheckError {
    pub page_id: Option<u64>,
    pub message: String,
}

#[derive(Debug, Clone, Copy)]
pub struct CheckOptions {
    pub page_id: Option<u64>,
    pub key_to_string: fn(&[u8]) -> String,
    pub value_to_string: fn(&[u8]) -> String,
}

impl Default for CheckOptions { /* page_id None, both renderers hex_kv_stringer() */ }

pub fn hex_kv_stringer() -> fn(&[u8]) -> String;

#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub struct PageInfo {
    pub id: u64,
    pub r#type: String,
    pub count: usize,
    pub overflow_count: u32,
}
```

`Tx::check(CheckOptions)` returns every finding in encounter order with messages byte-equal to Go `Tx.Check` (default hex renderers; `page_id: Some(id)` limits the check to that page subtree; a missing loaded freelist is loaded on demand). The deprecated `Tx::copy` alias writes identical bytes to `write_to`. `Tx::page(id)` returns `TxClosed` when closed, `None` at or above the high-water mark, `FreePagesNotLoaded` without a loaded freelist, and otherwise classifies the page as `free`, `meta`, `leaf`, `branch`, or `freelist`. `Tx::inspect()` returns the recursive `BucketStructure` with root named `"root"`.

`Tx::for_each` passes the bucket handle rather than a nil value, matching the pinned reference `Tx.ForEach(name, *Bucket)`; the earlier draft `Tx::for_each_bucket` is removed because every root entry is already a bucket (constitution I: fewer entities). `Bucket::for_each_bucket` (§5) keeps the bucket-handle callback as a documented intentional superset of the reference key-only form.

`write_to` writes exactly the transaction-visible database size on success. The deprecated `copy` method is a compatibility alias with identical output (FR-066h); new code uses `write_to`. `copy_file` first rejects a destination that resolves to the database file itself. It writes a complete temporary file in the destination directory, flushes it, then atomically replaces an existing destination. Partial-write failure removes the temporary file and preserves the previous destination. Unix retains source mode; Windows uses default destination permissions. The symlink policy is: follow a symlinked parent directory, but reject a symlink at the final destination component.

`batch` coalesces concurrent callers up to `max_batch_size`; `max_batch_delay` triggers a pending batch. The callback may run more than once and must be idempotent. A callback error or unwind rolls back the grouped attempt. The same callback retries alone on the submitting thread while the remaining group commits atomically. Its caller receives the solo result or unwind. A group commit error goes to every remaining caller. Permanent side effects are safe only after `batch` returns success.

## 5. Bucket contract

```rust
#[derive(Clone)]
pub struct Bucket<'tx> { /* private */ }

impl<'tx> Bucket<'tx> {
    pub fn tx(&self) -> Tx<'tx>;
    pub fn is_writable(&self) -> bool;
    /// The bucket name (last path component; empty for the transaction root).
    pub fn name(&self) -> &[u8];
    pub fn cursor(&self) -> Cursor<'tx>;

    pub fn bucket(&self, name: &[u8]) -> Option<Bucket<'tx>>;
    pub fn create_bucket(&self, name: &[u8]) -> Result<Bucket<'tx>>;
    pub fn create_bucket_if_not_exists(&self, name: &[u8]) -> Result<Bucket<'tx>>;
    pub fn delete_bucket(&self, name: &[u8]) -> Result<()>;
    pub fn get(&self, key: &[u8]) -> Option<&[u8]>;
    pub fn put(&self, key: &[u8], value: &[u8]) -> Result<()>;
    pub fn delete(&self, key: &[u8]) -> Result<()>;

    pub fn sequence(&self) -> Result<u64>;
    pub fn set_sequence(&self, value: u64) -> Result<()>;
    pub fn next_sequence(&self) -> Result<u64>;
    pub fn fill_percent(&self) -> f64;
    pub fn set_fill_percent(&self, value: f64);
    pub fn root(&self) -> u64;
    pub fn move_bucket(&self, key: &[u8], destination: &Bucket<'tx>) -> Result<()>;
    pub fn inspect(&self) -> BucketStructure;

    pub fn for_each<F>(&self, f: F) -> Result<()>
    where
        F: FnMut(&[u8], Option<&[u8]>) -> Result<()>;
    pub fn for_each_bucket<F>(&self, f: F) -> Result<()>
    where
        F: FnMut(&[u8], &Bucket<'tx>) -> Result<()>;
    pub fn stats(&self) -> BucketStats;
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub struct BucketStructure {
    pub name: String,
    pub key_n: i64,
    pub children: Vec<BucketStructure>,
}
```

`Bucket::root()` returns the durable root page id, or zero for an inline or staged bucket. `Bucket::move_bucket(key, destination)` shares the single move implementation with `Tx::move_bucket` and follows the Go precedence: `TxClosed` when either transaction is closed, `TxNotWritable` when either is read-only, `DifferentDB` when the transactions differ, then the FR-035 move rules, with no state change on error. `Bucket::inspect()` returns a recursive `BucketStructure` naming the inspected bucket `"root"`, counting only non-bucket entries in `key_n`, and listing child buckets by key; inline and spilled buckets both work. Names decode non-UTF-8 keys with exactly one U+FFFD per invalid byte — the reference's `encoding/json` rendering — and the example CLI's `inspect` encodes the raw keys like `json.MarshalIndent` (PCV-001).

`for_each_bucket` passes the nested `Bucket` handle, an intentional superset of the reference key-only callback that avoids a re-lookup; this deviation is recorded in the 2026-12-01 clarification session. `name` is a convenience accessor for the last path component (empty for the transaction root). `get` returns `None` for a missing key or a nested bucket, preserving reference observable behavior. `put` replaces an existing record's value. `delete` returns `Ok(())` when the record is absent. Empty keys are rejected. Sequence operations are atomic with transaction commit and reject read-only mutation. `fill_percent`/`set_fill_percent` are transaction-local (not persisted; reopened and new child buckets start at `0.5`) and share one value per bucket path within a transaction (CT-6, unlike Go's per-handle field); limits clamp to `[0.1, 1.0]` when split/rebalance thresholds are computed.

`Tx::move_bucket` is the root-addressing public bucket-move operation; since CD-10 (FR-066c, Phase 42 T363) its `Bucket::move_bucket(key, &Bucket)` receiver form is the only other one, sharing the same implementation and adding the Go precedence (`TxClosed` → `TxNotWritable` → `DifferentDB` → FR-035 rules). A `None` source means the transaction root, so it moves a top-level child beneath `destination`. A `None` destination promotes `child` from `source` to the transaction root. `None` for both addresses the same root and returns `Error::SameBuckets`. The operation preserves the reference error order and maps duplicate namespace handles, identical root namespaces, missing source entries, and wrong-kind entries to `SameBuckets`, `BucketNotFound`, `IncompatibleValue`, or `BucketExists` as applicable.

## 6. Cursor and entry contract

```rust
#[derive(Clone)]
pub struct Cursor<'tx> { /* private */ }

pub struct Entry<'tx> { /* private key/value */ }

impl<'tx> Cursor<'tx> {
    pub fn bucket(&self) -> Bucket<'tx>;
    pub fn first(&self) -> Option<Entry<'_>>;
    pub fn last(&self) -> Option<Entry<'_>>;
    pub fn next(&self) -> Option<Entry<'_>>;
    pub fn prev(&self) -> Option<Entry<'_>>;
    pub fn seek(&self, key: &[u8]) -> Option<Entry<'_>>;
    pub fn delete(&self) -> Result<()>;
}

impl<'tx> Entry<'tx> {
    pub fn key(&self) -> &'tx [u8];
    pub fn value(&self) -> Option<&'tx [u8]>;
}
```

`seek` selects the nearest key greater than or equal to `key`; otherwise it reaches the end and returns `None`. `next` after the end and `prev` before the start return `None`. Cursor delete rejects a positioned nested bucket or read-only transaction. Public DB, transaction, bucket, and cursor operations use `&self`; mutation is serialized by sound internal synchronization with documented lock ordering.

## 7. Statistics contract

```rust
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Stats {
    pub tx_stats: TxStats,
    pub free_page_n: i64,
    pub pending_page_n: i64,
    pub free_alloc: i64,
    pub freelist_inuse: i64,
    pub tx_n: i64,
    pub open_tx_n: i64,
}

impl Stats {
    pub fn difference(&self, previous: &Stats) -> Stats;
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TxStats {
    pub page_count: i64,
    pub page_alloc: i64,
    pub cursor_count: i64,
    pub node_count: i64,
    pub node_deref: i64,
    pub rebalance: i64,
    pub rebalance_time_ns: i64,
    pub split: i64,
    pub spill: i64,
    pub spill_time_ns: i64,
    pub write: i64,
    pub write_time_ns: i64,
}

impl TxStats {
    pub fn difference(&self, previous: &TxStats) -> TxStats;
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BucketStats {
    pub branch_page_n: i64,
    pub branch_overflow_n: i64,
    pub leaf_page_n: i64,
    pub leaf_overflow_n: i64,
    pub key_n: i64,
    pub depth: i64,
    pub branch_alloc: i64,
    pub branch_inuse: i64,
    pub leaf_alloc: i64,
    pub leaf_inuse: i64,
    pub bucket_n: i64,
    pub inline_bucket_n: i64,
    pub inline_bucket_inuse: i64,
}

impl BucketStats {
    pub fn add(&mut self, other: BucketStats);
}
```

`difference` uses ordinary signed subtraction for counters and nanosecond fields, so out-of-order snapshots can produce negative deltas. Gauge fields (`free_page_n`, `pending_page_n`, `free_alloc`, `freelist_inuse`, `open_tx_n`) are copied from the newer snapshot rather than subtracted; copying `open_tx_n` is a documented deviation from Go `Stats.Sub`, which zeroes it. Statistics are snapshots; later commits do not mutate previously returned values.

## 8. Error contract

```rust
#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("database not open")]
    DatabaseNotOpen,
    #[error("invalid database")]
    Invalid,
    #[error("database isn't correctly mapped")]
    InvalidMapping,
    #[error("version mismatch")]
    VersionMismatch,
    #[error("checksum error")]
    Checksum,
    #[error("timeout")]
    Timeout,
    #[error("tx not writable")]
    TxNotWritable,
    #[error("tx closed")]
    TxClosed,
    TxManaged,
    #[error("database is in read-only mode")]
    DatabaseReadOnly,
    #[error("bucket not found")]
    BucketNotFound,
    #[error("bucket already exists")]
    BucketExists,
    #[error("bucket name required")]
    BucketNameRequired,
    #[error("key required")]
    KeyRequired,
    #[error("key too large")]
    KeyTooLarge,
    #[error("value too large")]
    ValueTooLarge,
    #[error("incompatible value")]
    IncompatibleValue,
    #[error("the source and target are the same bucket")]
    SameBuckets,
    #[error("the source and target buckets are in different database files")]
    DifferentDB,
    #[error("unsupported platform option")]
    UnsupportedPlatform,
    // Phase 42 (FR-066e/FR-066g): reference error values that become reachable
    // through `Tx::page` and strict-mode commits.
    #[error("free pages are not pre-loaded")]
    FreePagesNotLoaded,
    #[error("check fail: {0}")]
    CheckFailed(String),
}
```

I/O errors preserve their source through `std::io::Error`; they are not flattened to strings. Resize failures are reported as `Io` with the OS source. `FreePagesNotLoaded` is returned by `Tx::page` when the database has no loaded freelist (reference `ErrFreePagesNotLoaded`); `CheckFailed` carries the newline-joined `Tx::check` messages of a strict-mode commit (CD-11: the reference panics with the same text). The old `Io(String)`, `StackEmpty`, `Unexpected`, and `ResizeFail` variants are not public API.

## 9. Reference mapping policy

Every exported symbol of the pinned reference is classified in the generated ledger [`contracts/reference-symbols.md`](contracts/reference-symbols.md) (241 symbols: 241 `Provided`, 0 `Excluded` after Phase 43 — 209 provided / 32 excluded at Phase 42 closure; regenerated by `scripts/build-reference-symbol-ledger.py --bbolt-dir <bbolt>` and checked by `tests/reference_surface.rs`). Summary of the provided adaptations:

| Reference form | Foundation form |
|---|---|
| `Open(path, mode, options)` | `DB::open(path)` / `DB::open_with(path, options)`; the `mode` parameter is `Options::mode(u32)` (FR-064) |
| `DefaultOptions` | `Options::default()` |
| `DB.Begin(writable bool)` | `DB::begin()` (read) / `DB::begin_writable()` |
| `DB.NoSync`, `MaxBatchSize`, `MaxBatchDelay`, `AllocSize` fields | runtime accessors `DB::no_sync`/`set_no_sync`, `max_batch_size`/`set_max_batch_size`, `max_batch_delay`/`set_max_batch_delay`, `alloc_size`/`set_alloc_size` |
| `DB.NoFreelistSync`, `NoGrowSync`, `FreelistType`, `PreLoadFreelist`, `MmapFlags`, `Mlock` fields | open-time builders `Options::no_freelist_sync`, `no_grow_sync`, `freelist_type`, `pre_load_freelist`, `mmap_flags`, `mlock` |
| `Options` fields | same-named builders (`timeout`, `no_grow_sync`, `no_freelist_sync`, `pre_load_freelist`, `freelist_type`, `read_only`, `mmap_flags`, `initial_mmap_size`, `page_size`, `no_sync`, `mlock`) plus `mode` |
| `Options.String()` | `core::fmt::Debug` for `Options` |
| `FreelistArrayType` / `FreelistMapType` | `FreelistType::Array` / `FreelistType::HashMap` |
| `MaxKeySize` / `MaxValueSize` | `MAX_KEY_SIZE` / `MAX_VALUE_SIZE` |
| `TxStats` exported fields and `Get*`/`Inc*` atomic accessors | public `i64` fields (`page_count`, …, `write_time_ns`); the engine increments them internally; `TxStats::add` accumulates |
| `TxStats.Sub` / `Stats.Sub` | `TxStats::difference` / `Stats::difference` (gauge rule in §7) |
| `BucketStats` fields and `Add` | public `i64` fields and `BucketStats::add` |
| `Tx.MoveBucket(nil…)` / `Bucket.MoveBucket` | `Tx::move_bucket(child, Option<&Bucket>, Option<&Bucket>)` and `Bucket::move_bucket(key, &Bucket)` with the Go error precedence (FR-066c, Phase 42) |
| `Bucket.FillPercent` / `DefaultFillPercent` | `Bucket::fill_percent() -> f64` / `Bucket::set_fill_percent(f64)`; default `DEFAULT_FILL_PERCENT` (`0.5`), clamp `[0.1, 1.0]` at use (FR-066a, Phase 42) |
| `Bucket.Root` | `Bucket::root() -> u64` (0 for inline buckets; FR-066c, Phase 42) |
| `Tx.Inspect` / `Bucket.Inspect` → `BucketStructure` | `Tx::inspect()` / `Bucket::inspect()` → `BucketStructure { name: String, key_n: i64, children: Vec<BucketStructure> }` (FR-066d, Phase 42) |
| `Tx.Page(id)` → `*common.PageInfo`, `ErrFreePagesNotLoaded` | `Tx::page(id: u64) -> Result<Option<PageInfo>>`, `Error::FreePagesNotLoaded` (FR-066e, Phase 42) |
| `Tx.Check(opts...)` → `<-chan error`, `CheckOption`/`WithKVStringer`/`WithPageId`/`KVStringer`/`HexKVStringer` | `Tx::check(CheckOptions) -> Vec<CheckError>`; `CheckOptions { page_id: Option<u64>, key_to_string: fn(&[u8]) -> String, value_to_string: fn(&[u8]) -> String }` with `CheckOptions::page_id(Option<u64>)`, `hex_kv_stringer()` default (CD-11: vector and function pointers instead of a channel and a trait; FR-066f, Phase 42) |
| `DB.StrictMode` (panics on check failure) | `DB::strict_mode()` / `DB::set_strict_mode(bool)`; commit returns `Error::CheckFailed` and rolls back (CD-11; FR-066g, Phase 42) |
| `DB.Info` → `Info { Data uintptr, PageSize int }` | `DB::info() -> Info { page_size: usize, mapped_bytes: usize }` (CD-11; FR-066b, Phase 42) |
| `DB.String()` | `Display` for `DB`: `DB<"<path>">` (FR-066b, Phase 42) |
| `DB.GoString()` | `Debug` for `DB`: same text as `Display` (Rust-specific adaptation; reference `GoString()` returns `bolt.DB{path:"<path>"}`) (FR-066b, Phase 42) |
| `Tx.Copy(w)` (deprecated) | `Tx::copy(w)` `#[deprecated]` alias of `Tx::write_to` (FR-066h, Phase 42) |
| `Compact(dst, src, txMaxSize)` | `boltdb::compact(dst: &DB, src: &DB, tx_max_size: u64) -> Result<()>` (FR-066i, Phase 42) |
| `Logger` interface (`Debug`/`Debugf`, `Info`/`Infof`, `Warning`/`Warningf`, `Error`/`Errorf`, `Fatal`/`Fatalf`, `Panic`/`Panicf`) | `pub trait Logger: Send + Sync` — `debug`, `info`, `warning`, `error`, `fatal`, `panic` take `std::fmt::Arguments<'_>`; `debugf`, `infof`, `warningf`, `errorf`, `fatalf`, `panicf` are defaulted aliases; `is_discard()` is the reference `lg != discardLogger` guard (CD-13 FR-034 exception; FR-067a, Phase 43 T371) |
| `DefaultLogger` (`Logger` field, `EnableTimestamps`, `EnableDebug`) | `DefaultLogger::new()` (stderr) / `DefaultLogger::with_writer<W: Write + Send + 'static>(W)`, `enable_timestamps(&self)` (UTC, CD-13), `enable_debug(&self)`; `fatal`/`fatalf` exit with status 1, `panic`/`panicf` panic with the message (Rust-specific: no exported sink field; FR-067a, Phase 43 T371; direct-call-only exception in Constitution VI v1.3.0, documented with `# Process exit`/`# Panics` and never called by engine paths) |
| `Options.Logger`, `DB.Logger()` | `Options::logger(Arc<dyn Logger>)`, `DB::logger() -> Arc<dyn Logger>`; unset means the internal discard logger (FR-067a/FR-067b, Phase 43 T371) |
| Rust-specific dispatch (no reference symbol) | Unset `Options::logger` → engine diagnostics go to the `log` facade (`target: "boltdb"`; Debug/Info/Warn/Error with the reference text), so `env_logger`, `tracing` via `tracing-log`, `log4rs`, and `simplelog` integrate without an adapter and nothing is emitted without a backend; installed logger → that logger only, facade silent (CD-14, FR-067b, Phase 43 T371/T372) |
| `Tx.WriteFlag` | `Tx::write_flag() -> i32` / `Tx::set_write_flag(i32)`; non-zero flags re-open the path through `open_file` with `O_RDONLY \| flag` (FR-067d, Phase 43 T373) |
| `Options.OpenFile func(string, int, os.FileMode) (*os.File, error)` | `pub type OpenFileHook = Arc<dyn Fn(&Path, i32, u32) -> io::Result<File> + Send + Sync>` with `Options::open_file` and `boltdb::open_flags::{O_RDONLY, O_RDWR, O_CREAT}` (CD-13 FR-034 exception; FR-067e, Phase 43 T374) |
| `Tx.WriteTo` returning `(int64, error)` | `Tx::write_to` returning `Result<()>` (AF-017) |
| `Tx.CopyFile(path, mode)` | `Tx::copy_file(path)` preserving the source mode (AF-017) |
| `Cursor` methods returning `(key, value)` nil pairs | `Option<Entry<'_>>` with `Entry::value() -> Option<&'tx [u8]>` |
| `Bucket.Get` returning nil | `Option::None` |
| Expected I/O, mapping, lock, validation, transaction, bucket, or cursor failure | `Result::Err(Error)` |
| Intentional reference panic for unsupported `mlock` | `Result::Err(Error::UnsupportedPlatform)` |
| Go closure callback | Rust closure; managed transaction commit/rollback is driven by the closure result |

Empty bucket names, empty record keys, oversized keys/values, wrong bucket-kind operations, read-only mutation, stale transaction use, and incompatible locks map to the corresponding `Error` variants. `Bucket::get` returns `None` for a nested-bucket key in both writable and read-only transactions (PCA-003).

## 10. Excluded reference surface

No library symbol of the pinned bbolt v1.4.0 package is excluded: all 241 exported symbols are `Provided` (FR-065/FR-067). This section names no ledger symbol. Non-library packages—such as the reference CLI, the internal surgery tooling, and the test harnesses—are outside the public library surface and are ported outside the library ledger by the example binary, the opt-in surgery feature, and integration tests (FR-068, Phase 44). Additions to this section require a new spec-reviewed compatibility decision.


## 11. Sample shapes

### Managed write/read

```rust
db.update(|tx| {
    let users = tx.create_bucket(b"users")?;   // &self API: no `mut` binding needed
    users.put(b"alice", b"1")?;
    Ok(())
})?;

db.view(|tx| {
    let users = tx.bucket(b"users").ok_or(Error::BucketNotFound)?;
    // get returns None for a missing record (there is no KeyNotFound error);
    // propagate with your own error type, or assert presence in tests:
    let value = users.get(b"alice").expect("record alice was committed");
    assert_eq!(value, b"1");
    Ok(())
})?;
```

### Nested buckets and cursor

```rust
db.update(|tx| {
    let root = tx.create_bucket(b"spaces")?;
    root.create_bucket(b"project-a")?;
    Ok(())
})?;

db.view(|tx| {
    let spaces = tx.bucket(b"spaces").ok_or(Error::BucketNotFound)?;
    let cursor = spaces.cursor();
    while let Some(entry) = cursor.next() {
        assert!(entry.value().is_none()); // root children are nested buckets
    }
    Ok(())
})?;
```

### Manual transaction and snapshot copy

```rust
let tx = db.begin_writable()?;
let bucket = tx.create_bucket(b"counts")?;
bucket.put(b"n", b"1")?;
tx.commit()?;                              // consumes tx; live bucket handles become stale (TxClosed)

let read = db.begin()?;
let mut sink = Vec::new();
read.write_to(&mut sink)?;               // pass &mut sink to retain the buffer
read.rollback()?;
```

### Statistics and sync

```rust
let stats = db.stats();
assert_eq!(stats.open_tx_n, 0);
db.sync()?;
```

### Developer-usage notes

- **No `mut` bindings**: every public operation takes `&self` with internal serialization, so handles are bound immutably (`let bucket = …`, `let cursor = …`). `mut` is only for the caller's own buffers (e.g. `sink`).
- **Consuming commit/rollback with live handles**: `Tx`, `Bucket`, and `Cursor` are `Arc`-shared, lifetime-tagged handles — not stack borrows of the `Tx` variable. Therefore `tx.commit()`/`tx.rollback()` (which consume `tx`) compile even while bucket/cursor handles exist; those handles then return `Error::TxClosed` on use (FR-018). Implementations MUST NOT model handles as `&'tx Tx` borrows, which would block consuming commit.
- **Managed closures return `()`**: `view`/`update`/`batch` closures return `Result<()>`, so extract data by capturing an outer variable or use a manual `db.begin()` read transaction to return values directly.
- **Long-lived readers**: zero-copy read transactions retain their own mapping snapshot, so a writer's remap does not block them and they do not block remap. `Options::initial_mmap_size` remains a growth/latency optimization, not a correctness requirement for old readers.
- **Missing vs failed**: absent bucket/record/cursor position is `Option::None`; only operational failures are `Err(Error)`. There is no `KeyNotFound` variant — map `None` to a caller-defined error when propagating.
- **Close waits for active transactions**: `DB::close` atomically stops new transactions, then waits for every already-registered read or writable transaction to release before dropping the mapping and file lock. A writer waiting on the serialized writer mutex observes `Error::DatabaseNotOpen` instead of deadlocking `close`.
- **Close durability safety net**: `DB::close` fsyncs writable databases before releasing the mapping and lock, including when `no_sync` is enabled. This is an intentional Rust-side deviation from bbolt, which does not fsync in `Close`; `no_sync` affects commit-time fsyncs, not the close-time safety net. Read-only databases skip the close-time fsync because they have no dirty state and Windows rejects fsync on handles opened without write access.

## 12. Contract acceptance

- The exports and signatures above compile as public API.
- Every signature has rustdoc covering behavior, errors, transaction requirements, lifetime, and thread constraints.
- Every exported public item and every production struct under `src/` (including `pub(crate)`/private structs) and each field carries the documentation required by FR-063: exported items cover purpose plus observable behavior, errors, and transaction/lifetime/ownership/thread constraints where applicable; structs and fields cover role, invariants, units, and ownership/lifetime where applicable.
- `scripts/check-doc-comments.sh` and `tests/documentation_contract.rs` fail CI when any required documentation comment is missing, independently of the `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` warning gate (SC-033; see [contracts/documentation-coverage.md](contracts/documentation-coverage.md)).
- Every excluded item is unreachable from external crates (after Phase 43 none in the library; raw page access only under the `surgery` feature).
- `tests/cli_parity.rs` builds `examples/bbolt.rs` and compares its output with the Go CLI; `tests/surgery.rs` runs only under `--features surgery` (FR-068a/b).
- `tests/failpoint.rs` proves the debug fault hooks return `Error::Io` or recover cleanly without panics; `tests/powerfailure.rs` proves each schedule leaves an openable committed generation passing `Tx::check` (FR-068c/d).
- `tests/parity_contract.rs` fails when `parity-matrix.md` carries an `Excluded` row, a planned row, or a mapping without an existing Rust artifact, or when the conversion ledger disagrees with the 282 mapped / 0 excluded counts (FR-068e).
- Any internal storage/tree trait remains private, is limited to one future-backend seam, and cannot be implemented or named by external crates.
- Every major workflow has a compiling doctest or example.
- Existing partial code that cannot implement this contract without weakening it is replaced internally; the contract is not changed to match old code.

## 13. Implementation compatibility audit history (2026-12-01; closed 2026-12-06)

The rows below are an immutable historical audit and are **not** current gaps.
The closure sections later in this appendix supersede them with executable
evidence. Current supported deviations are limited to those listed immediately
below; no historical row may be used to justify present behavior.

### Current deviations (2026-12-06)

| Deviation | Boundary | Rationale |
|---|---|---|
| Writable-transaction `Bucket::stats` reflects staged edits. | Read transactions and untouched writable buckets walk committed pages like bbolt `Bucket.Stats`; a writable transaction with materialized/staged edits keeps live-node accounting, recorded in the parity matrix. | Preserves observable staged statistics without adding a second durable source of truth. |
| `DB::stats().freelist_inuse` is an implementation estimate when non-empty. | 0 matches Go `MemUsed()` on an empty freelist; non-empty values are the implementation's serialized freelist estimate and are recorded as a parity-matrix deviation. | Go reports heap accounting of its id sets; the Rust estimator is deterministic and allocation-free. |
| Open validates meta `root`/`freelist` page ids against the high-water mark and reserved pages. | Valid bbolt files are unaffected; a checksum-valid crafted file with out-of-range ids returns `Error::Invalid` instead of reaching a later update panic. | FR-015 requires expected malformed-file failures to be actionable errors; this is a bounded deviation from bbolt's metadata-only validation. |
| Lock timeout polling uses `FLOCK_RETRY_INTERVAL` = 5 ms. | Same `Timeout` result and lock semantics; a short timeout may observe more retries than bbolt's 50 ms `flockRetryTimeout`. | Finer polling reduces latency for short lock waits; bounded timing deviation recorded by D11. |
| `mmap_flags` exposes `MAP_POPULATE` through the portable mapping abstraction; other raw host flags are accepted but best-effort ignored. | Supported behavior is measurable: `MAP_POPULATE` is accepted on Linux, all documented option paths remain panic-free, and no unsupported flag changes the file format. | `memmap2` is the audited writable-mapping boundary and intentionally does not leak every host flag. |
| The Cargo package is `boltdb-rs`, while the importable library target is `boltdb`. | Consumers declare `boltdb-rs` and import `boltdb::DB`; supported-surface `boltdb_rs` is audited to zero. | Preserves registry identity while avoiding Rust underscore normalization in user code. |

### Historical audit scope

Read-only audit of `src/` against this contract and the pinned reference `etcd-io/bbolt @ 0d51685`.
These were the concrete public-API and internal-model deviations at review time.
Disposition follows FR-024/FR-029: **keep** format-pinned layouts, **repair** salvageable algorithms,
**replace** unsound ownership and nonconforming surface. Reuse is selective, not wholesale.

### Public surface (replace)

| Contract entry | Current code | Gap |
|---|---|---|
| §1 exports | `lib.rs` exports only `Bucket, DB, Error, Result, Tx` | Missing `Cursor, Entry, Options, FreelistType, Stats, TxStats, BucketStats, MAX_KEY_SIZE, MAX_VALUE_SIZE`; `Tx` has no public methods; `Entry` has no `key()/value()`; `Cursor` not `Clone` |
| §8 errors | `errors.rs` `Io(String)` + `Config/TxManaged/StackEmpty/CheckFailed/Unexpected` | Flatten io source; excluded variants present; `UnsupportedPlatform` missing; `PartialEq` derive blocks io payload |
| §3 options | `Options::default` timeout 30s; no builder; `open_file` field | Timeout must be 0; builder methods absent; excluded `open_file` hook present; `RawDB` batch/alloc defaults 0 vs 1000/10ms/16MiB |
| §§4–6 signatures | draft traits use `&mut self`, consuming `tx(self)/cursor(self)`, `&str` names, `get -> Option<&Bytes>` tied to `&self`, `commit/rollback(&self)` | Must be `&self` + internal serialization; `&[u8]` names; `get -> Option<&'tx [u8]>`; consuming `commit(self)/rollback(self)`; `move_bucket(Option<&Bucket>)`; `is_writable` spelling |
| §10 excluded surface | drafts expose `copy`, `page`, `inspect`, `root`, `fill_percent` | Must be unreachable externally |

### Soundness / ownership (replace)

| Contract rule | Current code | Gap |
|---|---|---|
| FR-032 / §2 `Send + Sync` | `unsafe impl Send/Sync for Tx` over `RefCell<RawTx>` + `Vec<Box<dyn Fn()>>` (`!Send`) | Unsound auto-trait assertion; replace with lock-protected shared state |
| FR-031 arena | `BucketApi::cursor` fabricates `&'tx RawBucket` from a dropped `RefCell` guard; `RawNode.bucket: *const RawBucket` | Dangling/aliasing UB; replace with transaction-owned arena + generational handles |
| FR-033 checked casting | `load_bucket/load_page/load_page_meta/Page::from_slice` cast align-1 byte buffers to align-8 structs, no length check | UB; replace whole-struct casts with bounds-checked, safe little-endian field decoding |

### Decode / algorithm arithmetic (repair)

| Reference behavior | Current code | Gap |
|---|---|---|
| branch/leaf `Key()`/`Value()` at `base+pos` | `page.rs` reads element base (key) / `base+12` (value) | `pos` offset ignored; garbage keys/values |
| freelist overflow count = first element value | `page.rs:297` casts pointer address to count; `freelist_page_ids` drops `idx` | OOB read; count slot treated as page ID |
| `node.del` exits when `!Equal` | `node.rs:341` exits when `is_eq()` | delete never removes |
| `node.read` asserts `len(key) > 0` | `node.rs:381` asserts `len == 0` | panics on every non-empty node |
| `node.size` adds `elsz` per inode | `node.rs:96` adds one extra `elsz` | premature splits |
| `splitIndex` sets `index=i` before break | `node.rs:523` sets after | split boundary off by one |
| cursor empty-page guard (signed) | `cursor.rs:307` `count()-1` on `u32` | underflow panic |
| cursor stack single borrow | `cursor.rs:300/361` `RefMut` held across nested `borrow_mut` | double-borrow panic |
| `write_inode_to_page` pointer diff | `inode.rs:201/209` `data_ptr.sub(addr)`; `todo!()` at 219 | wild pointer; dead write path |

### Model / metadata (repair)

| Contract entry | Current code | Gap |
|---|---|---|
| §7 `BucketStats` `i64` | `bucket.rs:440` `i32` | overflow past 2 GiB |
| §7 `TxStats` snapshot | `tx.rs` live `AtomicI64` + `Duration`; `sub` `todo!()`; `inc_rebalance_time` no-op | replace with plain `i64` snapshot struct |
| bucket header 16 bytes | `bucket.rs:24` `BUCKET_HEADER_SIZE = size_of::<RawBucket>()` | wrong constant; duplicate of `common/bucket.rs` owner |
| §6 `Cursor::bucket` shared | `cursor.rs:74` clones `RawBucket` into new `Arc` | detached handle |
| `DB::open` / meta selection | `db.rs` open is a no-op stub; `meta()` panics on invalid | implement open/lock/mmap; return `Err(Error::Invalid)` (FR-015/SC-006) |

### Documentation (repair)

- `README.md` example uses nonexistent `db.put/db.get` and wrong `open` arity — must compile against the real API.
- `src/lib.rs` crate doc is the copied Go package doc — must describe Rust semantics.
- `src/common/types.rs:79` asserts host page size `16384` — host-specific; assert power-of-two instead.
- `contracts/file-format.md` branch element size corrected 24 → 16 bytes (this session).
- `research.md` §3 handle thread model corrected to `Send + Sync` (this session).

**Test gap**: the 25 passing lib tests exercise only constructors/stubs; no behavioral, fixture, recovery,
cursor, model-comparison, or `Send`/`Sync` compile assertions exist yet (tasks T005/T014–T016 etc. unchecked).

### Phase 9 closure (resume review 2026-12-02)

The historical gaps above were closed by Phases 2–8. The resume audit found and
closed the remaining behavioral deviations (tasks T069–T075):

- **Freelist completeness**: commit now frees whole old data trees (leaf/branch
  /overflow, on-disk spans), deleted-bucket subtrees, the top-level root tree,
  and the old freelist page; new buckets start root=0 and moved buckets keep
  their root (no phantom pgids). Failed commits restore the pre-commit freelist
  snapshot. Verified by churn-growth/delete-reclaim tests and Go reading a
  heavily churned Rust file.
- **Reader-pinned release model**: read txs pin their txid before loading and
  unpin at close/drop; pending pages release at the next writable begin via
  `release_pending_pages` (bbolt `shared.go` port). Writable txid increments at
  begin (bbolt `tx.init`).
- **Lifecycle**: `Drop for TxState` rolls back unclosed txs (FR-039);
  `begin_writable`/`update`/`batch` on read-only DBs return `DatabaseReadOnly`;
  batch group failures propagate the actual error to every caller.
- **FR-033 mapping**: [SUPERSEDED 2026-12-06] the initial implementation copied
  from the immutable mapping under the dataref lock with file fallback. The
  current plan/spec require default transaction-owned `Arc<Mmap>` snapshots,
  zero-copy views, no file fallback, and non-blocking remap; see §2.
- **Snapshots**: `write_to` writes the current transaction metadata to page 0 and the same snapshot with transaction ID decremented by one to page 1, followed by its data pages
  (bbolt `Tx.WriteTo`), byte-stable under pinning; `copy_file` rejects
  final-component symlinks, fsyncs the temp, preserves Unix source mode, and
  cleans up on failure (FR-036).
- **Statistics**: public `TxStats` is the §7 plain-i64 snapshot shape with real
  counters; `BucketStats` is i64 with bbolt subtree semantics (`KeyN` counts
  bucket elements); `DB::stats` reports real gauges and tx accounting.

Documented intentional deviations: `DB::stats().freelist_inuse` is an implementation
estimate when non-empty (0 on an empty freelist), and writable-transaction
`Bucket::stats` reflects staged edits until commit. `TxStats::split`,
`rebalance`, and `rebalance_time_ns` are counted like the reference. Inline
buckets below the reference threshold are produced and reported. `BucketStats`
walks durable subtree pages like bbolt `Bucket.Stats` and reflects this engine's
serialized sizes.
`BucketNode` (unused inspection struct outside §1 exports) was removed per
FR-010/Occam. See docs/arch.md §7b for the statistics mapping.

### Phase 10 closure (resume audit 2026-12-02b)

- **FR-037 batch cap**: open now sets the reference defaults (max batch 1000,
  delay 10ms, alloc size 16MiB); groups are capped at `max_batch_size` with an
  immediate trigger when full; batch generations prevent double-runs; disabled
  batching (size 0) runs each caller solo.
- **§3 option behaviors**: `no_freelist_sync` writes the sentinel freelist pgid
  and skips the freelist page; open reconstructs the free set by reachability
  scan (bbolt `freepages`) and flushes a synced freelist when transitioning
  no-sync→sync. `pre_load_freelist` gates read-only freelist loading (writable
  always preloads). `mlock` pins the mapping via memmap2 on Unix and returns
  `UnsupportedPlatform` elsewhere; `mmap_flags` applies MAP_POPULATE on Linux
  via memmap2 `populate()` — other raw host flags are best-effort ignored
  (memmap2 exposes no raw-flag surface; additive evolution if needed).
- Verified: Go bbolt v1.4.0 reads a Rust `no_freelist_sync` file (scan parity).

### Phase 11 closure (wiring audit 2026-12-02c)

Historical signatures below predate the Phase 52 borrow correction in §§2, 5 and 6.

- **Cursor/Entry/Tx/Bucket contract wired**: `Tx::cursor()` (root cursor over
  top-level buckets), `Tx::db()`, `Tx`/`Bucket`/`Cursor` `Clone`,
  `Cursor::bucket()`, `Entry::key()/value()` return `'tx`-bounded views,
  `Bucket::get` returns `Option<&'tx [u8]>`. Cursors now traverse the merged
  record+bucket key order (nested-bucket entries yield `value() == None`), and
  cursor delete rejects a positioned nested bucket (`IncompatibleValue`).
  `DB::path` returns `&Path` per §3 (was `Option<PathBuf>`).
- **Single live chain**: removed the unwired parallel machinery — generational
  `NodeArena`/`Arena`/`Slot`, `Inodes`/`read_inode_from_page`, raw-pointer
  loaders (`load_page`/`load_page_meta`/`load_bucket`/`unsafe_*`),
  `allocate_pages`/`order_pages_by_id`, `WeakDb`/`Info`/`Logger`/`Ops`, dead
  `RawDB` fields and dead codec methods. FR-031's mechanism is revised to
  ordered staging + append-only `byte_arena` (invariants unchanged); internal
  shared tx state is named `RawTx` per the Raw* rule.
- **Crates/constants wired**: `bytes::BytesMut` (`OwnedPage`) now backs the
  node/meta/freelist write buffers; `DEFAULT_MAX_BATCH_SIZE`/`DELAY`/
  `ALLOC_SIZE`, `MAX_MMAP_STEP`, `MAX_MAP_SIZE`, `BUCKET_HEADER_SIZE` are used
  by the live chain instead of duplicated literals. Test-verified codec
  primitives carry targeted `#[allow(dead_code)]` justifications; the blanket
  crate-level allow was removed so future dead code stays visible.

### Observable differences from the v1.4.0 implementation

* After loading free pages 5, 6 and 8 and resetting the freelist to empty,
  both engines enumerate no free pages. Only the reference hashmap retains
  stale internal Freed entries. Rust rebuilds membership from free and
  pending pages so live pages are not marked free. This cache is private.
* When a write grows past the mapping held by an older reader, Go waits
  for that reader. Rust can publish the replacement mapping before the
  reader exits. Old views remain valid for their transaction and new readers
  see the committed data. Applications requiring ordering must synchronize
  explicitly. Holding a read transaction is not a writer barrier in Rust.

These two cases use explicit per-engine expectations in Phase 86. They do
not change the on-disk format. The pending upstream initialization-error
test is recorded separately from the executable OpenFile fault workload.
