# boltdb-rs

A pure-Rust port of [etcd-io/bbolt](https://github.com/etcd-io/bbolt) (BoltDB) — an
embedded, single-file key/value store with ACID transactions, nested buckets, and
ordered cursors. Files are **byte-compatible with Go bbolt v1.4.0**: databases
written by Go open in Rust and vice versa (verified by a cross-implementation
fixture corpus and bidirectional interop tests).

## Features

- Pure Rust, memory-mapped reads, copy-on-write commits.
- Managed (`update`/`view`) and manual (`begin`/`begin_writable`) transactions.
- Nested buckets, sequences, ordered cursors, `for_each`.
- Serialized writers + concurrent readers; cross-process file locking with timeout.
- `batch` coalescing, snapshot `write_to`/`copy_file`, statistics.
- Creation-mode control with `Options::mode(u32)` (Unix permission bits for new files).
- `Send + Sync` handles; mapping-snapshot reads bounded by the transaction
  lifetime, with checked little-endian page decoding.

## Installation

The registry/package name is `boltdb-rs`; the import path is intentionally
`boltdb`, so dependency resolution and API spelling remain separate concerns.

```toml
[dependencies]
boltdb-rs = "0.0.1"
```

**MSRV**: the library builds on Rust 1.85 (`cargo check --lib --all-features`).
The full test suite uses the current stable toolchain because the Shuttle
deterministic-scheduler dev-dependency requires Rust >= 1.87; CI enforces the
library MSRV separately.

## Documentation

- [mdBook guide](https://renyan.org/boltdb/rs/) ([source](docs/src/introduction.md)) — tutorial-first guide with a public API map, runnable examples, prefix/range scans, backups, compatibility, and troubleshooting. Read it locally with `mdbook serve docs`.
- [Getting started](docs/getting-started.md) — synced quick start, API patterns, caveats, and the complete 10 direct + 4 grouped example catalog.
- [Architecture](docs/arch.md) — storage engine, transaction lifecycle, lock ordering, and verification boundaries.
- [Project layout](docs/project-layout.md) — source tree and generated-state rules.
- [Go to Rust migration](docs/migration.md) — API differences, durability options, and error mapping.
- [Verification ladder](docs/verification.md) — gate commands, expected results, and invariant ownership.

## Usage

```rust
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("mydb.db", Options::default())?;

    // Write inside a managed transaction (commits on Ok, rolls back on Err).
    db.update(|tx| {
        let users = tx.create_bucket(b"users")?;
        users.put(b"alice", b"1")?;
        users.put(b"bob", b"2")?;
        Ok(())
    })?;

    // Read inside a managed read-only transaction.
    db.view(|tx| {
        let users = tx.bucket(b"users").expect("users bucket");
        assert_eq!(users.get(b"alice"), Some(b"1".as_slice()));

        // Ordered cursor traversal.
        let c = users.cursor();
        let mut e = c.first();
        while let Some(entry) = e {
            println!("{:?} = {:?}", entry.key(), entry.value());
            e = c.next();
        }
        Ok(())
    })?;

    Ok(())
}
```

### Nested buckets and sequences

```rust
# use boltdb::{DB, Options};
# fn main() -> boltdb::Result<()> {
let db = DB::open_with("mydb.db", Options::default())?;
db.update(|tx| {
    let root = tx.create_bucket(b"root")?;
    let child = root.create_bucket(b"child")?;
    child.put(b"k", b"v")?;
    let id = root.next_sequence()?; // auto-incrementing, persisted
    assert_eq!(id, 1);
    Ok(())
})?;
# Ok(())
# }
```

### Manual transactions

```rust
# use boltdb::{DB, Options};
# fn main() -> boltdb::Result<()> {
let db = DB::open_with("mydb.db", Options::default())?;
let tx = db.begin_writable()?;
tx.create_bucket(b"counts")?.put(b"n", b"1")?;
tx.commit()?; // or tx.rollback()
# Ok(())
# }
```

## Compatibility

Pinned reference: etcd-io/bbolt **v1.4.0**, commit
`0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`. See
`tests/fixtures/bbolt/v1.4.0/` for the Go-generated fixture corpus and
`tests/go/interop/` for the bidirectional Go↔Rust harness.

**Compatibility claim boundary.** The claim is limited to the pinned v1.4.0
library surface. It is not a claim against bbolt `main`, later releases, or
unreleased API. Inspection (`Tx::inspect`/`Bucket::inspect`), consistency
check (`Tx::check`), strict mode, page information (`Tx::page`), per-bucket fill
percent, `Info`, `Bucket::root`/`move_bucket`, deprecated `Tx::copy`, and
`boltdb::compact` are available (FR-066). Pluggable logging (`Logger`,
`DefaultLogger`, `Options::logger`, `DB::logger`), `Tx::write_flag`/
`set_write_flag`, and `Options::open_file` are provided by FR-067 (Phase 43),
bringing the reference ledger to 241 provided / 0 excluded. The reference CLI is
ported as `examples/bbolt.rs` and surgery as the opt-in `surgery` feature, with
failpoint and power-loss schedules in `tests/failpoint.rs` and
`tests/powerfailure.rs` (FR-068, Phase 44); no CLI product is shipped and repair
tooling remains outside the default library surface.
`TxStats::split`, `rebalance`, and `rebalance_time_ns` are counted like the
reference; bounded workload deviations are annotated in the parity matrix.
Main-only API and behavior are inventoried in
[`docs/specs/001-bolt-foundation/contracts/main-scope-gap-analysis.md`](docs/specs/001-bolt-foundation/contracts/main-scope-gap-analysis.md).

The tracked source layout is documented in
[`docs/project-layout.md`](docs/project-layout.md). Tests cover API contracts,
file format, recovery, B+tree model equivalence, zero-copy snapshot lifetime,
Go compatibility, and deterministic transaction schedules.

## Runnable usage examples

Every in-scope bbolt v1.4.0 example has a direct Rust sample under `examples/`.
The same catalog, with behavior notes and stable output, is maintained in
[`docs/getting-started.md`](docs/getting-started.md).

| bbolt example | Rust command |
|---|---|
| `ExampleBucket_Put` | `cargo run --example bucket_put` |
| `ExampleBucket_Delete` | `cargo run --example bucket_delete` |
| `ExampleBucket_ForEach` | `cargo run --example bucket_for_each` |
| `ExampleCursor` | `cargo run --example cursor` |
| `ExampleCursor_reverse` | `cargo run --example cursor_reverse` |
| `ExampleDB_Update` | `cargo run --example db_update` |
| `ExampleDB_View` | `cargo run --example db_view` |
| `ExampleDB_Begin` | `cargo run --example db_begin` |
| `ExampleTx_Rollback` | `cargo run --example tx_rollback` |
| `ExampleTx_CopyFile` | `cargo run --example tx_copy_file` |

Related examples are also grouped into complete workflows:
`grouped_bucket_workflow`, `grouped_cursor_workflow`,
`grouped_db_transaction_workflow`, and
`grouped_tx_durability_workflow`. Run every sample with
`scripts/run-examples.sh`.

`examples/foundation.rs` is an additional generic open/update/view sample
(`cargo run --example foundation`); it is not one of the ten bbolt mappings or
part of the conversion-ledger inventory.

## Verification ladder

```sh
scripts/run-integrated-verification.sh  # formal + wide property/DST + fuzz + contract (one gate)
scripts/verify.sh verus                 # Verus proofs of the page/bucket format codecs
scripts/verify.sh tla                   # TLA+ commit-protocol model check (TLC)
scripts/verify.sh kani                  # fail-closed Kani gate (29 harnesses; release fails when absent/mismatched)
scripts/run-fuzz.sh                     # 10 structured public-API fuzz targets (including regime_model)
scripts/run-fuzz.sh cov kv_model           # coverage after run-fuzz seeds fuzz/corpus/
DIFF_CASES=16 cargo nextest run --test differential_replay --test differential_corpus  # replay differential + corpus
cargo bench --bench foundation -- --quick   # bounded Criterion smoke
```

CI also runs `scripts/check-allowlist.sh` in lint, strict Miri suites without
global isolation, and the weekly/manual mutation budget in the `mutation` job
of `.github/workflows/ci.yml`.

`scripts/verify.sh verus` resolves the pinned Verus release under `~/.verus`
(override with `VERUS_HOME`) and rejects a version that differs from
`verify/formal/verus.json`.

The `verify/formal/` crate proves, for all inputs, that the little-endian
page-header and bucket-header codecs round-trip and reject short/malformed
images; the in-crate `formal_pin` tests mount the same mirrors and pin them
byte-for-byte to the production codecs. `verify/formal/kani/` holds optional
Kani harnesses and `verify/specs/` defines a TLA+ model of the commit protocol;
the whole layout is validated from the `tests/` integration crate. The inline
`cargo test` gate also includes a 512-schedule Shuttle smoke and a
10,000-operation B+tree model comparison; `scripts/run-integrated-verification.sh`
widens those same `tests/` targets in place to 1,024 property cases and 4,096
Shuttle schedules. `scripts/run-fuzz.sh` uses `cargo fuzz` with the address
sanitizer when nightly is installed, and on stable uses `cargo fuzz run
--sanitizer none`, which still builds the coverage-instrumented harness. It
falls back to a direct binary replay only when cargo-fuzz is unavailable.

## External equivalence evidence

`verify/evidence/` contains deterministic Go/Rust datasets, JSON result schemas,
the conversion-equivalence ledger, artifact provenance, and the latest
machine-readable report. A pinned bbolt checkout can be verified without
reading implementation source:

```sh
scripts/run-verification.sh \
  --bbolt-dir /absolute/path/to/bbolt-v1.4.0 \
  --output-dir target/verification \
  --profile smoke
```

File outputs are compared byte-for-byte only where declared. Workflow outcomes
are compared as ordered semantic events or pinned public error kinds. Generated
or LLM-assisted artifacts carry the same test/proof evidence and provenance as
human-written code. See `verify/evidence/README.md`.

## Concurrency and snapshot lifetime

Read transactions capture an immutable mapping snapshot for their lifetime.
Writer remapping installs a replacement snapshot without waiting for old
readers; a failed remap aborts before metadata publication. There is no
optional zero-copy cargo feature and no file-read fallback.

## License

Apache License 2.0. See [LICENSE](LICENSE).
