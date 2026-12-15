# Backups, durability, and read-only mode

`boltdb-rs` uses copy-on-write pages and publishes a commit only after the new
meta page and data pages are written. A committed transaction is durable when
the normal sync path is enabled.

## What a commit means

A writable transaction writes new pages, updates the meta page, and syncs the
file. On success, readers that start afterwards see the new snapshot. On error,
the old meta page remains valid and the transaction is not published.

Two meta pages are maintained so that one valid copy is enough to recover. A
database with both meta pages invalid is rejected as `Invalid`; a checksum
failure is reported as `Checksum`.

## Durability options

```rust,no_run
use std::time::Duration;
use boltdb::{DB, Options};

let db = DB::open_with(
    "app.db",
    Options::default()
        .page_size(4096)
        .timeout(Duration::from_secs(2)),
)?;
# Ok::<(), boltdb::Error>(())
```

| Option | Use it when |
|---|---|
| `timeout` | Another process may hold the database lock. |
| `read_only` | A process only reads; writers are rejected. |
| `no_sync` | Bulk loading or disposable data. A crash can lose recent commits. |
| `no_grow_sync` | You understand the filesystem and want to skip truncate sync on growth. |
| `no_freelist_sync` | You accept a full freelist re-sync during recovery. |
| `freelist_type` | You need the hash-map freelist under heavy fragmentation. |
| `initial_mmap_size` | You want to reduce reader/writer remap interference. |
| `mlock` | You need the mapping resident on Unix. |

**Do not enable `no_sync` for normal data.** It removes the durability guarantee
that most applications expect from an ACID store.

## File locking

A database file is locked by the process that opens it. A second process opening
the same file waits until the first closes, or until `Options::timeout` expires:

```rust,no_run
use std::time::Duration;
use boltdb::{DB, Options};

let db = DB::open_with(
    "app.db",
    Options::default().timeout(Duration::from_millis(500)),
)
.expect("database is locked by another process");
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

The resulting file is a complete Bolt database and can be opened directly. The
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

**Do not use a plain `cp` on a live database file.** You can capture a torn
state. Use `write_to` or `copy_file`.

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

## Statistics

`DB::stats()`, `Tx::stats()`, and `Bucket::stats()` show freelist, transaction,
page, and tree counters. See [Statistics](statistics.md) for the fields and an
interval-measurement example.

Next: [Statistics](statistics.md).
