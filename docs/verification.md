# Verification ladder

Run gates in order. Correctness and compatibility precede performance.

| Gate | Command | Expected result | Owns |
|---|---|---|---|
| Format | `cargo fmt --check` | exit 0 | Source formatting; no semantic evidence. |
| Lint | `cargo clippy --all-targets -- -D warnings` | exit 0 | Type-aware lint; panic lints for the non-test library. |
| Panic inventory | `scripts/check-panic-allowlist.sh` | `panic allowlist ok` | Every production `assert!` is audited; stale allowances fail. |
| Fast tests | `cargo nextest run` | all tests pass | Unit, integration, recovery, B+tree model, concurrency, durability, Go interop. |
| Docs | `cargo test --doc` | all doctests pass | Public examples and rustdoc snippets. |
| Docs build | `cargo doc --no-deps` | exit 0 | API documentation links and warnings. |
| TLA+ | `scripts/verify.sh tla` | TLC reports no error | Commit protocol, close wait, publication/resize failure, batch retry. |
| Kani | `scripts/verify.sh kani` | all registered harnesses verify | Bounded page/meta/bucket/freelist/arena/tx-state proofs. |
| Verus | `scripts/verify.sh verus` | all proofs verify | Page/bucket/freelist/arena transition contracts. |
| Fuzz | `scripts/run-fuzz.sh` | all targets `DONE`, no artifacts | Public-API malformed input, model, cursor, transaction, durability, freelist, writer. |
| Integrated | `scripts/run-integrated-verification.sh` | exit 0 | Wide property/DST, formal gates, fuzz, evidence contract. |
| Performance | `scripts/run-bench.sh` then `scripts/check-performance-budget.sh --baseline zero-copy-v1` | each case `PASS` | Same-host Criterion budget within 5%. |
| External | `scripts/run-verification.sh --bbolt-dir <pinned> --output-dir target/verification --profile release` | report and strict validation pass | Go/Rust byte and semantic equivalence. |

## Pinned tools and artifacts

- bbolt: v1.4.0, commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`.
- TLA+: jar pinned by `verify/specs/tla2tools.json` (v1.7.4) under `target/verification/`.
- Kani: version pinned by `verify/formal/kani/kani.json`; manifest is `verify/formal/kani/harnesses.json`.
- Verus: version pinned by `verify/formal/verus.json`; resolved from `VERUS_HOME` or `~/.verus`.
- Fuzz: `cargo fuzz` with nightly address sanitizer when available; stable fallback uses `--sanitizer none`.
- Evidence: `verify/evidence/`; strict audit is `python3 scripts/validate-verification.py --strict`.

## Invariant ownership

| Invariant | Primary gate |
|---|---|
| Page/meta/bucket byte layout and bounds | Kani format harnesses, `tests/format_constants.rs`, `tests/file_format.rs` |
| Transaction state and commit publication | Kani tx-state harness, TLA+ `Bolt.tla`, `tests/transaction.rs` |
| B+tree split/merge/rebalance | Verus tree contracts, Kani arena harness, `tests/btree_engine.rs`, model tests |
| Recovery and metadata selection | `tests/recovery.rs`, Kani meta harness, TLA+ selection invariants |
| Freelist spans and reuse | Kani freelist harness, `tests/transaction.rs`, `tests/durability_parity.rs` |
| Zero-copy snapshot lifetime | `tests/zero_copy_read.rs`, `tests/verification_contract.rs` |
| Go/Rust file compatibility | `tests/interop.rs`, fixtures, external verification report |
| Panic-free public failure paths | panic lint, `scripts/check-panic-allowlist.sh`, recovery/fuzz gates |
| Performance budget | `benches/foundation.rs`, `scripts/check-performance-budget.sh` |

A gate that cannot run must fail release rather than report a pass. Local skips
are allowed only with an explicit reason and must not be copied into evidence.
