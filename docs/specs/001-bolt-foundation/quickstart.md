# Quickstart: Bolt Foundation Validation

## Prerequisites

- Rust 1.85 or newer (current development uses 1.95.0)
- `cargo-fmt`, `cargo-clippy`, and `cargo-nextest`
- Kani 0.68.0 with CBMC 6.11.0 only for the release formal gate or explicit local Kani runs; ordinary tests do not require Kani
- Go 1.25+ only when regenerating compatibility fixtures
- Access to the pinned etcd-io/bbolt revision for fixture regeneration: v1.4.0, commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`

## Mandatory commands

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo nextest run
cargo test --doc
cargo doc --no-deps
```

Release/integrated verification additionally runs:

```sh
scripts/verify.sh kani
```

That command MUST fail when Kani is absent or version-mismatched; a local skip is allowed only outside release evidence.

For platform-specific behavior, run the same tests on Linux, macOS, and Windows 64-bit little-endian hosts. Do not use benchmark output to accept a correctness slice; benchmarks run only after correctness, recovery, compatibility, memory-safety, and documentation gates.

## Validation scenarios

### 1. Public API samples

Run the foundation example and doctests. They must compile against only the exports in [api-contract.md](api-contract.md), cover open/update/view/nested-bucket/cursor/copy/sync/close, and produce no panic on expected failures.

Expected: examples and doctests pass; private APIs cannot be named from an external test crate.

### 2. Ordered-tree correctness

Run the B+tree model tests. Deterministic cases must force leaf/branch split, merge, rebalance, first/last/seek boundaries, nested buckets, and inline buckets. The randomized phase must execute at least 10,000 operations, compare every final and checkpointed state with an independent ordered model, reopen from durable state, and validate invariants after commits.

Expected: zero missing, duplicated, reordered, or altered records; cursor boundary behavior matches the API contract.

### 3. Pinned file compatibility

Run file-format fixture tests under `tests/fixtures/bbolt/v1.4.0/`. Each fixture manifest must identify the pinned revision and expected logical content. Tests must open reference-created files, reopen implementation-created files, and reject invalid magic/version/checksum files without mutating them.

Expected: 100% represented content parity and exact expected open outcomes in both implementation directions.

### 4. Transactions and recovery

Run transaction and recovery tests for managed commit, managed rollback, manual commit, manual rollback, drop rollback, read snapshots, commit-boundary interruption, alternate metadata recovery, insufficient storage, oversized entries, and read-only rejection.

Expected: later readers observe only committed generations; each reopen selects the expected metadata generation; rejected operations preserve prior state.

### 5. Concurrency and locking

Run concurrency tests with at least 32 read transactions and one serialized writer, plus incompatible cross-process open attempts using selected timeout behavior.

Expected: every reader retains a valid snapshot; writers never interleave; an old read transaction that spans file growth/remap neither blocks the writer nor observes torn/new-generation content; lock conflicts return actionable errors without corruption.

### 6. Statistics and copy

Run statistics and copy tests for database, transaction, and bucket snapshots; explicit sync; write-to-writer; and copy-to-file. Verify snapshots are not later mutated by commits and copied output equals transaction size/content.

Expected: observable values and copied bytes match the pinned reference behavior represented by tests and fixtures.

### 7. Memory-safety and dependency gate

Verify the FR-045 unsafe allowlist: page/meta/freelist/node decoding is pure-safe little-endian; integration tests, examples, and benchmarks contain no unsafe; the library has only the documented writable-file mapping and transaction-arena lifetime boundaries. Mapping/locking go through `memmap2`/`fs4`; internal locks use `parking_lot` (no poisoning panics). Confirm `once_cell`/`memoffset` are replaced by std and `bytemuck`/`bytes`/`fnv` are retained by explicit user decision (T248) as manual-code/future-use dependencies, not active codec paths. Internal unsafe in dependencies is allowed.

Run `scripts/check-allowlist.sh` and the `unsafe_audit_matches_fr045_allowlist` test. The script permits exactly four audited operations: two writable-file `memmap2` constructors and two lifetime-branding transitions in src/db.rs and src/tx.rs.

Expected: `cargo clippy --all-targets -- -D warnings` passes; the forbid attributes and source audit both pass; malformed mapping/page inputs return actionable errors without panic; dependency list matches the plan's crate strategy.

## Slice completion gate

A slice is complete only when its interface/B+tree scenarios existed first, the minimal implementation passes all mandatory commands, relevant recovery/compatibility/concurrency scenarios pass, public documentation/examples cover the behavior, and no benchmark-driven change was accepted before correctness.

## B+tree engine validation (2026-12-02 complete-engine plan)

Run after the live engine lands (phases P1–P6). These prove the B+tree mechanics, not just output ordering.

### 8. Node mechanics (FR-026 split/merge/rebalance)
- Prereq: `cargo test --lib node` (mechanic-level unit tests).
- Expect: `split` yields ≥2 page-sized nodes and creates a parent on root split; `split_index` honors MinKeysPerPage=2 + FillPercent; `rebalance` merges underfilled siblings and collapses a single-child root branch; branch nodes split (depth grows beyond 2).

### 9. Multi-level tree & lazy loading
- Scenario: insert ≥10k keys into one bucket; assert durable tree depth > 2 (fanout-bounded) by inspecting branch pages; reopen and traverse in order.
- Expect: depth ≈ log_fanout N (not fixed 2); begin cost O(touched), not O(DB) (lazy materialization).

