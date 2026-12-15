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

The same flow in four lines of API:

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

`DB::open(path)` uses `Options::default()`. `DB::open_with(path, options)` is
the builder form when you need to change one of these:

| Option | Default | What it does |
|---|---|---|
| `page_size(usize)` | OS page size | Overrides the database page size. Use `4096` when creating fixtures shared with Go tests. |
| `read_only(bool)` | `false` | Opens without write access; mutating transactions return `DatabaseReadOnly`. |
| `timeout(Duration)` | zero | Waits this long for the cross-process file lock. Zero waits forever. |
| `no_sync(bool)` | `false` | Skips `fsync` after commits. Fast, but a crash can lose recent commits. Bulk-load only. |
| `no_grow_sync(bool)` | `false` | Skips the truncate sync when growing the file. |
| `no_freelist_sync(bool)` | `false` | Skips syncing the freelist; recovery may need a full database re-sync. |
| `pre_load_freelist(bool)` | `false` | Loads free pages while opening. Writers always load them. |
| `freelist_type(FreelistType)` | `Array` | `Array` is compact; `HashMap` is faster under fragmentation. |
| `initial_mmap_size(u64)` | `0` | Reserves an initial mapping size in bytes. |
| `mmap_flags(i32)` | `0` | Passes OS mmap flags, for example `MAP_POPULATE`. |
| `mlock(bool)` | `false` | Locks the mapping in memory on Unix. |

A common explicit configuration:

```rust,no_run
use std::time::Duration;
use boltdb::{DB, FreelistType, Options};

let options = Options::default()
    .page_size(4096)
    .timeout(Duration::from_secs(2))
    .freelist_type(FreelistType::HashMap);

let db = DB::open_with("app.db", options)?;
# Ok::<(), boltdb::Error>(())
```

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
