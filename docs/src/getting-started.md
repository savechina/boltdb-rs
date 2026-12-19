# Getting started

This tutorial builds a tiny program that stores and reads a value, then reopens
the same database to prove the write was durable. It takes about five minutes.

## What you'll need

- Rust 1.85 or newer.
- Cargo.
- A writable directory for the database file.

## Step 1: Create a project

```sh
cargo new bolt-hello
cd bolt-hello
cargo add boltdb-rs@0.0.1
```

If you prefer editing `Cargo.toml` directly:

```toml
[dependencies]
boltdb-rs = "0.0.1"
```

The package name is `boltdb-rs`, but the library import path is `boltdb`. That
is intentional: dependency resolution and Rust API spelling are separate.

## Step 2: Write the first program

Replace `src/main.rs` with:

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("hello.db", Options::default())?;

    db.update(|tx| {
        let greetings = tx.create_bucket_if_not_exists(b"greetings")?;
        greetings.put(b"hello", b"world")?;
        Ok(())
    })?;

    db.view(|tx| {
        let greetings = tx.bucket(b"greetings").expect("greetings bucket");
        let value = greetings.get(b"hello").expect("hello key");
        println!("hello = {}", String::from_utf8_lossy(value));
        Ok(())
    })?;

    db.close()
}
```

What happens:

1. `DB::open_with` creates `hello.db` if it does not exist and opens it.
2. `update` starts a writable transaction. It commits when the closure returns
   `Ok(())` and rolls back if it returns `Err`.
3. `create_bucket_if_not_exists` is safe to call on every run.
4. `view` starts a read-only transaction that sees the committed state.
5. `get` returns `None` for a missing key and `Some(&[])` for an empty value.
6. `close` releases the file handle and lock.

## Step 3: Run it

```sh
cargo run
```

Expected output:

```text
hello = world
```

Run it a second time. The output is the same, and the value is read from the
existing file rather than recreated in memory.

## Step 4: Open, write, read, close

Now the same flow, shortened. `DB::open(path)` uses `Options::default()`, so
you can skip the options builder when you do not need to change anything:

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open("app.db")?;          // defaults
    db.update(|tx| {
        tx.create_bucket_if_not_exists(b"users")?
            .put(b"alice", b"1")?;
        Ok(())
    })?;
    db.view(|tx| {
        let users = tx.bucket(b"users").expect("users");
        assert_eq!(users.get(b"alice"), Some(b"1".as_slice()));
        Ok(())
    })?;
    db.close()
}
```

### Options you might change

Most applications start with `Options::default()` and only change a few
settings. Here are the four options beginners reach for most often:

| Option | Default | What it does |
|---|---|---|
| `read_only(bool)` | `false` | Opens without write access. Mutating transactions return `DatabaseReadOnly`. Useful for backups or read-only replicas. |
| `timeout(Duration)` | zero | Waits this long for the cross-process file lock. Zero waits forever. Set a timeout when multiple processes might open the same file. |
| `no_sync(bool)` | `false` | Skips `fsync` after commits. Faster, but a crash can lose recent commits. Use only for bulk loads where you can afford to redo the work. |
| `mode(u32)` | `0o666` | Unix permission bits for a newly created database file. The process umask still applies, existing files keep their mode, and non-Unix hosts ignore the value. |

Reads go through a memory-mapped view of the file, so the operating system
handles caching and paging. See
[How a database file works](introduction.md#how-a-database-file-works) for the
mental model.

For the full list of options, including freelist, mmap, logging, and file-open
hooks, see [Options in the API reference](api.md#options).

### A common explicit configuration

A typical production setup might set a lock timeout and choose the HashMap
freelist for better performance under fragmentation:

```rust,no_run
use std::time::Duration;
use boltdb::{DB, FreelistType, Options};

let options = Options::default()
    .timeout(Duration::from_secs(2))
    .freelist_type(FreelistType::HashMap);

let db = DB::open_with("app.db", options)?;
# Ok::<(), boltdb::Error>(())
```

**Note:** `page_size` only applies when creating a new database file. Once the
file exists, the page size is read from the file's meta pages and cannot be
changed. If you need a specific page size for compatibility with Go bbolt
fixtures, set it on the first open.

## Step 5: Keep values alive correctly

Values returned by `get`, `for_each`, and cursors borrow the transaction:

```rust,no_run
db.view(|tx| {
    let users = tx.bucket(b"users").expect("users");
    let name = users.get(b"alice").expect("alice");
    let owned = name.to_vec(); // copy if it must outlive the closure
    println!("{}", String::from_utf8_lossy(&owned));
    Ok(())
})?;
```

If you need to return data from a transaction, return owned `Vec<u8>` values or
decode into your own structs inside the closure.

## What you built

You now have a working `boltdb-rs` program that:

- creates and opens a database file,
- creates a bucket and writes a key/value pair,
- reads committed data in a separate transaction,
- closes the database cleanly.

Next: [Public API at a glance](api.md), then
[Transactions](transactions.md) and [Buckets and records](buckets.md).
