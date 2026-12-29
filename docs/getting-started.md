# Getting Started

For the tutorial-first, chapter-by-chapter version, read the
[mdBook guide](src/introduction.md) with `mdbook serve docs`.

This guide mirrors the quick start in [`README.md`](../README.md), documents the
public API patterns used by the runnable examples, and catalogs every example
target. The architecture and file-format details live in
[`docs/arch.md`](arch.md); the source tree is described in
[`docs/project-layout.md`](project-layout.md). Migration guidance is in
[`docs/migration.md`](migration.md); the gate-by-gate verification map is in
[`docs/verification.md`](verification.md).

## Package and import identity

Dependency declaration:

```toml
boltdb-rs = "0.0.1"
```

Rust import path:

```rust
use boltdb::{DB, Options};
```

Cargo package identity and library identity are intentionally separate: the
registry package is `boltdb-rs`, while supported examples, docs, and tests use
the public `boltdb` path.

## Quick start

The shortest end-to-end program opens a database, writes in a managed
transaction, then reads the committed value in a read-only transaction. This is
the same workflow as `README.md` and `examples/foundation.rs`.

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("mydb.db", Options::default())?;

    db.update(|tx| {
        let users = tx.create_bucket(b"users")?;
        users.put(b"alice", b"1")?;
        users.put(b"bob", b"2")?;
        Ok(())
    })?;

    db.view(|tx| {
        let users = tx.bucket(b"users").expect("users bucket");
        assert_eq!(users.get(b"alice"), Some(b"1".as_slice()));
        Ok(())
    })?;

    Ok(())
}
```

`update` commits when the closure returns `Ok` and rolls back on `Err`. `view`
sees only committed state. Both managed forms close the underlying transaction
for you.

## Open a database

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    db.close()
}
```

`DB::open(path)` uses default options; `DB::open_with(path, options)` accepts a
chainable builder:

- `page_size`
- `read_only`
- `timeout`
- `no_sync`
- `no_grow_sync`
- `no_freelist_sync`
- `pre_load_freelist`
- `freelist_type`
- `initial_mmap_size`
- `mmap_flags`
- `mlock`
- `mode` — Unix creation permission bits for a new file, subject to the umask (default `0o666`; ignored on non-Unix hosts; existing files and `copy_file` destinations keep their modes)

A new file is created automatically. An existing bbolt file is validated and
opened; one valid meta copy is enough to recover. Writers take an exclusive
file lock, so set `timeout` if another process may hold the database.

## Transactions

- `db.update(|tx| …)` — managed writable transaction; commits on `Ok`, rolls
  back on `Err`. Writers are serialized.
- `db.view(|tx| …)` — managed read-only transaction; concurrent readers are
  allowed.
- `db.begin_writable()` / `db.begin()` — manual transactions; finish with
  `tx.commit()` or `tx.rollback()` (dropping rolls back).
- `db.batch(|tx| …)` — coalesces concurrent callers into one write transaction.
  The callback may run more than once and must be idempotent. `batch` has no
  dedicated upstream Go `Example...` in bbolt v1.4.0.

### Manual transactions

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    let tx = db.begin_writable()?;
    tx.create_bucket(b"counts")?.put(b"n", b"1")?;
    tx.commit()?; // or tx.rollback()
    db.close()
}
```

Do not open a `view` transaction while an `update` transaction is still open in
the same thread: the reader can pin the mapping while the writer waits to
remap. Use short read transactions and finish manual transactions explicitly.

Values returned by `get` or cursors borrow the transaction and must not outlive
it. Read transactions own an immutable mapping snapshot; writer commits may
replace the database mapping while old readers continue to see their original
snapshot.

### Batch writes

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    db.update(|tx| {
        tx.create_bucket(b"events")?;
        Ok(())
    })?;
    db.batch(|tx| {
        tx.bucket(b"events")
            .expect("events bucket")
            .put(b"batch", b"1")?;
        Ok(())
    })?;
    db.close()
}
```

Set batch behavior with `db.set_max_batch_size(usize)` and
`db.set_max_batch_delay(Duration)`. A zero max size disables coalescing.

## Buckets and records

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    db.update(|tx| {
        let b = tx.create_bucket(b"users")?;       // or create_bucket_if_not_exists
        b.put(b"alice", b"1")?;
        assert_eq!(b.get(b"alice"), Some(b"1".as_slice()));
        b.delete(b"alice")?;
        assert_eq!(b.get(b"alice"), None);
        Ok(())
    })?;
    db.close()
}
```

Nested buckets and sequences:

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    db.update(|tx| {
        let root = tx.create_bucket(b"root")?;
        let child = root.create_bucket(b"child")?;
        child.put(b"k", b"v")?;
        let id = root.next_sequence()?; // auto-incrementing, persisted
        assert_eq!(id, 1);
        Ok(())
    })?;
    db.close()
}
```

Use `parent.bucket(b"child")` to open an existing nested bucket and
`parent.create_bucket_if_not_exists(b"child")` when the bucket may already
exist. `next_sequence`, `set_sequence`, and `sequence` store a persisted `u64`.

