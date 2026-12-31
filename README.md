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
- Diagnostics and repair surfaces: inspection (`tx.inspect`/`tx.page`),
  `tx.check` with strict mode, `compact`, pluggable logging and open hooks, the
  reference CLI as `examples/bbolt.rs`, and raw-page surgery behind the opt-in
  `surgery` feature.

## Installation

The registry/package name is `boltdb-rs`; the import path is intentionally
`boltdb`, so dependency resolution and API spelling remain separate concerns.

```toml
[dependencies]
boltdb-rs = "0.0.2"
```

**MSRV**: the library builds on Rust 1.85 (`cargo check --lib --all-features`).
The full test suite uses the current stable toolchain because the Shuttle
deterministic-scheduler dev-dependency requires Rust >= 1.87; CI enforces the
library MSRV separately.

## Documentation

- [Manual documentation](https://renyan.org/projects/boltdb/) — project handbook and documentation portal.
- [mdBook guide](https://renyan.org/projects/boltdb/) ([source](docs/src/introduction.md)) — tutorial-first guide with a public API map, runnable examples, prefix/range scans, backups, compatibility, diagnostics/hooks/repair ([diagnostics chapter](docs/src/diagnostics.md)), and troubleshooting. Read it locally with `mdbook serve docs`.
- [Global architecture design record](docs/arch.md) — primary design decisions (ADR), rejected alternatives, superseded directions, storage engine, transaction lifecycle, lock ordering, and verification boundaries.
- [Single-page quick reference](docs/getting-started.md) — condensed quick start, API patterns, caveats, and the complete 10 direct + 4 grouped example catalog.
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

**What is covered.** The compatibility claim is limited to the pinned v1.4.0
library surface and file format. It is not a claim against bbolt `main`, later
releases, or unreleased API. All 241 exported bbolt v1.4.0 library symbols are
provided, and every one of the 282 reference entry points in the parity matrix
has a Rust mapping.

The v1.4.0 verification report covers 282 reference entries and 17 additional
workflows and boundary checks. Of these 299 comparisons, 297 have equal
outputs. Two use separate expectations for each engine.

- **Freelist reset** (TestFreeList_init). Both report zero free pages after
  reset. Go's hashmap cache retains IDs 5, 6 and 8. Rust clears the cache
  so membership reflects the reset state.
- **Reader/writer remapping**. Go waits for the old reader. Rust retains the
  old mapping so the writer can finish while that reader still sees its
  snapshot. A new reader must see the published 1 MiB value.

**Upstream skip** (TestOpen_MetaInitWriteError, row 111). The original Go
test skips. One of the 297 equal comparisons uses a separate descriptor
fault on both engines. It checks EBADF on the first write, an empty file
and successful retry. It does not count as a pass of the skipped Go test.

The library includes inspection (`Tx::inspect`/`Bucket::inspect`), consistency
checks (`Tx::check`), strict mode, page information (`Tx::page`), per-bucket fill
percent, `Info`, `Bucket::root`/`move_bucket`, deprecated `Tx::copy`,
`boltdb::compact`, pluggable logging (`Logger`, `DefaultLogger`, `Options::logger`,
`DB::logger`), `Tx::write_flag`/`set_write_flag`, and `Options::open_file`. The
reference CLI is available as the `examples/bbolt.rs` example binary, and raw-page
repair/xray is available behind the opt-in `surgery` Cargo feature. No CLI or
repair tool is shipped as a product, and raw-page access is not part of the
default library build. `TxStats::split`, `rebalance`, `rebalance_time_ns`,
statistics, and commit safety behavior are covered by Go-interoperability tests.

Bounded deviations and the full decision record live in
[`docs/arch.md`](docs/arch.md) and [`docs/migration.md`](docs/migration.md).
Main-only API and behavior are inventoried in
[`docs/specs/001-bolt-foundation/contracts/main-scope-gap-analysis.md`](docs/specs/001-bolt-foundation/contracts/main-scope-gap-analysis.md).

The tracked source layout is documented in
[`docs/project-layout.md`](docs/project-layout.md). Tests cover API contracts,
file format, recovery, B+tree model equivalence, zero-copy snapshot lifetime,
Go compatibility, and deterministic transaction schedules.

## Runnable usage examples

Every in-scope bbolt v1.4.0 example has a direct Rust sample under `examples/`.
The same catalog, with behavior notes and stable output, is maintained in the
[mdBook examples chapter](docs/src/examples.md) and the
[`docs/getting-started.md`](docs/getting-started.md) quick reference.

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

## Development

```sh
cargo build     # zero-prerequisite build
cargo test      # quick local gate
make help       # all development tasks (tests, lint, formal gates, verification)
just --list     # same facade via just (optional; cargo install just)
make release VERSION=0.0.2  # changelog roll, bump, evidence, tag, push, publish crates.io + GitHub release (or VERSION=patch)
```

The full script index — prerequisites, cost, and tracked-evidence side effects
for every `scripts/` entry — lives in [`scripts/README.md`](scripts/README.md).
The optional `justfile` delegates to the Makefile, so both facades stay in sync.

## Verification ladder

```sh
scripts/run-integrated-verification.sh  # formal + wide property/DST + fuzz + contract (one gate)
scripts/verify.sh verus                 # Verus proofs of the page/bucket format codecs
scripts/verify.sh tla                   # TLA+ commit-protocol model check (TLC)
scripts/verify.sh kani                  # fail-closed Kani gate (30 harnesses; release fails when absent/mismatched)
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
byte-for-byte to the production codecs. `verify/formal/kani/` holds the required
registered Kani harnesses, gated fail-closed on release/integrated runs, and
`verify/specs/` defines the coupled `BoltCommon`/`BoltCommit`/`BoltBtree` TLA+
models of the commit protocol and B+tree state; the whole layout is validated
from the `tests/` integration crate. The inline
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

### Backup and compaction limits

Use an application-controlled destination directory for `Tx::copy_file`.
Concurrent backups use independent temporary files. The last successful
replacement wins. Unix directory sync errors can occur after publication.
Default export streams from the pinned mapping. Compaction keeps one source
snapshot and commits destination batches by key and value bytes. Previously
committed batches survive a later error. A zero budget uses one transaction.

The example benchmark supports sequential and random reads with flat or
nested writes. It reserves a new database path and rejects Go runtime
profiling switches. Linux MAP_POPULATE applies on open and growth. Other raw
mapping flags are best-effort ignored.
