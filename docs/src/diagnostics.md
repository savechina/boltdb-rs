# Diagnostics, logging, and repair

This chapter covers the tools you reach for when something is not working as
expected: inspecting what is inside a database file, running a consistency
check, shrinking a bloated file after heavy deletes, routing engine log
messages, hooking the file-open path, and repairing a damaged file with raw
page surgery. Most applications never need the surgery or hook features. If
your database opens, reads, and writes correctly, you can skip straight to
[Runnable examples](examples.md).

## Looking at a database

### Database info

`DB::info` reports the selected page size and the current mapping length in
bytes. It never fails, and it works on open and closed handles (a closed
database reports `mapped_bytes` as `0`). `DB` itself implements `Display` as
`DB<"path">`:

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;

    let info = db.info();
    println!("page_size={} mapped_bytes={}", info.page_size, info.mapped_bytes);
    println!("{db}"); // Display: DB<"app.db">

    db.close()
}
```

### Page information

A boltdb-rs file is divided into fixed-size **pages** (typically 4096 bytes).
Pages hold metadata, key-value data (leaf pages), B+tree routing entries
(branch pages), or the **freelist** (a list of pages that are no longer in use
and can be reused). `Tx::page(id)` classifies one page:

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    let tx = db.begin()?;

    // Page ids 0 and 1 are the meta pages.
    match tx.page(2)? {
        Some(info) => println!(
            "page {} type={} items={} overflow={}",
            info.id, info.r#type, info.count, info.overflow_count
        ),
        None => println!("page 2 does not exist in this file"),
    }

    tx.rollback()?;
    db.close()
}
```

`PageInfo` fields are `id`, `r#type` (`"free"`, `"meta"`, `"leaf"`, `"branch"`,
or `"freelist"`), `count` (leaf/branch elements or freelist count), and
`overflow_count`. Behavior and errors:

- `Err(TxClosed)` when the transaction is closed.
- `Ok(None)` when `id` is at or beyond the last page in the file.
- `Err(FreePagesNotLoaded)` when the database has no loaded freelist, which
  happens on a read-only open without `Options::pre_load_freelist`.
- Otherwise the classified page header.

### Structure inspection

`Tx::inspect` and `Bucket::inspect` return a `BucketStructure`: the bucket
name (the inspected root is `"root"`), `key_n` counting only non-bucket
entries, and `children` in key order.

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    db.update(|tx| {
        let users = tx.create_bucket_if_not_exists(b"users")?;
        users.put(b"alice", b"1")?;
        users.create_bucket_if_not_exists(b"pending")?;
        Ok(())
    })?;

    db.view(|tx| {
        let structure = tx.inspect();
        println!(
            "{}: {} keys, {} child buckets",
            structure.name,
            structure.key_n,
            structure.children.len()
        );
        for child in &structure.children {
            println!("  {} ({} keys)", child.name, child.key_n);
        }

        let users = tx.bucket(b"users").expect("users");
        let subtree = users.inspect();
        println!("users subtree: {} keys", subtree.key_n);
        Ok(())
    })?;

    db.close()
}
```

### Root page and fill percent

`Bucket::root` returns the bucket's root page id, or `0` for an inline or
staged bucket with no durable root page yet. `Bucket::fill_percent` reads the
transaction-local split/rebalance threshold (new and reopened handles report
`0.5`); `Bucket::set_fill_percent` stores a value that is clamped to
`[0.1, 1.0]` when thresholds are applied. The value is not persisted, and
handles for the same bucket path in one transaction share it:

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    db.view(|tx| {
        let users = tx.bucket(b"users").expect("users");
        println!("root page: {}", users.root());
        println!("fill percent: {}", users.fill_percent());
        Ok(())
    })?;

    db.update(|tx| {
        let users = tx.bucket(b"users").expect("users");
        users.set_fill_percent(0.9);
        assert_eq!(users.fill_percent(), 0.9);
        Ok(())
    })?;

    db.close()
}
```

## Consistency checks

**What `Tx::check` does.** It walks every page in the database and verifies
four things:

1. Every page is reachable from a meta page or the freelist. No page is
   silently lost.
2. No page is claimed by two different owners. No page is reused twice.
3. Keys are sorted within every leaf and branch page.
4. The freelist matches the actual file contents (pages marked free really are
   free, and pages in use are not marked free).

It returns every finding in encounter order. If the list is empty, the
database is consistent.

```rust,no_run
use boltdb::{CheckOptions, DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    db.view(|tx| {
        let findings = tx.check(CheckOptions::default());
        if findings.is_empty() {
            println!("OK");
        }
        for finding in &findings {
            match finding.page_id {
                Some(id) => println!("page {id}: {}", finding.message),
                None => println!("{}", finding.message),
            }
        }
        Ok(())
    })?;

    db.close()
}
```

