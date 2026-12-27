# Verification ladder

Run gates in order. Correctness and compatibility precede performance.

| Gate | Command | Expected result | Owns |
|---|---|---|---|
| Format | `cargo fmt --check` | exit 0 | Source formatting; no semantic evidence. |
| Lint | `cargo clippy --all-targets -- -D warnings` | exit 0 | Type-aware lint; panic lints for the non-test library. |
| Surgery/all-features gates | `cargo clippy --all-targets --all-features -- -D warnings`; `cargo nextest run --features surgery`; `cargo test --doc --features surgery`; `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features` | exit 0 | Surgery module, xray helpers, and cfg-split public exports compile, pass tests/doctests, and stay warning-free in CI and release gates. |
| Unsafe allowlist | `scripts/check-allowlist.sh` | `allowlist ok` | Exactly the four FR-045 unsafe boundaries (lifetime branding and mapping construction) are audited and function/line-bound; unsafe-generating derives, typed casts, and `bytemuck::try_pod_read_unaligned` are forbidden. |
| Examples | `scripts/run-examples.sh` | all catalog examples pass | Fourteen shipped example mappings compile/run and match the pinned Go output; a regression fails the gate. |
| Unused dependencies | `cargo machete` | no unused dependencies | Every declared dependency is wired into the production/test path; no verify-ignore metadata is allowed. |
| Panic inventory | `scripts/check-panic-allowlist.sh` | `panic allowlist ok` | Every production `assert!` is audited; stale allowances fail. |
| Documentation coverage | `scripts/check-doc-comments.sh` | `documentation comments ok` | Every exported public API item and production struct/field under `src/` has non-empty required rustdoc; fixture/repository tests pin behavior. |
| Reference surface ledger | `scripts/build-reference-symbol-ledger.py --check --bbolt-dir <pinned bbolt>` | `reference ledger up to date (241 symbols)` | Every exported bbolt v1.4.0 symbol is classified in `contracts/reference-symbols.md`; `tests/reference_surface.rs` checks both directions against `api-contract.md` §§1–10 and compiles non-library path probes (`boltdb::Page`, `Surgery`, `Repair`, `Command`) expecting resolution failure. CI runs the live check in `lint` against commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`; local tests skip the live check only when `BBOLT_ROOT` is unset. |
| Fast tests | `cargo nextest run` | all tests pass | Unit, integration, recovery, B+tree model, concurrency, durability, Go interop. |
| Docs | `cargo test --doc` | all doctests pass | Public examples and rustdoc snippets. |
| Docs build | `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` | exit 0 | API documentation links and warnings; independent of the coverage audit. |
| TLA+ | `scripts/verify.sh tla` | TLC reports no error clean and the declared violation for each defect | Eight bounded [models](../verify/specs/README.md) and their declared negative controls in `outcomes.json`. |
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
- Evidence: `verify/evidence/`; strict audit is `python3 scripts/validate-verification.py --strict`; release requires `--strict --require-fuzz`.
- Evidence landing (FR-069/SC-039): land guarded implementation changes first without `verify/evidence/*`, regenerate the manifest, report, fuzz/Kani/performance markers, and requirements traceability on the clean tree at that revision, then commit only `verify/evidence/*`. Each artifact records the SHA-256 digest of the git tree entries for its guard paths from `scripts/evidence_guard.py` (package-version metadata in `Cargo.toml`/`Cargo.lock` is normalized, and `docs/specs/001-bolt-foundation/parity-matrix.md` is a manifest input); commits that do not change those guard paths (docs, CI, developer tooling, package version bumps, rebases, or the evidence commit itself) keep the evidence fresh. `scripts/refresh-verification-evidence.py` is the single refresh path used by `release.sh` and the integrated gate: it refuses dirty guard trees, never invents a digest for stale artifacts, aligns revisions and cross-file hashes, and fails closed with the exact rerun command. Release rebinding verifies that evidence digests still match the release tree and fails closed when they do not. `scripts/write-kani-evidence.py` refuses a dirty Kani guard tree, and the validator rejects digest mismatches and any marker evaluated on a dirty guard tree regardless of its recorded revision; weekly fuzz evidence also records and validates its implementation-tree digest. Negative probes pin the refusals.
- Evidence bundle binding (FR-069/SC-039): the manifest and report record the implementation revision and guarded tree digest; the evidence-only commit lands after that revision with the skip-free Kani marker, passing fuzz evidence, and regenerated performance marker. The guard sets are intentionally narrowed per artifact (for example `scripts/release.sh`, `Makefile`, and other developer tooling are not release-verification inputs).
- Miri: pure `node::engine_tests`, `freelist::tests`, `common::page::tests`, `common::bucket::tests`, `node::nodedata_tests`, and `page_graph pure_` run without global `-Zmiri-disable-isolation`; I/O-backed cursor/transaction/interop suites stay outside Miri.
- Mutation: the `mutation` job in `.github/workflows/ci.yml` pins `cargo-mutants 27.1.0` and runs `scripts/run-mutation-budget.sh` over `src/node.rs`, `src/cursor.rs`, `src/freelist.rs` with the 90% named-function / 85% overall budget (timeouts count as caught). The job runs eight cargo-mutants shards in parallel (`--shard I/8 --no-budget`), each with a 300-minute `timeout-minutes` budget; a follow-up `mutation-budget` job merges the shard outcomes with `scripts/merge-mutation-shards.py` and enforces the budget once; both named and overall ratios exclude unviable (non-compiling) mutants. `scripts/mutation-budget.py` writes `verify/evidence/mutation/last-run.json` (`baseline` on the first run, `enforced` afterwards, failing below budget) validated by `verify/evidence/schemas/mutation-evidence.schema.json`.
- Fuzz seed: `scripts/run-fuzz.sh` defaults `FUZZ_SEED` to the CI seed `20261208`, passes it as `-seed`, and the evidence writer exits 2 if the seed is empty; `verify/evidence/fuzz/last-run.json` records the seed for every target. `verify/evidence/fuzz/weekly-last-run.json` records the latest scheduled 200,000-run-per-target extended run and its workflow provenance; instrumentation flags are emitted by the target harness at runtime rather than hardcoded by the runner.
- Performance evidence: `verify/evidence/performance/last-run.json` is bound to the implementation revision and the performance guard tree digest, and records measured Criterion means, baselines, ratios, and PASS status for all six budget cases; `scripts/validate-verification.py --strict` rejects stale digests or mismatched measurements.

## Invariant ownership

| Invariant | Primary gate |
|---|---|
| Page/meta/bucket byte layout and bounds | Kani format harnesses, `tests/format_constants.rs`, `tests/file_format.rs` |
| Transaction state and commit publication | Kani tx-state harness, TLA+ `BoltCommit.tla`/`BoltBtree.tla`, `tests/transaction.rs`, `tests/commit_order.rs` |
| B+tree split/merge/rebalance | Verus tree contracts, Kani arena harness, `tests/btree_engine.rs`, `tests/btree_rebalance.rs`, `tests/btree_regime.rs`, model tests |
| Recovery and metadata selection | `tests/recovery.rs`, Kani meta harness, TLA+ `SelectionHighestValid`/`AlternatePublication` |
| Freelist spans and reuse | Kani freelist harness, `tests/transaction.rs`, `tests/durability_parity.rs`, `tests/bucket_namespace.rs`, page-graph checker |
| Zero-copy snapshot lifetime | `tests/zero_copy_read.rs`, `tests/deterministic_simulation.rs`, `tests/verification_contract.rs` |
| Go/Rust file compatibility | `tests/interop.rs`, `tests/differential_replay.rs`, fixtures, external verification report |
| Panic-free public failure paths | panic lint, `scripts/check-panic-allowlist.sh`, recovery/fuzz gates |
| API and internal type documentation | `scripts/check-doc-comments.sh`, `tests/documentation_contract.rs`, `tests/verification_contract.rs` |
| Reference public-surface completeness | `scripts/build-reference-symbol-ledger.py --check`, `tests/reference_surface.rs`, `tests/api_surface.rs`, lint CI oracle checkout |
| Freelist reload and reader gaps | TLA+ `BoltFreelist`, Kani `freelist_reader_gap_membership`, Rust freelist tests and pinned Go overlay |
| Reader snapshot/pin exclusion and locked order | `tests/deterministic_simulation.rs:pending_release_waits_for_an_in_flight_reader_begin`, `tests/deterministic_simulation.rs:reader_pin_is_atomic_with_snapshot_under_writer_release`, `tests/hidden_state_inventory.rs` |
| Reference-equivalent statistics and counters | `tests/interop.rs:bucket_stats_match_go_on_both_implementations_files`, `tests/transaction.rs:bucket_stats_match_reference_table`, `tests/transaction.rs:tx_stats_count_rebalance_and_split_like_the_reference` |
| Performance budget | `benches/foundation.rs`, `scripts/check-performance-budget.sh` |
| Unsafe FFI/memory boundary | `scripts/check-allowlist.sh`, `tests/api_contract.rs:unsafe_audit_matches_fr045_allowlist`, `docs/unsafe.md` |
| Example/dependency integrity | `scripts/run-examples.sh`, `cargo machete`, `tests/examples_contract.rs` |
| Surgery feature surface | `--all-features` Clippy/rustdoc/doctest gates, `cargo nextest run --features surgery`, `tests/surgery.rs`, `tests/cli_parity.rs` |

A gate that cannot run must fail release rather than report a pass. Local skips
are allowed only with an explicit reason and must not be copied into evidence.
