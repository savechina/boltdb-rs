# boltdb-rs

`boltdb-rs` is a pure-Rust embedded key/value store modeled on
[etcd-io/bbolt](https://github.com/etcd-io/bbolt) (BoltDB). It keeps one
database in one file on disk, supports ACID transactions, nested buckets,
ordered cursors, and hot backups.

The file format is compatible with **bbolt v1.4.0**. A database written by Go
bbolt can be opened by `boltdb-rs`, and a database written by `boltdb-rs` can be
opened by Go bbolt.

## The 60-second version

Add the crate:

```toml
[dependencies]
boltdb-rs = "0.0.1"
```

Import it as `boltdb`:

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

Run it and the program prints:

```text
hello = world
```

The same file can be opened again on the next run; the write was committed when
the `update` closure returned `Ok(())`.

## Why use it

- **Embedded**: no server, no network protocol, no separate process.
- **Single file**: copy the database file for a consistent backup.
- **ACID**: writers are serialized, readers see a stable snapshot.
- **Ordered**: keys are byte-sorted, so cursors and range scans are cheap.
- **bbolt-compatible**: existing bbolt v1.4.0 files and tooling remain usable.
- **Rust-native**: `Result`, `Option`, lifetimes, and `Send + Sync` handles.

## What this guide covers

The guide is organized for the fastest path from "install" to "use it in an
application":

1. [Getting started](getting-started.md) builds a working program.
2. [Public API at a glance](api.md) maps every public type and method.
3. [Workload fit and platform limits](limits.md) records when the engine fits,
   where it does not, and the bbolt caveats that matter in production.
4. [Transactions](transactions.md), [buckets](buckets.md), and
   [cursors](cursors.md) cover the daily API.
5. [Backups and durability](durability.md) covers commits, locks, snapshots,
   and read-only mode.
6. [Runnable examples](examples.md) lists the complete example catalog,
   including direct bbolt mappings and multi-step workflows.
7. [Compatibility](compatibility.md) records the pinned bbolt version and the
   supported claim boundary.
8. [Troubleshooting](troubleshooting.md) maps common errors to fixes.

## Requirements

- Rust 1.85 or newer for the library (`cargo check --lib --all-features`).
- The repository's full test suite uses a newer stable toolchain because the
  Shuttle test dependency requires Rust 1.87+.
- Unix is the primary target for file locking and `mlock`; see
  [compatibility](compatibility.md) for platform notes.

## Reference material

- Upstream Go documentation: <https://pkg.go.dev/go.etcd.io/bbolt>
- Upstream bbolt README: <https://github.com/etcd-io/bbolt>
- Local API docs: run `cargo doc --open` in the repository.

The rest of this book assumes you know Rust and have used a key/value store
before. No prior bbolt experience is required.

Next: [Getting started](getting-started.md).
