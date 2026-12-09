# Getting Started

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

## Open a database

```rust
use boltdb::{DB, Options};
let db = DB::open_with("app.db", Options::default())?;
# Ok::<(), boltdb::Error>(())
```

`DB::open(path)` uses default options; `DB::open_with(path, options)` accepts a
builder (`page_size`, `read_only`, `timeout`, `no_sync`, `freelist_type`, …).
A new file is created automatically; an existing bbolt file is validated and
opened (one valid meta copy is enough to recover).

## Transactions

- `db.update(|tx| …)` — managed writable transaction; commits on `Ok`, rolls back
  on `Err`. Writers are serialized.
- `db.view(|tx| …)` — managed read-only transaction; concurrent readers allowed.
- `db.begin_writable()` / `db.begin()` — manual transactions; finish with
  `tx.commit()` or `tx.rollback()` (dropping rolls back).

Values returned by `get`/cursors borrow the transaction and must not outlive it.
Read transactions own an immutable mapping snapshot; writer commits may replace
the database mapping while old readers continue to see their original snapshot.

## Buckets and records

```rust
# use boltdb::{DB, Options};
# let db = DB::open_with("app.db", Options::default())?;
db.update(|tx| {
    let b = tx.create_bucket(b"users")?;       // or create_bucket_if_not_exists
    b.put(b"alice", b"1")?;
    assert_eq!(b.get(b"alice"), Some(b"1".as_slice()));
    b.delete(b"alice")?;
    Ok(())
})?;
# Ok::<(), boltdb::Error>(())
```

Nested buckets: `parent.create_bucket(b"child")`, `parent.bucket(b"child")`.
Sequences: `b.next_sequence()`, `b.set_sequence(n)`, `b.sequence()`.

## Cursors

```rust
# use boltdb::{DB, Options};
# let db = DB::open_with("app.db", Options::default())?;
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
# Ok::<(), boltdb::Error>(())
```

## Snapshot export

`tx.write_to(writer)` writes exactly `tx.size()` bytes; `tx.copy_file(path)`
atomically copies the snapshot to another file (rejects the source file).

## Validation

```sh
cargo test                       # unit + integration + Go interop + fixtures
cargo run --example foundation   # runnable open/update/view workflow
scripts/run-examples.sh          # all 10 direct + 4 grouped bbolt usage samples
scripts/run-fuzz.sh              # 8 structured public-API fuzz targets
scripts/run-integrated-verification.sh  # wide property (1,024) + DST (4,096) + formal + fuzz
cargo bench --bench foundation -- --save-baseline zero-copy-v1
cargo bench --bench foundation -- --quick  # bounded Criterion smoke
scripts/verify.sh verus          # Verus proofs of the page/bucket format codecs
scripts/verify.sh tla            # TLA+ commit-protocol model check (TLC)
scripts/verify.sh kani           # bounded durable-format proof (requires Kani)
scripts/check-performance-budget.sh --record
scripts/check-performance-budget.sh --baseline zero-copy-v1
./tests/fixtures/bbolt/v1.4.0/generate.sh   # regenerate Go fixtures (needs Go)
```

Run all direct bbolt example mappings individually:

```sh
cargo run --example bucket_put
cargo run --example bucket_delete
cargo run --example bucket_for_each
cargo run --example cursor
cargo run --example cursor_reverse
cargo run --example db_update
cargo run --example db_view
cargo run --example db_begin
cargo run --example tx_rollback
cargo run --example tx_copy_file
```

Run the related grouped workflows:

```sh
cargo run --example grouped_bucket_workflow
cargo run --example grouped_cursor_workflow
cargo run --example grouped_db_transaction_workflow
cargo run --example grouped_tx_durability_workflow
```

For external Go/Rust equivalence evidence, see `verify/evidence/README.md` and run:

```sh
scripts/run-verification.sh --bbolt-dir /path/to/bbolt-v1.4.0 --output-dir target/verification --profile smoke
```
