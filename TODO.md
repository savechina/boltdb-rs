# boltdb-rs

## bbolt v1.4.0 port status

- [X] Complete the standard-engine foundation: metadata/file format, pages,
      freelist, copy-on-write transactions, and durable recovery.
- [X] Implement the public DB/Tx/Bucket/Cursor API, nested buckets, ordered
      records, sequences, statistics, batch, snapshot export, and limits.
- [X] Preserve the pinned bbolt v1.4.0 file-format and transaction boundaries.
- [X] Verify traceable behavior equivalence with the 299-row external
      conversion report against etcd-io/bbolt v1.4.0.
- [X] Establish the Rust test corpus: API/file-format contracts, recovery,
      B+tree engine and model tests, zero-copy snapshot tests, interop fixtures,
      and concurrency suites.
- [X] Add ten public-API structured fuzz targets and the Shuttle DST gate.
- [X] Add Criterion point-read, scan, commit, remap-churn, and reader/writer
      benchmarks with the release budget workflow.
- [X] Publish ten direct bbolt example mappings and four grouped workflows.

## Verification gates

- [X] `cargo fmt --check`
- [X] `cargo clippy --all-targets -- -D warnings`
- [X] `cargo nextest run`
- [X] `cargo test --doc`
- [X] `cargo doc --no-deps`
- [X] `scripts/run-fuzz.sh`
- [X] Inline `tests/deterministic_simulation.rs` DST (512 smoke; 4,096 via the integrated gate)
- [X] `scripts/run-examples.sh`
- [X] `cargo bench --bench foundation -- --quick`
- [X] `tests/property_verification.rs` (stable-toolchain Proptest + independent model)
- [X] `verify/formal/kani/` (29 harnesses across 7 feature modules) + `scripts/verify.sh kani` (fail-closed bounded proof gate)
- [X] Pinned bbolt Go reference suite
- [X] `scripts/run-verification.sh --profile release`

The historical Go-file checklist is superseded by the conversion ledger.
Literal one-to-one source-file porting is not the acceptance criterion; the
ledger maps each bbolt behavior/test/example to its executable Rust evidence.
