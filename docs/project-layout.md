# Project layout

This is a single Rust library crate. The layout deliberately separates the
supported public surface, the behavioral oracle, and generated evidence:

```text
src/
  lib.rs            Public boltdb target and crate contract
  db.rs, tx.rs, bucket.rs, cursor.rs, node.rs, freelist.rs
  common/           Durable page, metadata, inode, and value codecs
tests/
  *.rs              Integration, contract, recovery, compatibility tests
  property_verification.rs      Proptest differential integration gate
  deterministic_simulation.rs   Shuttle DST schedules with generation tags and a coverage self-check
  go/               Single Go module: reference behavior (main.go) + interop harness (interop/)
  data/              Test datasets: inputs and expected outputs used by integration tests
  fixtures/          bbolt v1.4.0 file-format corpus
examples/            Ten direct bbolt mappings, four grouped workflows, the reference CLI example (bbolt.rs), plus foundation
benches/             Criterion release and smoke workloads
fuzz/                Separate cargo-fuzz workspace with ten public-API targets
verify/              Verification: formal crate, models, and evidence bundle
  formal/            One formal crate: Verus proofs (src/) + Kani harnesses (kani/)
    verus.json       Pinned Verus toolchain
    kani/            Kani feature harnesses, manifest, and pinned toolchain
      kani.json      Kani/CBMC/Rust pin
      harnesses.json Named harness inventory
      <feature>.rs   One bounded feature harness; no separate samples tree
  specs/             TLA+/PlusCal state-machine models (BoltCommon.tla, BoltCommit.tla/.cfg, BoltBtree.tla/.cfg, outcomes.json)
  evidence/          Dataset/schema/ledger/report equivalence bundle
scripts/             Re-entry points for examples, fuzz, formal, benchmarks, and the integrated gate
docs/                User guide (src/), architecture design record, migration, verification, and specs/
```

`verify/formal/` is a lone out-of-workspace crate (depends only on pinned
`vstd`, toolchain pinned in `verify/formal/verus.json`) verified by
`scripts/verify.sh verus`. Its Verus mirrors of the page/bucket codecs,
page-element index/span arithmetic, node key-order/split/merge invariants, and
the transaction lifecycle state machine live in `verify/formal/src/` and are
mounted under plain `cargo test` by `src/formal_pin.rs`, which pins them to the
production `PageHeader`/`InBucket`, `MappedPage` boundaries,
`NodeArena::split`/`rebalance`, and `DB`/`Tx` lifecycle. Kani bounded harnesses live only in
`verify/formal/kani/<feature>.rs`, are listed in `harnesses.json`, and are
mounted into the root crate only under `cfg(kani)` (Kani cannot be a Verus
module). `verify/formal/src/` contains no Kani proofs, and there is no separate
`verify/formal/kani/samples/` tree. `verify/specs/` holds the TLA+
commit and B+tree models (`BoltCommit.tla`, `BoltBtree.tla`). This formal tree is validated from the
`tests/` integration crate by `tests/verification_contract.rs`; release and
integrated verification additionally run the fail-closed
`scripts/verify.sh kani` gate against the pinned toolchain and manifest.

User-facing migration and gate navigation live in
[`migration.md`](migration.md) and [`verification.md`](verification.md). The
four permitted `unsafe` sites and their invariants are in
[`unsafe.md`](unsafe.md).

`verify/evidence/` holds the executable compatibility bundle (datasets,
schemas, conversion ledger, and machine-readable report) used by
`scripts/validate-verification.py`, `scripts/run-verification.sh`, and
`tests/verification_contract.rs`.

`fuzz/` is intentionally a separate Cargo workspace. libFuzzer, corpus/artifact
state, and sanitizer instrumentation must not become ordinary test dependencies.
Its manifest depends on this repository root, so every target exercises the
published `boltdb` library surface. `tests/property_verification.rs` provides
the stable-toolchain Proptest gate.

Generated state belongs under `target/`, `fuzz/target/`, `fuzz/artifacts/`,
`fuzz/coverage/`, and `verify/formal/target/`; it is never committed. Deterministic
`fuzz/corpus/*/seed-*` files are tracked; non-seed libFuzzer corpus entries,
artifacts, coverage, and target state are ignored by git. Go interop
executables (`tests/go/bin/`) and local scratch databases are also ignored.
The pinned specification, checklist, contract, parity, and task documents under
`docs/specs/` are tracked source-of-truth artifacts. The global architecture
design record is [`docs/arch.md`](arch.md); the user-facing guide is
[`docs/src/introduction.md`](src/introduction.md).