Iterate records in byte-key order with a callback or a cursor:

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    db.view(|tx| {
        let b = tx.bucket(b"users").expect("users bucket");
        b.for_each(|key, value| {
            let value = value.expect("record value");
            println!(
                "{} = {}",
                String::from_utf8_lossy(key),
                String::from_utf8_lossy(value)
            );
            Ok(())
        })?;
        Ok(())
    })?;
    db.close()
}
```

## Cursors

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    db.view(|tx| {
        let b = tx.bucket(b"users").unwrap();
        let c = b.cursor();
        let mut e = c.first();          // also: last, next, prev, seek(key)
        while let Some(entry) = e {
            let _k = entry.key();
            let _v = entry.value();     // None for a nested bucket
            e = c.next();
        }
        Ok(())
    })?;
    db.close()
}
```

`Entry::value()` returns `None` for a nested-bucket entry. Do not delete keys
while iterating a cursor unless you have checked the exact skip behavior for
your workload; bbolt documents this as an unsafe pattern.

## Snapshot export

`tx.write_to(writer)` writes exactly `tx.size()` bytes. `tx.copy_file(path)`
writes a complete temporary file and atomically replaces the destination; it
rejects the source file and a symlink at the final destination component.

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    let tx = db.begin()?;
    let mut bytes = Vec::new();
    tx.write_to(&mut bytes)?;
    assert_eq!(bytes.len() as u64, tx.size());
    tx.copy_file("backup.db")?;
    tx.rollback()?;
    db.close()
}
```

## Statistics

`db.stats()` returns a snapshot of freelist, transaction, and cumulative
`TxStats` counters. `bucket.stats()` reports the durable subtree once a bucket
owns a root page. Counters are signed; `difference` can be negative for
out-of-order snapshots.

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    let stats = db.stats();
    println!(
        "free={} pending={} open_tx={}",
        stats.free_page_n, stats.pending_page_n, stats.open_tx_n
    );
    db.close()
}
```

## Diagnostics, strict mode, and compaction

`db.info()` reports the page size and current mapping length; `DB` formats as
`DB<"<path>">`. Buckets expose a transaction-local fill percentage
(`fill_percent`/`set_fill_percent`, clamped only for splits), root page id (`root`), and
recursive structure (`inspect`/`tx.inspect`). `tx.page(id)` classifies pages as
`free`, `meta`, `leaf`, `branch`, or `freelist`. `tx.check(CheckOptions::default())`
returns reference-equal diagnostics (or limit with `page_id: Some(id)`).

```rust,no_run
use boltdb::{CheckOptions, DB, Error, Options, compact};

fn main() -> boltdb::Result<()> {
    let src = DB::open_with("app.db", Options::default())?;
    let dst = DB::open_with("compacted.db", Options::default())?;
    compact(&dst, &src, 0)?;

    src.update(|tx| {
        let bucket = tx.bucket(b"users").ok_or(Error::BucketNotFound)?;
        bucket.set_fill_percent(0.9);
        if !tx.check(CheckOptions::default()).is_empty() {
            return Err(Error::Invalid);
        }
        Ok(())
    })?;
    src.set_strict_mode(true);
    dst.close()?;
    src.close()
}
```

Strict mode runs `check` during writable commits and returns
`Error::CheckFailed` (rolling back) instead of publishing a corrupt generation.
`compact(dst, src, tx_max_size)` preserves buckets, sequences, and records while
reclaiming space; a non-zero `tx_max_size` bounds each destination transaction.

### Logging and file-opening hooks