`CheckOptions` fields:

| Field | Default | Meaning |
|---|---|---|
| `page_id` | `None` | Start at this page id instead of the whole tree from the root. |
| `key_to_string` | `hex_kv_stringer` | Renderer used for keys in messages. |
| `value_to_string` | `hex_kv_stringer` | Renderer used for values in messages. |

`hex_kv_stringer()` returns the default renderer, which encodes bytes as
lowercase hex. `CheckError` carries `page_id: Option<u64>` and
`message: String`, and implements `Display` by writing the message.

**Compatibility note.** Check messages match the format produced by Go bbolt
v1.4.0 `Tx.Check`. See [bbolt compatibility](compatibility.md) for the full
compatibility claim.

### Strict mode

Strict mode makes every writable commit run that same checker after writing the
new data and before the commit becomes visible:

```rust,no_run
use boltdb::{DB, Error, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    assert!(!db.strict_mode());
    db.set_strict_mode(true);

    let result = db.update(|tx| {
        let b = tx.create_bucket_if_not_exists(b"data")?;
        b.put(b"k", b"v")?;
        Ok(())
    });

    match result {
        Ok(()) => println!("committed"),
        Err(Error::CheckFailed(messages)) => {
            // Newline-joined finding messages; the prior committed
            // generation stays readable.
            eprintln!("check failed:\n{messages}");
        }
        Err(other) => return Err(other),
    }

    db.close()
}
```

A failed check returns `Error::CheckFailed` with the finding messages joined
by newlines and leaves the prior committed state readable. Read-only databases
are unaffected by strict mode. See the API map for
[`strict_mode`/`set_strict_mode`](api.md#db).

## Compaction

**When to use it.** Your database file grew large after inserting and then
deleting many keys. The deleted space is marked free inside the file but the
file itself does not shrink. Compaction copies only the live data into a fresh
destination file, which is typically much smaller.

`compact(dst, src, tx_max_size)` rebuilds `src` into `dst`:

```rust,no_run
use boltdb::{compact, DB, Options};

fn main() -> boltdb::Result<()> {
    let src = DB::open_with("source.db", Options::default())?;
    let dst = DB::open_with("dest.db", Options::default())?;

    // Commit the destination every 64 MiB of accumulated key+value bytes;
    // 0 means a single destination transaction.
    compact(&dst, &src, 64 * 1024 * 1024)?;

    src.close()?;
    dst.close()
}
```

Behavior and caveats:

- It walks `src` in one read transaction, visiting buckets and records in
  sorted key order (the same order that `for_each` would visit them), then
  recreates them in `dst` with sequences preserved and `fill_percent = 1.0`.
- When a non-zero `tx_max_size` would be exceeded, it commits the open
  destination transaction and starts a new one.
- On error, the open destination transaction rolls back while batches already
  committed to `dst` remain; a destination bucket that already exists fails
  with `BucketExists`.
- The durable file format is unchanged; both databases stay ordinary boltdb-rs
  files.

## Logging

### The `Logger` trait

An installed `Logger` receives engine diagnostics directly. The required
methods take pre-built `fmt::Arguments`, so an implementation controls its own
layout:

```rust,ignore
trait Logger: Send + Sync {
    fn debug(&self, args: fmt::Arguments<'_>);
    fn error(&self, args: fmt::Arguments<'_>);
    fn info(&self, args: fmt::Arguments<'_>);
    fn warning(&self, args: fmt::Arguments<'_>);
    fn fatal(&self, args: fmt::Arguments<'_>); // exits the process
    fn panic(&self, args: fmt::Arguments<'_>);  // panics with the message

    // Defaulted aliases retained for bbolt v1.4.0 compatibility:
    fn debugf(&self, args: fmt::Arguments<'_>) { ... }
    fn errorf(&self, args: fmt::Arguments<'_>) { ... }
    fn infof(&self, args: fmt::Arguments<'_>) { ... }
    fn warningf(&self, args: fmt::Arguments<'_>) { ... }
    fn fatalf(&self, args: fmt::Arguments<'_>) { ... }
    fn panicf(&self, args: fmt::Arguments<'_>) { ... }

    fn is_discard(&self) -> bool { false }
}
```

`fatal` and `panic` exist for bbolt v1.4.0 interface compatibility:
`DefaultLogger` exits with status 1 after writing a `FATAL:` line, and panics
after writing the message. Engine paths never call `fatal` or `panic`.

### `DefaultLogger`

```rust,no_run
use std::sync::Arc;
use boltdb::{DB, DefaultLogger, Logger, Options};

fn main() -> boltdb::Result<()> {
    // Writes "LEVEL: message" lines to stderr; timestamps and debug
    // output are off until enabled.
    let stderr_logger = DefaultLogger::new();
    stderr_logger.enable_timestamps(); // UTC "YYYY/MM/DD HH:MM:SS " prefix
    stderr_logger.enable_debug();      // emit debug-level lines
    let logger: Arc<dyn Logger> = Arc::new(stderr_logger);

    // Capture output instead of writing to stderr:
    let captured = DefaultLogger::with_writer(Box::new(std::io::sink()));
    let captured: Arc<dyn Logger> = Arc::new(captured);

    let db = DB::open_with(
        "app.db",
        Options::default().logger(logger.clone()),
    )?;

    // Returns the installed logger, or the internal discard logger.
    let installed: Arc<dyn Logger> = db.logger();
    assert!(!installed.is_discard());
    let _ = captured;

    db.close()
}
```

### Dispatch rules

- An installed logger with `is_discard() == false` receives every engine
  message and nothing reaches the `log` facade.
- When no per-database logger is installed (or the installed logger reports
  `is_discard`), messages are forwarded to the Rust `log` facade at target
  `"boltdb"`, where they stay silent until the application installs a backend
  such as `env_logger` or `tracing-log`.
- `DefaultLogger` gates debug-level lines behind `enable_debug`. When no
  logger is installed, the engine consults the `log` facade's level filter
  before formatting debug messages; an installed non-discard logger always
  receives them.

## Write flags and file-open hooks

Most applications never change these settings. The defaults work for every
common case. This section is here so you can understand what the knobs do when
you encounter them in bbolt code or need a non-standard file-open behavior.

### `Tx::write_flag` / `Tx::set_write_flag`

The write flag is a per-transaction value that controls how `Tx::write_to`
(and therefore `Tx::copy_file`, which calls `write_to`) opens the database
file:

- `0` (the default) streams the transaction's **pinned snapshot** exactly as
  committed. A pinned snapshot is the memory-mapped view of the database that
  was captured when the transaction started; it does not change even if another
  writer commits.
- A non-zero value re-opens the database path read-only with that raw flag and
  streams the live data pages through a bounded heap staging buffer. On
  Windows, after invoking the opener, it reads through the already-locked
  database handle because mandatory file locks reject a fresh read handle.

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    let tx = db.begin()?;
    assert_eq!(tx.write_flag(), 0);
    tx.set_write_flag(0); // default: stream the pinned snapshot
    let mut snapshot = Vec::new();
    tx.write_to(&mut snapshot)?;
    tx.rollback()?;
    db.close()
}
```

On Unix, the raw flag bits are passed to the file opener as custom flags. On
non-Unix hosts the default opener ignores the raw bits and opens the path
read-only; install an `OpenFileHook` if the flag must be honored there.

### `Options::open_file` and `open_flags`

`OpenFileHook` is `Arc<dyn Fn(&Path, i32, u32) -> std::io::Result<File> + Send + Sync>`.
The hook receives the path, Go-style open flags, and creation mode:

```rust,no_run
use std::path::Path;
use std::sync::Arc;
use boltdb::{DB, OpenFileHook, Options, open_flags};

