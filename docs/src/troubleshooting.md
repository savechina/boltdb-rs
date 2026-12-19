# Troubleshooting

Start with the error variant. Most failures are expected operational states, not
bugs.

## Error quick reference

| Error | Cause | Fix |
|---|---|---|
| `Io` | A file operation failed. The wrapped `std::io::Error` has the details. | Read the inner I/O error for permissions, disk space, or device details. |
| `DatabaseNotOpen` | The database was used before `open` or after `close`. | Open the database first, or keep the handle inside the open lifetime. |
| `Timeout` | Another process holds the database lock. | Close the other handle or set `Options::timeout`. |
| `BucketNotFound` | You opened or deleted a bucket that does not exist. | Create it first, or check `tx.bucket(name)` / `parent.bucket(name)`. |
| `BucketExists` | `create_bucket` was called for an existing bucket. | Use `create_bucket_if_not_exists`. |
| `BucketNameRequired` | Empty bucket name. | Use a non-empty name. |
| `KeyRequired` | Empty key passed to `put` or `delete`. | Use a non-empty key. |
| `KeyTooLarge` | Key exceeds 32 KiB. | Shorten the key or use a hash/prefix scheme. |
| `ValueTooLarge` | Value exceeds 2 GiB - 2. | Store large blobs outside the database or split them. |
| `TxNotWritable` | Write attempted in a read-only transaction. | Use `db.update`, `db.begin_writable`, or a mutable `Tx`. |
| `DatabaseReadOnly` | Database opened with `read_only(true)`. | Reopen without read-only mode to write. |
| `TxClosed` | A mutating operation on a bucket or cursor after commit/rollback. Reads (`get`, cursor movement) return `None` instead. | Keep the handle inside the transaction; recreate it later. |
| `Invalid` | Both meta pages are invalid, or the file is not a boltdb-rs database. | Verify the file is a database; restore a backup. |
| `VersionMismatch` | File was created by an incompatible bbolt version. | Open it with the matching bbolt version or migrate it. |
| `Checksum` | Meta page checksum failed. | Restore from a known-good backup. |
| `FreePagesNotLoaded` | `Tx::page` was called without a loaded freelist. | Open with `pre_load_freelist(true)` (writable transactions always load it), then retry. |
| `InvalidMapping` | The file could not be mapped correctly. | Check file size, permissions, and platform support. |
| `CheckFailed` | Strict mode found consistency problems during a commit. | Run `tx.check(CheckOptions::default())` to see the findings. The last good commit is still intact. |
| `IncompatibleValue` | Bucket/value kind mismatch. For example, trying to create a bucket where a value already exists, or treating a child bucket as a plain value. | Check `cursor`/`for_each` entries: `value` is `None` for a child bucket. |
| `SameBuckets` | `move_bucket` source and destination are the same. | Move to a different namespace. |
| `DifferentDB` | `move_bucket` crossed database handles. | Move only within one `Tx`. |
| `UnsupportedPlatform` | A platform-only option such as `mlock` was used. | Remove the option on this platform. |

## "Bucket not found" on startup

Do not assume buckets exist just because the database file exists. Provision
them idempotently:

```rust,no_run
db.update(|tx| {
    tx.create_bucket_if_not_exists(b"users")?;
    tx.create_bucket_if_not_exists(b"events")?;
    Ok(())
})?;
```

Use `tx.bucket(name)` when a missing bucket is a legitimate state, and
`expect`/error only when the bucket is an invariant.

## "Timeout" when opening

Another process has the file lock. Either close the other handle or choose a
bounded timeout:

```rust,no_run
use std::time::Duration;
use boltdb::{DB, Options};

let db = DB::open_with(
    "app.db",
    Options::default().timeout(Duration::from_secs(1)),
)?;
```

If two copies of your service run at once, they cannot both open the same file
for writing. Use one writer process or separate files.

## Missing key versus empty value

```rust,no_run
assert_eq!(bucket.get(b"missing"), None);
assert_eq!(bucket.get(b"empty"), Some(b"".as_slice()));
```

Do not use `unwrap_or_default()` when the difference matters; it collapses both
cases into an empty slice.

## Compiler error: value does not live long enough

This does not compile because the value borrows `tx`:

```rust,ignore
let value = db.view(|tx| {
    let bucket = tx.bucket(b"users").expect("users");
    bucket.get(b"alice") // cannot escape the closure
})?;
```

Copy the bytes before the transaction closes. A manual read transaction makes
the owned result explicit:

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open("app.db")?;

    let tx = db.begin()?;
    let value = tx
        .bucket(b"users")
        .and_then(|users| users.get(b"alice").map(|bytes| bytes.to_vec()));
    tx.rollback()?;

    assert_eq!(value.as_deref(), Some(b"one".as_slice()));
    db.close()
}
```

`view` and `update` return `Result<()>`, so they cannot return a borrowed value.
For most code, keep the work inside the closure and return owned `Vec<u8>` or
decoded structs.

## Read transaction blocks a writer

A read transaction pins its mapping snapshot. A writer may need to replace the
mapping, so keep read transactions short:

- read only the keys/values you need;
- copy data out and return;
- avoid sleeping, network calls, or user input inside `view`;
- do not open a read transaction inside a writable transaction.

## Batch callback ran twice

`db.batch` may retry the whole group. Keep the callback idempotent:

```rust,no_run
db.batch(|tx| {
    let events = tx.bucket(b"events").expect("events");
    events.put(b"event:1", b"processed")?; // idempotent overwrite
    Ok(())
})?;
```

Do not append to an external `Vec` or increment an external counter unless the
write is keyed and safe to repeat.

## Database file keeps growing

Deleting records frees pages inside the database; the file does not shrink
automatically. Reuse is tracked by the freelist. Monitor:

```rust,no_run
let stats = db.stats();
println!(
    "free={} pending={} freelist_inuse={}",
    stats.free_page_n, stats.pending_page_n, stats.freelist_inuse
);
```

For long-running workloads with heavy churn, consider `FreelistType::HashMap`
and occasional compaction: open a fresh destination database and run
`boltdb::compact(&dst, &src, 0)` to rewrite the data without free space, then
close both files and swap them. A non-zero third argument bounds each
destination transaction. See
[Diagnostics: Compaction](diagnostics.md#compaction).

## A commit succeeded but data is missing after a crash

Check whether the database was opened with `no_sync(true)` or
`no_freelist_sync(true)`. Those options trade durability for speed. Normal
durable workloads should use the defaults.

On Linux, ext4 fast commit in kernels 5.10 through 5.16 has known crash
consistency issues. Use kernel 5.17 or newer, or disable ext4 fast commit, for
durable workloads. See [Workload fit and limits](limits.md).

## Checking a database file

If you suspect corruption or want to verify a backup, run the built-in
consistency check:

```sh
cargo run --example bbolt -- check <file>
```

This walks every page and reports structural problems. You can also call
`tx.check(CheckOptions::default())` from code. See
[Diagnostics: Consistency checks](diagnostics.md#consistency-checks).

## Still stuck

Collect:

- the exact `Error` variant and message;
- the bbolt version that created the file;
- `DB::stats()` output;
- whether the process uses `no_sync`, `read_only`, or a custom `timeout`;
- the smallest reproducer.

Then compare against the mapping table in
[bbolt compatibility](compatibility.md) and the API map in
[Public API at a glance](api.md).
