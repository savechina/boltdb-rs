# boltdb-rs

`boltdb-rs` is a pure-Rust embedded key/value store. It is a port of
[etcd-io/bbolt](https://github.com/etcd-io/bbolt), the Go library that
succeeded the original BoltDB project. This crate implements bbolt's API and
file format, so databases written by Go bbolt can be opened by `boltdb-rs`, and
databases written by `boltdb-rs` can be opened by Go bbolt.

The file format is compatible with **bbolt v1.4.0**. That is the version we
guarantee compatibility with.

**What "embedded" and "ACID" mean here:** the database runs inside your
process (no server, no network), and every transaction either completes fully
or rolls back. With the default sync settings, a committed write survives a
crash or power loss, and an interrupted write leaves the previous committed
state intact.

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

## How a database file works

A boltdb-rs database is a single file on disk. Understanding a few core ideas
makes the rest of the API click:

**Pages.** The file is divided into fixed-size blocks called pages, typically
4096 bytes each. Every piece of data, every bucket, every index lives in one or
more pages.

**B+tree.** Keys within a bucket are kept sorted in a tree of pages. A
**B+tree** is a balanced tree where all the actual records live at the leaves,
and internal pages hold only keys and pointers. This makes range scans and
ordered iteration fast.

**Meta pages.** The first two pages of the file are meta pages. They point to
the current root of the tree and track the transaction ID. Every commit writes
a new meta page, alternating between the two, so there is always a valid
snapshot on disk.

**Freelist.** When pages are no longer needed, they go on a freelist instead of
being deleted. The file does not shrink; freed pages are reused by future
writes. This keeps the file layout stable and avoids costly reorganization.

**Memory mapping (mmap).** Reads go through a memory-mapped view of the file.
The operating system maps the file into your process's address space, so
reading a key feels like reading from memory. The OS handles paging data in and
out of the file.

**Pin.** A read transaction captures a snapshot of the database at a specific
point in time. That snapshot is "pinned": the memory mapping stays valid and
unchanged for the lifetime of the transaction, even if another thread or
process writes new data. When the transaction ends, the pin is released.

These ideas come from bbolt. boltdb-rs implements them in Rust with the same
file format, so the two are interchangeable.

## Why use it

- **Embedded**: no server, no network protocol, no separate process.
- **Single file**: back it up with `write_to` or `copy_file`, or copy the file while no writer is active.
- **ACID**: writers are serialized, readers see a stable snapshot.
- **Ordered**: keys are byte-sorted, so cursors and range scans are cheap.
- **bbolt-compatible**: existing bbolt v1.4.0 files and tooling remain usable.
- **Rust-native**: `Result`, `Option`, lifetimes, and `Send + Sync` handles.

## Where to start

This guide is organized for different paths:

- **New to boltdb-rs?** Start with [Getting started](getting-started.md). It
  builds a working program in five minutes.
- **Migrating from Go bbolt?** Read
  [bbolt compatibility and migration](compatibility.md) for API differences and
  error mapping, then skim [Public API at a glance](api.md) to see the Rust
  spelling.
- **Choosing boltdb-rs for a project?** Check
  [Workload fit and platform limits](limits.md) to see when the engine fits and
  where it does not.
- **Debugging or diagnosing issues?** See
  [Diagnostics, logging, and repair](diagnostics.md) for consistency checks,
  strict mode, compaction, logging, and the `surgery` feature. Then
  [Troubleshooting](troubleshooting.md) maps common errors to fixes.

The rest of the guide covers the daily API in depth:
[Transactions](transactions.md), [Buckets and records](buckets.md),
[Cursors](cursors.md), [Backups and durability](durability.md),
[Statistics](statistics.md), and [Runnable examples](examples.md).

## Requirements

- Rust 1.85 or newer for the library.
- Unix is the primary target for file locking and `mlock`; see
  [compatibility](compatibility.md) for platform notes.

The repository's full test suite uses a newer stable toolchain because the
Shuttle test dependency requires Rust 1.87+. That does not affect applications
using the crate.

## Reference material

- Upstream Go documentation: <https://pkg.go.dev/go.etcd.io/bbolt>
- Upstream bbolt README: <https://github.com/etcd-io/bbolt>
- Global architecture and design record: <https://github.com/savechina/boltdb-rs/blob/master/docs/arch.md>
- Go-to-Rust migration notes: <https://github.com/savechina/boltdb-rs/blob/master/docs/migration.md>
- Local API docs: run `cargo doc --open` in the repository.

The rest of this book assumes you know Rust and have used a key/value store
before. No prior bbolt experience is required.

Next: [Getting started](getting-started.md).