fn main() -> boltdb::Result<()> {
    let hook: OpenFileHook = Arc::new(|path: &Path, flags: i32, mode: u32| {
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        if flags & open_flags::O_RDWR != 0 {
            options.write(true);
        }
        if flags & open_flags::O_CREAT != 0 {
            options.create(true);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(mode);
        }
        options.open(path)
    });

    let db = DB::open_with("app.db", Options::default().open_file(hook))?;
    db.close()
}
```

Flag and mode behavior:

- `open_flags::O_RDONLY` is `0`, `open_flags::O_RDWR` is `2`, and
  `open_flags::O_CREAT` is `0x200` on BSD-derived hosts and `0o100` elsewhere,
  matching Go's constants.
- Opening the database passes `O_RDONLY` for a read-only open, or
  `O_RDWR | O_CREAT` for a writable open, with `Options::mode` as the
  creation mode (default `0o666`; the process umask still applies).
- The write-flag re-open path passes `O_RDONLY | flag` with mode `0`.
- When no hook is installed, the built-in `OpenOptions` path is used
  unchanged; on non-Unix hosts it ignores raw flag bits.

Errors from the open path are logged as open failures and returned as
`Error::Io`. Errors from the write-flag re-open path are returned as
`Error::Io`.

## The `bbolt` CLI example

`examples/bbolt.rs` ports the bbolt inspection CLI over the public library. It
is an example target, not a shipped binary:

```sh
cargo run --example bbolt -- info my.db
cargo run --example bbolt -- stats my.db
cargo run --example bbolt -- check my.db            # --from-page starts at a page id
cargo run --example bbolt -- inspect my.db
cargo run --example bbolt -- buckets my.db
cargo run --example bbolt -- keys my.db users
cargo run --example bbolt -- get my.db users alice
cargo run --example bbolt -- pages my.db
cargo run --example bbolt -- page my.db 3
cargo run --example bbolt -- page-item my.db 3 0
cargo run --example bbolt -- dump my.db 2
cargo run --example bbolt -- compact -o dst.db src.db
cargo run --example bbolt -- bench
cargo run --example bbolt -- version
```

The top-level commands are `version`, `bench`, `buckets`, `check`, `compact`,
`dump`, `get`, `info`, `keys`, `help`, `page`, `pages`, `page-item`, `stats`,
`inspect`, and `surgery`. The `check` subcommand opens the file read-only with
`pre_load_freelist(true)` so `Tx::page`-style freelist data and the checker are
available. No CLI product is shipped with the crate, and repair tooling stays
outside the default library surface.

## The surgery feature

> **Warning: surgery edits raw pages and can corrupt a database.** Always work
> on a copy of the database file, never on the original. After any surgery
> operation, run `Tx::check` (or the CLI `check` subcommand) to verify the
> result. See [Consistency checks](#consistency-checks) above.

The `surgery` Cargo feature compiles `src/surgery.rs`, which confines raw page
reads and writes. Callers operate on a database file opened for exclusive use
and must run the consistency check afterwards:

```toml
[dependencies]
boltdb-rs = { version = "0.0.1", features = ["surgery"] }
```

```rust,ignore
use std::path::Path;
use boltdb::surgery;

