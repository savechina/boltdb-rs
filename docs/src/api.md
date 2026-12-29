# Public API at a glance

This page is the complete map of the public surface. If a type, method, or
constant is not listed here, it is not public API. This is not a substitute for
`cargo doc --open`; it is the list of types and methods you will reach for
while learning the crate. Task-focused walkthroughs for checks, logging,
compaction, and surgery live in
[Diagnostics, logging, and repair](diagnostics.md).

```rust,ignore
use boltdb::{
    Bucket, BucketStats, BucketStructure, CheckError, CheckOptions, Cursor, DB,
    DefaultLogger, Entry, Error, FreelistType, Info, Logger, MAX_KEY_SIZE,
    MAX_VALUE_SIZE, OpenFileHook, Options, PageInfo, Result, Stats, Tx, TxStats,
    compact, hex_kv_stringer, open_flags,
};
```

This is the complete public export list of the library crate. One more surface
is feature-gated: the `surgery` Cargo feature enables the `boltdb::surgery`
module (see [surgery below](#the-surgery-feature)).

## Core types

| Type | Purpose |
|---|---|
| `DB` | Owns the database file, mapping, lock, and transaction entry points. Use this to open, close, and run transactions. |
| `Options` | Builder for page size, read-only mode, timeout, durability, freelist, mmap, file mode, logging, and the open hook. Configure before opening. |
| `Tx` | A read-only or writable transaction. Holds the transaction lifetime. Use `db.update` or `db.view` for managed transactions, or `db.begin` for manual control. |
| `Bucket` | A named, ordered namespace of records and nested buckets. Use this to read, write, and organize keys. |
| `Cursor` | Positioned traversal over one bucket in byte-key order. Use this for range scans and ordered iteration. |
| `Entry` | One cursor position: `key()` plus `value()` (`None` for a nested bucket). |
| `Stats` | Database-wide statistics snapshot. Use this to monitor free pages, transaction counts, and allocation. |
| `TxStats` | Per-transaction counters. Use this to measure page allocations, cursor operations, and commit timing. |
| `BucketStats` | Page, tree, and inline-storage statistics for a bucket subtree. Use this to profile bucket structure. |
| `BucketStructure` | Recursive structure snapshot from `Tx::inspect`/`Bucket::inspect`. Use this for diagnostics and testing. |
| `PageInfo` | Page id, type, element count, and overflow count from `Tx::page`. Use this for low-level inspection. |
| `CheckError` | One finding from `Tx::check`: optional page id plus message. Use this to report consistency problems. |
| `CheckOptions` | Starting page id and key/value renderers for `Tx::check`. Configure before running a check. |
| `Info` | Page size and mapping length from `DB::info`. Use this to inspect the database layout. |
| `Logger` | Pluggable diagnostic sink trait. Implement this to capture engine diagnostics. |
| `DefaultLogger` | Built-in stderr logger implementing `Logger`. Use this for simple logging. |
| `OpenFileHook` | `Arc<dyn Fn(&Path, i32, u32) -> io::Result<File> + Send + Sync>` opener installed through `Options::open_file`. Use this to customize file opening. |
| `FreelistType` | `Array` or `HashMap` freelist backend selector. Choose `HashMap` for better performance under fragmentation. |
| `Error` | Expected operational errors; `Result<T>` is `std::result::Result<T, Error>`. Match on variants to handle specific failures. |

## Free functions and modules

```rust,ignore
compact(dst, src, tx_max_size) -> Result<()>   // rebuild src into dst
hex_kv_stringer() -> fn(&[u8]) -> String       // default check renderer
open_flags::{O_RDONLY, O_RDWR, O_CREAT}        // Go-style flags for hooks
```

`compact` is documented in [Diagnostics, logging, and repair](diagnostics.md#compaction).
`hex_kv_stringer` renders bytes as lowercase hex and is the default
`CheckOptions` key/value renderer. The `open_flags` constants are the Go-style
flag values handed to an `OpenFileHook`.

## `DB`

Use `DB` to open a database file, run transactions, and manage the database
lifecycle. Most applications open once at startup and close at shutdown.

```rust,ignore
DB::open(path) -> Result<DB>
DB::open_with(path, options) -> Result<DB>

db.path() -> &Path
db.is_open() -> bool
db.is_read_only() -> bool
db.sync() -> Result<()>
db.close() -> Result<()>

db.begin() -> Result<Tx<'_>>                 // read-only, manual
db.begin_writable() -> Result<Tx<'_>>        // writable, manual
db.view(|tx| { ... }) -> Result<()>          // managed read-only
db.update(|tx| { ... }) -> Result<()>        // managed writable
db.batch(|tx| { ... }) -> Result<()>         // coalesced writable

db.stats() -> Stats
db.info() -> Info                            // page_size + mapped_bytes
db.logger() -> Arc<dyn Logger>               // installed or discard logger
db.strict_mode() -> bool
db.set_strict_mode(bool)
db.no_sync() -> bool
db.set_no_sync(bool)
db.max_batch_size() -> usize
db.set_max_batch_size(usize) -> Result<()>
db.max_batch_delay() -> Duration
db.set_max_batch_delay(Duration) -> Result<()>
db.alloc_size() -> u64
db.set_alloc_size(u64) -> Result<()>
```

`view` commits nothing and always rolls back. `update` commits on `Ok` and rolls
back on `Err`. `batch` may run its closure more than once, so the closure must
be idempotent.

`DB` implements `Display` as `DB<"path">`, and `Debug` forwards to it.
`DB::info` returns the selected page size and the current mapping length in
bytes; `DB::logger` returns the per-database logger or the internal discard
logger when none was installed. Strict mode makes writable commits run the
consistency check before committing; see
[strict mode](diagnostics.md#strict-mode).

## `Options`

Use `Options` to configure the database before opening. All options are
chainable and return `Self`. Most applications start with `Options::default()`
and change only a few settings.

```rust,ignore
Options::default()
    .page_size(4096)
    .read_only(false)
    .timeout(Duration::from_secs(1))
    .no_sync(false)
    .no_grow_sync(false)
    .no_freelist_sync(false)
    .pre_load_freelist(false)
    .freelist_type(FreelistType::Array)
    .initial_mmap_size(0)
    .mmap_flags(0)
    .mlock(false)
    .mode(0o666)
    .logger(Arc::new(DefaultLogger::new()))
    .open_file(hook)
```

| Option | Default | Notes |
|---|---|---|
| `page_size` | OS page size | Page size in bytes. **Only applies when creating a new file.** Once the file exists, the page size is read from the file's meta pages and cannot be changed. Use `4096` for fixtures shared with Go bbolt. |
| `read_only` | `false` | Opens without write access. Mutations fail with `DatabaseReadOnly`. Useful for backups or read-only replicas. |
| `timeout` | `Duration::ZERO` | File-lock wait time. Zero means wait forever. Set a timeout when multiple processes might open the same file. |
| `no_sync` | `false` | Skips `fsync` after commits. Faster, but a crash can lose recent commits. Use only for bulk loads where you can afford to redo the work. |
| `no_grow_sync` | `false` | Skips the `fsync` when growing the file. Faster file growth, but a crash during growth may leave the file in an inconsistent state. |
| `no_freelist_sync` | `false` | Skips syncing the freelist. Faster commits, but recovery may need a full database re-sync. |
| `pre_load_freelist` | `false` | Loads free pages during open. Writable opens always preload the freelist, so this only affects read-only opens. |
| `freelist_type` | `Array` | `Array` is compact and predictable. `HashMap` is faster when the freelist is heavily fragmented. |
| `initial_mmap_size` | `0` | Initial memory-mapped size in bytes. Reserves address space without growing the file. Must be a multiple of the page size. |
| `mmap_flags` | `0` | OS-specific memory-mapping flags. On Linux, `MAP_POPULATE` pre-faults the mapping. Other flags are best-effort. |
| `mlock` | `false` | Locks the memory mapping in physical memory on Unix. Prevents paging but requires sufficient RAM and privileges. |
| `mode` | `0o666` | Unix permission bits for a newly created file. The process umask still applies, existing files keep their mode, and non-Unix hosts ignore the value. |
| `logger` | unset | Installs an `Arc<dyn Logger>`. When unset, diagnostics go to the `log` facade at target `"boltdb"`. See [logging](diagnostics.md#logging). |
| `open_file` | unset | Installs an `OpenFileHook` that receives the path, Go-style open flags, and creation mode. Use this to customize file opening. See [file-open hooks](diagnostics.md#write-flags-and-file-open-hooks). |

See [logging](diagnostics.md#logging) and
[file-open hooks](diagnostics.md#write-flags-and-file-open-hooks) for `logger`
and `open_file` behavior.

## `Tx`

Use `Tx` to read or write data within a transaction. Transactions are the unit
of work in boltdb-rs: every read and write happens inside a transaction.

```rust,ignore
tx.id() -> u64
tx.db() -> DB
tx.is_writable() -> bool
tx.cursor() -> Cursor<'_>
tx.stats() -> TxStats
tx.size() -> u64
tx.write_to(writer) -> Result<()>
tx.copy(writer) -> Result<()>          // deprecated alias of write_to
tx.copy_file(path) -> Result<()>
tx.on_commit(callback)

tx.create_bucket(name) -> Result<Bucket<'_>>
tx.create_bucket_if_not_exists(name) -> Result<Bucket<'_>>
tx.bucket(name) -> Option<Bucket<'_>>
tx.delete_bucket(name) -> Result<()>
tx.for_each(|name, bucket| { ... }) -> Result<()>
tx.move_bucket(child, source, dest) -> Result<()>

tx.check(CheckOptions) -> Vec<CheckError>
tx.page(id) -> Result<Option<PageInfo>>
tx.inspect() -> BucketStructure

tx.write_flag() -> i32
tx.set_write_flag(i32)

tx.commit() -> Result<()>       // consumes tx
tx.rollback() -> Result<()>     // consumes tx
```

`create_bucket` fails with `BucketExists` if the name is already present.
`create_bucket_if_not_exists` is the idempotent form.

`write_to` writes exactly `tx.size()` bytes. `copy_file` writes a temporary
file and atomically replaces the destination. `copy` is the deprecated
reference-compatible alias of `write_to`; prefer `write_to`.

`check`, `page`, and `inspect` are the read-only introspection surface;
see [Diagnostics, logging, and repair](diagnostics.md). `write_flag` and
`set_write_flag` control how the next `write_to`/`copy_file` re-opens the
database path; the default `0` streams the pinned snapshot.

### Moving buckets from a transaction

`tx.move_bucket(child, source, dest)` moves the child bucket named `child`
from `source` into `dest`. `None` for either side means the transaction root:

```rust,ignore
tx.move_bucket(b"archive", None, Some(&parent))?   // root into parent
tx.move_bucket(b"archive", Some(&from), None)?     // from into root
tx.move_bucket(b"archive", Some(&from), Some(&to))?  // between two buckets
```

`None` on either side means the transaction root; passing `None` for both
sides names the same bucket.

**Error order:** `TxClosed`, `TxNotWritable`, `DifferentDB`, then source checks
(`BucketNotFound` if the child does not exist in the source, `IncompatibleValue`
if the child is a record rather than a bucket), then `SameBuckets` (also when
the destination is inside the moved bucket's subtree), then destination
conflicts (`IncompatibleValue` if a record with that name exists in the
destination, `BucketExists` if a bucket with that name already exists).

**Any error from `move_bucket` should be treated as transaction-fatal.**
Validation failures and destination conflicts leave the source unchanged, but
any error from a move should trigger a rollback or rely on `db.update`
auto-rollback. Do not continue using the transaction after a move error.

## `Bucket`

Use `Bucket` to read, write, and organize keys within a transaction. Buckets
are the primary namespace for your data.

```rust,ignore
bucket.name() -> &[u8]
bucket.is_writable() -> bool
bucket.tx() -> Tx<'_>

bucket.put(key, value) -> Result<()>
bucket.get(key) -> Option<&[u8]>
bucket.delete(key) -> Result<()>
bucket.cursor() -> Cursor<'_>

bucket.for_each(|key, value| { ... }) -> Result<()>
bucket.for_each_bucket(|name, bucket| { ... }) -> Result<()>

bucket.create_bucket(name) -> Result<Bucket<'_>>
bucket.create_bucket_if_not_exists(name) -> Result<Bucket<'_>>
bucket.bucket(name) -> Option<Bucket<'_>>
bucket.delete_bucket(name) -> Result<()>

bucket.root() -> u64
bucket.move_bucket(key, dst) -> Result<()>
bucket.inspect() -> BucketStructure
bucket.fill_percent() -> f64
bucket.set_fill_percent(f64)

bucket.sequence() -> Result<u64>
bucket.set_sequence(u64) -> Result<()>
bucket.next_sequence() -> Result<u64>
bucket.stats() -> BucketStats
```

A nested bucket appears as a record whose value is absent. `for_each` gives you
`Option<&[u8]>`; `None` means "this key is a child bucket".

`root` is the bucket's root page id, or `0` for an inline or uncommitted bucket
that has no durable root page yet. `fill_percent` returns this bucket path's
transaction-local split/rebalance fill percentage (`0.5` for new and reopened
handles). Splits clamp the setting to `[0.1, 1.0]`. Rebalancing uses
the value passed to `set_fill_percent`. The setting is temporary and handles for the
same bucket path in one transaction share it.

`inspect` returns a `BucketStructure` naming this bucket `"root"` and nested
buckets by key in key order; `key_n` counts only non-bucket entries.

### Moving buckets from a bucket

`bucket.move_bucket(key, dst)` moves the child bucket `key` out of `bucket`
and into `dst`, applying the same error precedence as `Tx::move_bucket`:

```rust,ignore
bucket.move_bucket(b"archive", &other)?;
```

Both forms are public; `Tx::move_bucket` addresses the source and destination
by optional bucket handles, while `Bucket::move_bucket` starts from an existing
handle. See the error order and transaction-fatal note in
[Tx::move_bucket](#moving-buckets-from-a-transaction).

## `Cursor` and `Entry`

Use `Cursor` for range scans and ordered iteration over a bucket. Cursors are
positioned: you move them with `first`, `last`, `next`, `prev`, and `seek`,
then read the current `Entry`.

```rust,ignore
cursor.bucket() -> Bucket<'_>
cursor.first() -> Option<Entry<'_>>
cursor.last() -> Option<Entry<'_>>
cursor.next() -> Option<Entry<'_>>
cursor.prev() -> Option<Entry<'_>>
cursor.seek(key) -> Option<Entry<'_>>
cursor.delete() -> Result<()>

entry.key() -> &[u8]
entry.value() -> Option<&[u8]>
```

`seek` lands on the first key greater than or equal to the requested key.
`Entry::value()` is `None` for a nested-bucket entry.

## Logging surface

Use `Logger` to capture engine diagnostics. Implement this trait to route
messages to your own logging system, or use `DefaultLogger` for simple stderr
output.

```rust,ignore
trait Logger: Send + Sync {
    debug, error, info, warning, fatal, panic      // required
    debugf, errorf, infof, warningf, fatalf, panicf // defaulted aliases
    is_discard() -> bool                            // default false
}

DefaultLogger::new() -> DefaultLogger
DefaultLogger::with_writer<W: Write + Send + 'static>(writer: W) -> DefaultLogger
DefaultLogger::enable_timestamps(&self)
DefaultLogger::enable_debug(&self)
```

`fatal` terminates the process and `panic` panics. **boltdb-rs itself never
calls these methods.** They exist for direct-call compatibility with bbolt's
logger API. Engine code paths emit debug, info, and error diagnostics. See
[logging](diagnostics.md#logging) for dispatch rules.

## Statistics

Use statistics to monitor database health and performance. `DB::stats()` gives
you a database-wide snapshot; `Tx::stats()` gives you per-transaction counters;
`Bucket::stats()` gives you bucket-level structure.

`DB::stats()` returns `Stats`:

- `tx_stats: TxStats`
- `free_page_n`, `pending_page_n`, `free_alloc`, `freelist_inuse`
- `tx_n`, `open_tx_n`

`Tx::stats()` returns `TxStats` with counters such as `page_count`,
`page_alloc`, `cursor_count`, `node_count`, `node_deref`, `rebalance`,
`rebalance_time_ns`, `split`, `spill`, `spill_time_ns`, `write`, and
`write_time_ns`. The rebalance counters are incremented during the commit
rebalance pass.

`Bucket::stats()` returns `BucketStats` with `branch_page_n`, `leaf_page_n`,
`key_n`, `depth`, allocation/in-use byte counts, `bucket_n`, and inline-bucket
counters. `BucketStats::add(&mut self, other)` sums two snapshots field by
field and keeps the larger `depth`.

Both `Stats` and `TxStats` expose `difference(previous)` for interval
measurement. Counters are signed, so an out-of-order snapshot can produce a
negative difference.

## Limits and constants

```rust,ignore
MAX_KEY_SIZE   = 32_768
MAX_VALUE_SIZE = (1 << 31) - 2
```

Keys must be non-empty. A key that is too large returns `KeyTooLarge`; a value
that is too large returns `ValueTooLarge`.

## Errors

Match on `Error` variants to handle specific failures. `Error` is not
`PartialEq` because the `Io` payload is not comparable; use `matches!` in
tests.

| Variant | Typical cause |
|---|---|
| `Io` | Underlying file, mapping, or write failure. |
| `DatabaseNotOpen` | Use after `close`. |
| `Invalid`, `InvalidMapping`, `VersionMismatch`, `Checksum` | Not a valid or compatible boltdb-rs file. |
| `Timeout` | File lock was not acquired before `Options::timeout`. |
| `TxNotWritable`, `DatabaseReadOnly` | Write attempted on a read-only tx/database. |
| `TxClosed` | Commit/rollback or use after the transaction closed. |
| `FreePagesNotLoaded` | `Tx::page` on a database with no loaded freelist (a read-only open without `pre_load_freelist`). |
| `BucketNotFound`, `BucketExists`, `BucketNameRequired` | Bucket lifecycle errors. |
| `KeyRequired`, `KeyTooLarge`, `ValueTooLarge` | Record size validation. |
| `IncompatibleValue` | Bucket/value kind mismatch. |
| `SameBuckets`, `DifferentDB` | Invalid `move_bucket` request. |
| `CheckFailed` | Strict-mode commit check failed; carries the newline-joined finding messages. |
| `UnsupportedPlatform` | Unsupported option such as `mlock` on this platform. |

## The surgery feature

**Warning:** The surgery feature provides raw-page helpers that can corrupt a
database if used incorrectly. Always work on copies of the database file, and
run consistency checks after surgery. See
[Diagnostics, logging, and repair](diagnostics.md#the-surgery-feature) for
safe usage patterns.

The `surgery` Cargo feature adds the `boltdb::surgery` module: raw-page repair
helpers (`copy_page`, `revert_meta_page`, `clear_page`, `clear_page_elements`,
`freelist_abandon`, `freelist_rebuild`, `meta_validate`,
`meta_validate_reasons`, `meta_update`) and `surgery::xray` navigation
(`find_paths_to_key`, `find_paths_to_key_bucket`, `dump_page`). It is not part
of the default build; see
[Diagnostics, logging, and repair](diagnostics.md#the-surgery-feature).

## Ownership rules

- `DB`, `Tx`, `Bucket`, and `Cursor` are `Send + Sync`.
- A `Tx` is single-threaded in practice: do not share one transaction across
  threads without external locking.
- `get`, `for_each`, `Entry::key`, and `Entry::value` borrow the transaction.
  Copy into `Vec<u8>` if the data must outlive the closure.
- A read transaction pins an immutable mapping snapshot for its lifetime. Keep
  read transactions short, especially while a writer is active.

Next: [Transactions](transactions.md).
