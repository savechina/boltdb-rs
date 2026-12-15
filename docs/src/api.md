# Public API at a glance

This page is the fast map of the public surface. It is not a substitute for
`cargo doc --open`; it is the list of types and methods you will reach for while
learning the crate.

```rust,ignore
use boltdb::{
    Bucket, BucketStats, Cursor, DB, Entry, Error, FreelistType,
    Options, Result, Stats, Tx, TxStats, MAX_KEY_SIZE, MAX_VALUE_SIZE,
};
```

## Core types

| Type | Purpose |
|---|---|
| `DB` | Owns the database file, mapping, lock, and transaction entry points. |
| `Options` | Builder for page size, read-only mode, timeout, durability, freelist, and mmap. |
| `Tx` | A read-only or writable transaction. Holds the transaction lifetime. |
| `Bucket` | A named, ordered namespace of records and nested buckets. |
| `Cursor` | Positioned traversal over one bucket in byte-key order. |
| `Entry` | One cursor position: `key()` plus `value()` (`None` for a nested bucket). |
| `Stats` | Database-wide statistics snapshot. |
| `TxStats` | Per-transaction counters. |
| `BucketStats` | Page, tree, and inline-storage statistics for a bucket subtree. |
| `Error` | Expected operational errors; `Result<T>` is `std::result::Result<T, Error>`. |

## `DB`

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

## `Options`

All options are chainable and return `Self`:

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
```

| Option | Default | Notes |
|---|---|---|
| `page_size` | OS page size | Use `4096` for fixtures shared with Go. |
| `read_only` | `false` | Mutations fail with `DatabaseReadOnly`. |
| `timeout` | `Duration::ZERO` | File-lock wait; zero means wait forever. |
| `no_sync` | `false` | Skips commit `fsync`; not for normal durable workloads. |
| `no_grow_sync` | `false` | Skips truncate sync when growing. |
| `no_freelist_sync` | `false` | Skips freelist sync; recovery may re-sync. |
| `pre_load_freelist` | `false` | Loads free pages during open. |
| `freelist_type` | `Array` | `Array` or `HashMap`. |
| `initial_mmap_size` | `0` | Initial mapping bytes. |
| `mmap_flags` | `0` | OS-specific flags. |
| `mlock` | `false` | Unix only; locks mapped pages in memory. |

`FreelistType::Array` is compact and predictable. `FreelistType::HashMap` is
faster when the freelist is heavily fragmented.

## `Tx`

```rust,ignore
tx.id() -> u64
tx.db() -> DB
tx.is_writable() -> bool
tx.cursor() -> Cursor<'_>
tx.stats() -> TxStats
tx.size() -> u64
tx.write_to(writer) -> Result<()>
tx.copy_file(path) -> Result<()>
tx.on_commit(callback)

tx.create_bucket(name) -> Result<Bucket<'_>>
tx.create_bucket_if_not_exists(name) -> Result<Bucket<'_>>
tx.bucket(name) -> Option<Bucket<'_>>
tx.delete_bucket(name) -> Result<()>
tx.for_each(|name, bucket| { ... }) -> Result<()>
tx.move_bucket(child, source, dest) -> Result<()>

tx.commit() -> Result<()>       // consumes tx
tx.rollback() -> Result<()>     // consumes tx
```

`create_bucket` fails with `BucketExists` if the name is already present.
`create_bucket_if_not_exists` is the idempotent form.

`write_to` writes exactly `tx.size()` bytes. `copy_file` writes a temporary
file and atomically replaces the destination.

## `Bucket`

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

bucket.sequence() -> Result<u64>
bucket.set_sequence(u64) -> Result<()>
bucket.next_sequence() -> Result<u64>
bucket.stats() -> BucketStats
```

A nested bucket appears as a record whose value is absent. `for_each` gives you
`Option<&[u8]>`; `None` means "this key is a child bucket".

## `Cursor` and `Entry`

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

## Statistics

`DB::stats()` returns `Stats`:

- `tx_stats: TxStats`
- `free_page_n`, `pending_page_n`, `free_alloc`, `freelist_inuse`
- `tx_n`, `open_tx_n`

`Tx::stats()` returns `TxStats` with counters such as `page_count`,
`page_alloc`, `cursor_count`, `node_count`, `node_deref`, `split`, `spill`,
`write`, and their timing fields.

`Bucket::stats()` returns `BucketStats` with `branch_page_n`, `leaf_page_n`,
`key_n`, `depth`, allocation/in-use byte counts, `bucket_n`, and inline-bucket
counters.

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

| Variant | Typical cause |
|---|---|
| `Io` | Underlying file, mapping, or write failure. |
| `DatabaseNotOpen` | Use after `close`. |
| `Invalid`, `InvalidMapping`, `VersionMismatch`, `Checksum` | Not a valid or compatible Bolt file. |
| `Timeout` | File lock was not acquired before `Options::timeout`. |
| `TxNotWritable`, `DatabaseReadOnly` | Write attempted on a read-only tx/database. |
| `TxClosed` | Commit/rollback or use after the transaction closed. |
| `BucketNotFound`, `BucketExists`, `BucketNameRequired` | Bucket lifecycle errors. |
| `KeyRequired`, `KeyTooLarge`, `ValueTooLarge` | Record size validation. |
| `IncompatibleValue` | Bucket/value kind mismatch. |
| `SameBuckets`, `DifferentDB` | Invalid `move_bucket` request. |
| `UnsupportedPlatform` | Unsupported option such as `mlock` on this platform. |

## Ownership rules

- `DB`, `Tx`, `Bucket`, and `Cursor` are `Send + Sync`.
- A `Tx` is single-threaded in practice: do not share one transaction across
  threads without external locking.
- `get`, `for_each`, `Entry::key`, and `Entry::value` borrow the transaction.
  Copy into `Vec<u8>` if the data must outlive the closure.
- A read transaction pins an immutable mapping snapshot for its lifetime. Keep
  read transactions short, especially while a writer is active.

Next: [Transactions](transactions.md).