An application backend installed through the `log` facade receives engine
diagnostics at target `boltdb`; `env_logger::init()` is a minimal setup, and
`tracing_log::LogTracer::init()` connects `tracing-subscriber` to the same
facade. A per-database `boltdb::Logger` installed with `Options::logger`
receives every diagnostic instead and keeps the facade silent. Without either
sink a default open stays silent.

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    env_logger::init();
    let db = DB::open_with("app.db", Options::default())?;
    db.update(|tx| {
        tx.create_bucket(b"widgets")?.put(b"foo", b"bar")?;
        Ok(())
    })?;
    db.close()
}
```

`Tx::write_flag`/`set_write_flag` control the raw read-only re-open flag used
by `write_to` and `copy_file` (zero keeps the pinned snapshot byte-identical;
non-zero re-opens the path with the raw flag and streams live pages through a
page-aligned buffer). `Options::open_file` installs a caller-supplied opener
receiving Go-style flags and the creation mode without changing the default
`OpenOptions` path. The reference CLI is the example binary `examples/bbolt.rs`
(`info`, `stats`, `dump`, `page`, `page-item`, `buckets`, `keys`, `get`,
`pages`, `bench`, `compact`, `check`, `inspect`, `version`, and the `surgery`
group); surgery is the opt-in `surgery` Cargo feature, and deterministic
failpoint/power-loss tests live in `tests/failpoint.rs` and
`tests/powerfailure.rs`. No CLI product is shipped and repair tooling remains
outside the default library surface. The mdBook guide expands these surfaces in
its [diagnostics chapter](src/diagnostics.md). For the architecture decisions
behind these boundaries, see the [global architecture design record](arch.md).

## Caveats

- A missing key returns `None`; a present zero-length value returns
  `Some(&[])`. Do not collapse those two cases.
- Keys and values are valid only for the transaction that returned them. Copy
  them if they must outlive the closure.
- Long-running read transactions pin old pages and can delay writer remapping.
- The file format is bbolt v1.4.0-compatible; deleting data does not return
  space to the operating system.
- The `batch` closure may run multiple times; it must be idempotent.

## Runnable example catalog

The direct examples map one-to-one to the ten in-scope bbolt v1.4.0
`Example...` functions. Run each with `cargo run --example <target>` or run the
whole set with `scripts/run-examples.sh`.

| bbolt reference | Rust target | Demonstrates | Stable output |
|---|---|---|---|
| `ExampleBucket_Put` | `bucket_put` | put, overwrite, reopen, read back | `users/alice = one` |
| `ExampleBucket_Delete` | `bucket_delete` | delete and observe the absent key | `users/temporary deleted` |
| `ExampleBucket_ForEach` | `bucket_for_each` | byte-ordered callback iteration | `apple = green`<br>`banana = yellow`<br>`cherry = red` |
| `ExampleCursor` | `cursor` | `first` / `next` traversal | `black -> 000`<br>`blue -> 00f`<br>`green -> 0f0` |
| `ExampleCursor_reverse` | `cursor_reverse` | `last` / `prev` traversal | `green -> 0f0`<br>`blue -> 00f`<br>`black -> 000` |
| `ExampleDB_Update` | `db_update` | managed write commits before a fresh read | `settings/theme = dark` |
| `ExampleDB_View` | `db_view` | managed read observes committed state | `posts/first = hello` |
| `ExampleDB_Begin` | `db_begin` | explicit writable transaction and commit | `counters/runs = 1` |
| `ExampleTx_Rollback` | `tx_rollback` | explicit rollback discards staged changes | `temporary bucket was discarded` |
| `ExampleTx_CopyFile` | `tx_copy_file` | atomic snapshot copy and reopen | `backup/created = yes` |

The four grouped workflows combine related examples:

| Rust target | Combines | Demonstrates | Stable output |
|---|---|---|---|
| `grouped_bucket_workflow` | Put, Delete, ForEach | create, iterate, delete, and reopen | `-- ordered seed --`<br>`apple = green`<br>`banana = yellow`<br>`cherry = red`<br>`-- final state --`<br>`apple = green`<br>`cherry = red` |
| `grouped_cursor_workflow` | Cursor, Cursor_reverse | forward and reverse traversal | `-- forward --`<br>`amazon -> south`<br>`nile -> africa`<br>`yangtze -> asia`<br>`-- reverse --`<br>`yangtze -> asia`<br>`nile -> africa`<br>`amazon -> south` |
| `grouped_db_transaction_workflow` | DB_Update, DB_View, DB_Begin | managed and manual transaction flow | `managed read: mode = managed`<br>`explicit read: mode = explicit, committed = true` |
| `grouped_tx_durability_workflow` | Tx_Rollback, Tx_CopyFile | rollback versus durable snapshot | `backup kept committed=true and omitted rejected bucket` |

`examples/foundation.rs` is the generic open/update/view sample; it is not one
of the ten bbolt mappings and is not part of the conversion-ledger inventory.
The reference CLI example `examples/bbolt.rs` (`cargo run --example bbolt`),
listed under [Logging and file-opening hooks](#logging-and-file-opening-hooks),
is likewise outside this catalog.

## Validation

```sh
cargo test                              # unit + integration + Go interop + fixtures
cargo run --example foundation          # generic open/update/view workflow
scripts/run-examples.sh                 # all 10 direct + 4 grouped bbolt usage samples
scripts/run-fuzz.sh                     # 10 structured public-API fuzz targets
scripts/run-integrated-verification.sh  # wide property (1,024) + DST (4,096) + formal + fuzz
cargo bench --bench foundation -- --save-baseline zero-copy-v1
cargo bench --bench foundation -- --quick  # bounded Criterion smoke
scripts/verify.sh verus                 # Verus proofs of the page/bucket format codecs
scripts/verify.sh tla                   # TLA+ commit-protocol model check (TLC)
scripts/verify.sh kani                  # fail-closed Kani gate: 29 harnesses across 7 format/state features
scripts/check-performance-budget.sh --record
scripts/check-performance-budget.sh --baseline zero-copy-v1
./tests/fixtures/bbolt/v1.4.0/generate.sh   # regenerate Go fixtures (needs Go)
```

For external Go/Rust equivalence evidence, see `verify/evidence/README.md` and
run:

```sh
scripts/run-verification.sh --bbolt-dir /path/to/bbolt-v1.4.0 --output-dir target/verification --profile smoke
```