fn main() -> boltdb::Result<()> {
    let path = Path::new("damaged.db");

    // Repair helpers.
    surgery::copy_page(path, 5, 9)?;
    surgery::revert_meta_page(path)?;
    let needs_abandon = surgery::clear_page(path, 4, false)?;
    let _ = surgery::clear_page_elements(path, 4, 0, 2, false)?;
    surgery::freelist_abandon(path)?;
    surgery::freelist_rebuild(path)?;
    let valid = surgery::meta_validate(path)?;
    let reasons = surgery::meta_validate_reasons(path)?;
    let changed = surgery::meta_update(path, 1, &[("pgid", 42)])?;
    let _ = (needs_abandon, valid, reasons, changed);

    // Xray navigation over raw pages.
    let paths = surgery::xray::find_paths_to_key(path, b"users", b"alice")?;
    let bucket_paths = surgery::xray::find_paths_to_key_bucket(path, b"users")?;
    let image = std::fs::read(path)?;
    let head = surgery::xray::dump_page(&image, 4096, 3);
    let _ = (paths, bucket_paths, head);

    Ok(())
}
```

Function summary:

| Function | Purpose |
|---|---|
| `copy_page` | Copy one page (including overflow) to another slot, patching the page id. |
| `revert_meta_page` | Copy the older meta page over the newer one to undo the latest transaction. |
| `clear_page` | Clear all elements from a leaf or branch page; returns whether the freelist must be abandoned. |
| `clear_page_elements` | Clear elements `[start, end)` (`end == -1` runs to the end). |
| `freelist_abandon` | Mark the freelist abandoned in both meta pages so the next writable open reconstructs it. |
| `freelist_rebuild` | Rebuild a persisted freelist by opening the database writable; errors if the active meta already persists one. |
| `meta_validate` | Validate both meta pages with magic, version, and checksum rules. |
| `meta_validate_reasons` | Per-meta failure descriptions (`"invalid database"`, `"version mismatch"`, `"checksum error"`, or `None`). |
| `meta_update` | Update named meta fields (`pageSize`, `root`, `freelist`, `pgid`) on meta page 0 or 1; returns whether anything changed. |
| `xray::find_paths_to_key` | Page paths from the active root to leaves holding `key`, optionally restricted to one bucket name. |
| `xray::find_paths_to_key_bucket` | Page paths to the leaf entry for the bucket named by the path. |
| `xray::dump_page` | First 16 bytes of a page as lowercase hex, matching the bbolt `Page.hexdump(16)` format. |

The CLI example exposes the same machinery as
`cargo run --example bbolt --features surgery -- surgery ...`, with
subcommands `clear-page`, `clear-page-elements`, `copy-page`, `freelist`
(`abandon`, `rebuild`), `meta` (`validate`, `update`), and
`revert-meta-page`. Mutating surgery commands copy the source file to the
required `--output` path and operate on the copy; `meta validate` reads the
source in place and does not take `--output`. Surgery is a test and recovery
aid, not a shipped repair product.

## Fault-injection tests

The repository includes fault-injection test suites (`tests/failpoint.rs` and
`tests/powerfailure.rs`) that exercise error paths and recovery under
simulated failures. These are contributor-facing test infrastructure, not
public API. See the [verification ladder](https://github.com/savechina/boltdb-rs/blob/master/docs/verification.md)
for how to run them.

Next: [Runnable examples](examples.md).
