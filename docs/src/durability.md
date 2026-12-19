# Backups, durability, and read-only mode

Writes in boltdb-rs never overwrite live data in place. Every commit writes new
pages and then updates a small meta page that points at the new state. This is
called copy-on-write. If a failure happens before the meta page pointer flips,
the old data stays intact. By default, every commit flushes data to disk before
returning (fsync), so committed writes survive a crash or power loss.

## What a commit does

A writable transaction allocates new pages for the changed data, writes them to
the file, and then updates one of the two meta pages to point at the new root.
On success, readers that start afterwards see the new snapshot. On error, the
old meta page is still valid and the transaction is not visible.

Two meta pages are kept so that one valid copy is enough to recover. A database
where both meta pages are invalid is rejected as `Invalid`. A checksum failure
on a meta page is reported as `Checksum`.

## Durability options

```rust,no_run
use std::time::Duration;
use boltdb::{DB, Options};

let db = DB::open_with(
    "app.db",
    Options::default()
        .page_size(4096)
        .mode(0o640)
        .timeout(Duration::from_secs(2)),
)?;
# Ok::<(), boltdb::Error>(())
```

| Option | Use it when |
|---|---|
| `timeout` | Another process may hold the database lock. |
| `read_only` | A process only reads; writers are rejected. |
| `mode` | A newly created database file needs specific Unix permission bits. The umask still applies, and existing files keep their mode. |
| **`no_sync`** | **Bulk loading or disposable data. A crash can lose recent commits. Do not enable for normal data.** |
| `no_grow_sync` | Skip the flush after the file grows. Leave off unless you know your filesystem guarantees durability without it. |
| `no_freelist_sync` | You accept a full freelist re-sync during recovery. |
| `freelist_type` | You need the hash-map freelist under heavy fragmentation. |
| `initial_mmap_size` | You want to reduce reader/writer remap interference. |
| `mlock` | You need the mapping resident on Unix. |

The `logger` and `open_file` options install diagnostics and file-opening
hooks. Most users leave `write_flag` at zero. See
[Diagnostics](diagnostics.md#write-flags-and-file-open-hooks).

## File locking

A database file is locked by the process that opens it. A second process opening
the same file waits until the first closes, or until `Options::timeout` expires:

```rust,no_run
use std::time::Duration;
use boltdb::{DB, Options};

let db = DB::open_with(
    "app.db",
    Options::default().timeout(Duration::from_millis(500)),
)?;
# let _ = db;
```

Without a timeout, the open call waits indefinitely. Use a timeout in services
so startup failure is observable.

## Hot backups with `write_to`

`Tx::write_to` writes a consistent snapshot of exactly `tx.size()` bytes. Run it
in a read-only transaction so normal readers and writers continue.

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;

    let tx = db.begin()?;
    let mut bytes = Vec::with_capacity(tx.size() as usize);
    tx.write_to(&mut bytes)?;
    tx.rollback()?;

    std::fs::write("app.backup.db", &bytes)?;
    db.close()
}
```

The resulting file is a complete database file and can be opened directly. The
snapshot is consistent even while other transactions commit.

For a file-to-file copy with a temporary file and atomic replace, use
`Tx::copy_file`:

```rust,no_run
let tx = db.begin()?;
tx.copy_file("app.backup.db")?;
tx.rollback()?;
```

`copy_file` rejects copying the source database onto itself and rejects a
symlink at the final destination component.

**Do not use a plain `cp` on a live database file.** You can capture a
half-written file. Use `write_to` or `copy_file`.

Both snapshot exports honor `Tx::write_flag()`, which is zero by default. With
zero, the snapshot is read from the pinned mapping and stays stable even if
later commits advance the file. A non-zero flag re-opens the database path
read-only with that raw flag and streams the data pages from that descriptor
instead. Set it with `tx.set_write_flag(flag)` before taking the snapshot.
See [Diagnostics](diagnostics.md#write-flags-and-file-open-hooks).

## Restoring a backup

To restore from a backup:

1. Stop all writers (close the database or stop the process).
2. Verify the backup with `cargo run --example bbolt -- check backup.db` or by
   opening it and reading a few keys.
3. Replace the live database file with the verified backup, or open the backup
   directly because it is a normal database file.
4. Restart the service and confirm your application reads the expected keys.

## Read-only mode

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default().read_only(true))?;

    db.view(|tx| {
        let users = tx.bucket(b"users").expect("users");
        println!("{:?}", users.get(b"alice"));
        Ok(())
    })?;

    // db.update(...) would return Error::DatabaseReadOnly.
    db.close()
}
```

Read-only mode is useful for inspection tools, replicas, and processes that must
never mutate the file. It still takes a shared lock on Unix.

## Closing and syncing

`DB::close` consumes the handle and releases the file. `DB::sync` flushes the
database to disk explicitly. Dropping the last handle also closes the underlying
file, but explicit `close()` makes the error path visible:

```rust,no_run
let db = DB::open("app.db")?;
# db.update(|_tx| Ok(()))?;
db.sync()?;
db.close()?;
```

Next: [Statistics](statistics.md).