### 10. Page/node-stack cursor
- Scenario: cursor first/last/seek/next/prev across a multi-level bucket incl. nested-bucket entries (value None); delete positioned record; reject positioned bucket.
- Expect: correct order/boundaries; traversal O(log n + steps); `IncompatibleValue` on bucket delete.

### 11. Incremental COW spill & inline
- Scenario: commit a small edit to a large tree; assert only dirty pages rewritten (freelist/alloc counters); small bucket written inline (root=0) and read back.
- Expect: write amplification O(dirty); inline layout matches reference; Go reads the file.

### 12. Compatibility regression
- Command: `cargo test --test interop` (must remain 11/11) + `./tests/fixtures/bbolt/v1.4.0/generate.sh`.
- Expect: byte-format parity preserved; deep Go trees round-trip without depth collapse.

### 13. Performance baseline (FR-025, after correctness gates)
- Command: `cargo bench -- --save-baseline zero-copy-v1` — point get, ordered range scan, update/commit, remap churn, and 32-reader/one-writer churn.
- Expect: a host-local baseline is recorded after all correctness/recovery/compatibility/safety gates. A later same-host run must use `--baseline zero-copy-v1`; no required scenario may regress more than 5%.
- Recorded 2026-12-10 evidence: `verify/evidence/performance/zero-copy-v1.json` (host, commit, required-case means, ratios, PASS/FAIL).

### 14. Default zero-copy snapshot
- Prereq: seed enough data to force growth/remap, begin a read transaction, hold a key/cursor view, then run multiple writer commits.
- Expect: the old read transaction returns its original key/value snapshot; the writer commits without waiting for it; cursor traversal performs no allocation per record; dropping the reader releases its old snapshot.

### 15. Mapping failure boundary
- Prereq: inject or platform-simulate open-time and commit-time mapping failure without corrupting a valid database.
- Expect: open fails actionably and exposes no DB handle; failed commit remap rolls back metadata/freelist visibility and leaves the prior mapping generation current; existing readers remain panic-free; there is no file-read fallback.

## Industrial equivalence validation (2026-12-06 complete-plan)

### 16. Package and import identity

```sh
cargo metadata --no-deps --format-version 1 | jq -e '.packages[] | select(.name == "boltdb-rs") | .targets[] | select(.kind | index("lib")) | .name == "boltdb"'
grep -RInE 'boltdb_rs::|use boltdb_rs::' README.md docs src tests examples benches --exclude-dir=target && exit 1 || true
```

- Expect: Cargo package is `boltdb-rs`, library target is `boltdb`, supported examples use `boltdb::DB`, and no supported `boltdb_rs` path remains.

### 17. Direct public examples

Run every required direct target through the contract runner:

```sh
scripts/run-examples.sh
```

The runner must execute at least:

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

- Expect: all ten targets exist independently, use only `boltdb` public imports, run deterministically without flags/environment setup, and print/assert their committed outcomes.
- Contract check: `cargo nextest run --test examples_contract`.

### 18. Grouped workflow examples

Run the four companion workflows:

```sh
cargo run --example grouped_bucket_workflow
cargo run --example grouped_cursor_workflow
cargo run --example grouped_db_transaction_workflow
cargo run --example grouped_tx_durability_workflow
```

- Expect: bucket put/delete/foreach, forward/reverse cursor traversal, update/view/begin, and rollback/copyFile clusters run as complete workflows.
- Expect: grouped rows link every related Go source but do not replace the ten direct example rows.

### 19. Conversion ledger and external bundle

```sh
python3 scripts/make-verification-datasets.py
cargo nextest run --test examples_contract
scripts/run-verification.sh --bbolt-dir /path/to/bbolt-v1.4.0 --output-dir target/verification --profile smoke
jq -e '.verdict == "PASS" and ([.rows[] | select(.scope == "release" and .status != "PASS" and .status != "EXCLUDED")] | length == 0)' target/verify/evidence/verification-report.json
```

- Expect: the ledger has no duplicate/unmapped in-scope row, every artifact/comparator exists, all dataset hashes match, latest runs are not pending, and the report pins both bbolt and boltdb-rs revisions.
- Failure expectation: any mismatch emits a machine-readable row with expected/actual evidence, hashes, and a reproduction command; release is blocked.

### 20. LLM-assisted provenance audit

Inspect the provenance fields exposed by the ledger/report or run the dedicated contract audit when present.

- Expect: every materially LLM-assisted artifact records model/tool/version, task/prompt digest, human reviewer/date, contracts, and evidence links.
- Expect: generated status never bypasses dynamic, differential/model, recovery/compatibility, formal/bounded/DST, unsafe-allowlist, or human-review requirements.

## Kani coverage validation (2026-12-06 complete-plan)

### 21. Kani feature coverage and release gate (FR-062)

Prerequisite: install the pinned `verify/formal/kani.json` toolchain (Kani 0.68.0, CBMC 6.11.0) for the release gate. Ordinary `cargo test`/`cargo nextest run` must not require Kani.

```sh
cargo kani --version
cargo kani list --format json
cargo kani --output-format terse
scripts/verify.sh kani
cargo nextest run --test verification_contract
```

- Expect: every harness registered in `verify/formal/kani/harnesses.json` exists under `verify/formal/kani/<feature>.rs`, proves its named bounded property, and passes; no Kani file exists under `verify/formal/src/`; no separate `samples/` tree exists; and no unregistered, duplicate, or retired harness remains.
- Expect: `scripts/verify.sh kani` fails when Kani is absent or does not match the pin during release/integrated verification; a local skip is allowed only outside release evidence.
- Failure expectation: a missing manifest row, unregistered proof, duplicate proof name, or version mismatch blocks release just like a failing proof.
