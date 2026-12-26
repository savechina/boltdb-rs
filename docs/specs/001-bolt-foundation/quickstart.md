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
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
scripts/check-doc-comments.sh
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

Verify the FR-045 unsafe allowlist: page/meta/freelist/node decoding is pure-safe little-endian; integration tests, examples, and benchmarks contain no unsafe; the library has only the documented writable-file mapping and transaction-arena lifetime boundaries. Mapping/locking go through `memmap2`/`fs4`; internal locks use `parking_lot` (no poisoning panics). Confirm `once_cell`/`memoffset` are replaced by std and `bytemuck`/`bytes`/`fnv` are actively wired under ED9 (`fnv` for the metadata checksum, `bytes` for page and inline storage, non-derive `bytemuck` for page/slot zeroing) with zero `cargo-machete` ignores. Internal unsafe in dependencies is allowed.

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
jq -e '.verdict == "PASS" and ([.rows[] | select(.scope == "release" and .status != "PASS" and .status != "EXCLUDED")] | length == 0)' target/verification/verification-report.json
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

## Remediation validation (2026-12-14 review findings)

Validates Phase 38 (`plan.md` "Remediation Architecture"). Prerequisite: Go toolchain for the interop checks (`tests/interop.rs` builds `tests/go/bin/interop`). Decisions ED2–ED10 were confirmed on 2026-12-14; a scenario marked with one uses the confirmed decision. Each scenario is written and verified red locally before its fix, then landed with its fix in one green commit.

### 22. Engine regressions at a small page size (ERF-001, ERF-002, ERF-003, ERF-004, ERF-005, ERF-006, ERF-007, ERF-011, ERF-017, ERF-018; slices 38.1–38.4, 38.10)

```sh
cargo nextest run --test btree_rebalance --test bucket_namespace --test cursor_contract --test page_test --test commit_cost
```

- Expect after the fix: every test passes, each file written by a test is accepted by the reference check (`go_check`), and no test uses `no_sync` to hide the commit order.
- Failure expectation before the fix: R1 and R2 lose `k0014` and `k0015`; R3 sees 12 of 47 records in the transaction; R4 reports 13 of 99 seeks missing; R5 writes a page-0 separator; R6 returns `Invalid`; R7 and R8 return `BucketNotFound`; R9 loses bucket `a`.
- Regression names per finding: ERF-002 `merge_survivor_is_rewritten` (R2), ERF-003 `prepend_split_writes_no_page_zero_separator` (R5), ERF-005 `seek_at_leaf_end_continues_to_next_leaf` (R4), ERF-006 `traversal_skips_leaves_emptied_in_the_transaction` (R3).
- Also covers: ERF-011 (`leaf_with_four_entries_does_not_split`, `rebalance_threshold_follows_fill_percent`), ERF-018 (`mapped_binary_search_matches_linear_scan` in `src/common/page.rs`), and ERF-017 (`tests/commit_cost.rs` records the `page_count = N + 3` baseline before T330 and asserts `page_count` independent of N after it).

### 23. Page-graph invariant checker (ERF-004, ED6; slice 38.0)

```sh
cargo nextest run --test page_graph
```

- Expect: on every fixture and on every file produced by scenario 22 the checker reports no violation: no page-0 or out-of-range reference, no double reference, reachable and free pages disjoint, no unreachable unfreed page (except with the no-freelist-sync sentinel), keys strictly ordered, each separator equal to its child's first key. Its corrupt-image unit tests fail for each seeded defect (a page-0 reference, a leaked page, a double reference, a misordered leaf).
- Failure expectation: the R1 file at `99b33dc` reports `unreachable unfreed` and a misordered leaf.

### 24. Commit order and reader pin (ERF-008, ERF-009; slice 38.4; ED4)

```sh
cargo nextest run --test commit_order --test deterministic_simulation --test recovery
```

- Expect: the recorded `(write, sync)` trace of a commit that does not grow the file shows a data sync after the last data or freelist page write and before the metadata write; growth syncs route through `sync_file()` and appear in the trace; an injected failure at data sync or meta write leaves the previous state openable and `datasz` unchanged; a parity-free recovered file (odd txid in slot 0) commits to the non-active slot without overwriting or zeroing the sole valid meta copy (ERF-020); `BOLTDB_TEST_MAPPING_FAILURE` is inert in release builds (ERF-019); the Shuttle schedule that interleaves a reader begin with a writer commit and the next writer's pending release keeps every reader view intact over `DST_ITERATIONS` schedules.
- Failure expectation before the fix: no data sync appears between the last data write and the metadata write.

### 25. Small-page regimes in the randomized gates (ERF-014, ED6; slice 38.6)

```sh
cargo nextest run --test property_verification --test btree_model
PROPERTY_CASES=1024 cargo test --test property_verification put_delete_operations_match_btree_map_across_reopen -- --exact
scripts/run-fuzz.sh
```

- Expect: every case ends with reopen and the model comparison; each regime's effectiveness assertion holds (`depth ≥ 2`, `leaf_page_n ≥ 3` after reopen); the default run stays under 60 seconds and the integrated run under 10 minutes.
- Failure expectation: reverting the fix for any of ERF-001 to ERF-007 makes at least one of these gates fail.

### 26. Differential replay against the reference (ERF-015, ED2; slice 38.5)

```sh
DIFF_CASES=16 cargo nextest run --test differential_replay --test differential_corpus
```

- Expect: for every seed, every step record and every post-commit snapshot are equal in Rust and in the reference, errors compared by class; the reference consistency check accepts the Rust file; the two excluded steps (cursor `delete` then `next`, move into a descendant) are named in the report; every file in `tests/corpus/differential/` replays with the same result.
- Failure expectation: a mismatch is reduced to a minimized operation list and saved as a corpus file; the test prints the file name.

### 27. Formal models, checklists, and AI-code gates (ERF-012, ERF-013, ERF-016; slices 38.7–38.9; ED5–ED7)

```sh
scripts/verify.sh tla
scripts/verify.sh kani
cargo nextest run --test formal_coverage_contract --test hidden_state_inventory
cargo +nightly miri test --lib common::page::tests
cargo +nightly miri test --lib common::bucket::tests
cargo +nightly miri test --lib node::nodedata_tests
cargo +nightly miri test --lib node::engine_tests
cargo +nightly miri test --lib freelist::tests
cargo +nightly miri test --test page_graph pure_
```

- Expect: TLC finds no violation for `BoltCommit` (retaining `FR-049`/`B5` batch, resize-failure, stale-handle, close-wait, and lock-order invariants) and `BoltBtree` without defects, and a violation of the named invariant for each entry of `verify/specs/outcomes.json`; the outcome matrix names ERF-001 to ERF-009; Kani `split_index_is_bounded` exercises `count <= 5` (threshold branch reachable) and `collapse_root` passes; no checklist item contradicted by a finding is ticked; every cited invariant, proof, and test name resolves; pure Miri suites pass under strict Miri isolation (no global `-Zmiri-disable-isolation`) separately from file-I/O fixture sweeps.
- Scheduled (`ci.yml` `mutation` job): the mutation summary meets the stated budget (at least 90 % caught in the named rebalance, split, spill, seek, next, and prev functions and at least 85 % overall); a surviving mutant in a named function fails the job.

### 28. Shape A constants, verified crates, and Rust hygiene (ERF-021, ERF-022; ED9, ED10; slices 38.0b–38.9)

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --doc
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
scripts/check-allowlist.sh
scripts/check-panic-allowlist.sh
cargo machete
cargo nextest run --test format_constants --test verification_contract
```

- Expect: all cross-module constants live in `src/common/types.rs` (Shape A), public `MAX_KEY_SIZE`/`MAX_VALUE_SIZE` remain exported, `bytes`/`fnv`/non-derive `bytemuck` are actively wired with zero `cargo-machete` ignores, crate-wide `#![allow(clippy::mut_from_ref, ...)]` and `src/node.rs` `#![allow(dead_code)]` are gone, `ci.yml` targets `master` and runs `check-allowlist.sh` in `lint` and fuzz/integrated verification before report validation in `release-gate`.

### 29. Evidence and closure (ERF-010; slice 38.11)

```sh
scripts/run-integrated-verification.sh
cargo nextest run
```

- Expect: the evidence bundle names the checked-out revision, `verification_evidence_is_not_stale_for_the_checked_out_revision` passes, and the default gate is fully green. Until ERF-001 to ERF-009 and ERF-019 to ERF-023 are fixed, that one test stays red by decision and the bundle is not regenerated.
- Closure (T333): ERF-001 to ERF-023 are fixed and the evidence bundle is regenerated at the checked-out revision; scenarios 22–29 are the executable regression, formal, differential, gate, and closure record.

## Documentation-comment validation (FR-063/SC-033)

### 30. Exported-item and struct/field documentation audit

```sh
scripts/check-doc-comments.sh
cargo nextest run --test documentation_contract --test verification_contract
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```

- Expect: `scripts/check-doc-comments.sh` exits 0 and prints a summary with zero missing required items; every exported public API item and every production struct/field under `src/` has a non-empty outer rustdoc comment covering the required content; synthetic fixtures prove missing public items, enum variants, private struct fields, ordinary comments, and empty docs fail, while `#[doc = "..."]`, `#[cfg(test)]`, and excluded test-only files behave as specified; the rustdoc warning gate remains independently green.
- Scope: library production source under `src/` only; tests, examples, benches, fuzz targets, formal-helper crates, `src/testing.rs`, `src/formal_pin.rs`, and `#[cfg(test)]` blocks/items are excluded. Contract: [contracts/documentation-coverage.md](contracts/documentation-coverage.md).

## Convergence and release-readiness validation (2026-12-15 review findings)

Validates `plan.md` "Remediation Architecture: 2026-12-15 Convergence and Release-Readiness Findings". Prerequisites: Go toolchain (the interop tests build `tests/go/bin/interop` from source and fail closed when it cannot be built), `cargo-mutants 27.1.0` for scenario 35.

### 31. Reader pin excludes the writer's pending release (CER-001; slice 39.1; CD-1)

```sh
cargo nextest run --test deterministic_simulation --test hidden_state_inventory
```

- Expect: the child-process schedule `pending_release_waits_for_an_in_flight_reader_begin` parks a reader between its snapshot and its pin (`BOLTDB_TEST_PARK_BEGIN_READ=before_pin`), observes that `begin_writable()` does not complete within the watchdog, creates the release file, and then sees the writer proceed and the reader read its snapshot; the Shuttle scenario `scenario_pending_release_cannot_pass_an_unpinned_snapshot` keeps the reader's records intact over `DST_ITERATIONS` schedules while a writer frees and reallocates pages of an unpinned snapshot; `tests/hidden_state_inventory.rs` names the `meta_lock` row and `docs/arch.md` §7a lists the lock order `rwlock → meta_lock → current_mapping → meta0/meta1 → freelist`.
- Failure expectation before the fix: the child observes `begin_writable()` completing while the reader is parked and exits with the "release passed an unpinned snapshot" code.

### 32. Reference-equivalent bucket statistics (CER-002, CER-003; slice 39.2; CD-2)

```sh
cargo nextest run --test interop --test transaction --test api_parity
```

- Expect: `bucket_stats_match_go_on_both_implementations_files` compares the JSON `BucketStats` of every bucket path from `tests/go/bin/interop stats <db>` with `Bucket::stats()` on every Go-written fixture and on the Rust-written merge/deep/prepend regime files, field by field; `bucket_stats_match_reference_table` reproduces the `TestBucket_Stats` expectations at 4096 and 16384 byte pages (LeafPageN 7/3, LeafOverflowN 10, KeyN 501, Depth 2, BranchInuse 149/73, LeafInuse formula); `freelist_inuse` is 0 on an empty freelist; `writable_bucket_stats_include_staged_edits` and `bucket_stats_subtree` still pass (documented staged deviation); `parity-matrix.md` rows 40–46 cite these tests.
- Failure expectation before the fix: the differential reports LeafPageN 20→9 and LeafAlloc 327680→147456 for the probe bucket, and the reference table fails at both page sizes.

### 33. Transaction counters (CER-004; slice 39.3; CD-3)

```sh
cargo nextest run --test transaction --test verification_contract
```

- Expect: `tx_stats_count_rebalance_and_split_like_the_reference` reports `split ≥ 1` after a splitting transaction and `rebalance ≥ 1`, `rebalance_time_ns ≥ 0` after a deleting transaction; `rebalance_statistics_remain_zero_as_documented` is removed; `api-contract.md` and `docs/arch.md` §7b describe counted counters and no longer cite D6.
- Failure expectation before the fix: `split` and `rebalance` stay 0 after both transactions.

### 34. Evidence bound to a committed implementation (CER-005, CER-006; slices 39.4, 39.9)

```sh
FUZZ_SEED=20261208 scripts/run-integrated-verification.sh
cargo nextest run --test verification_contract
```

- Expect: with a dirty `src`/`tests`/`examples`/`benches`/`fuzz`/`scripts`/`verify` tree and evidence recorded at `HEAD`, `verification_evidence_is_not_stale_for_the_checked_out_revision` fails with the dirty-tree message; after the implementation commits land and the bundle is regenerated, the same test passes with `recorded` equal to the implementation commit; `verify/evidence/fuzz/last-run.json` records `seed: 20261208` for all ten targets; `manifest.json` names a commit that contains the Phase 38 sources.
- Failure expectation before the fix: the staleness test passes on the dirty tree and `last-run.json` records `seed: null`.

### 35. Mutation budget gate (CER-007; slice 39.5; CD-5)

```sh
cargo mutants --version            # 27.1.0
scripts/run-mutation-budget.sh     # wraps cargo mutants + scripts/mutation-budget.py
cargo nextest run --test verification_contract
```

- Expect: the first run writes `verify/evidence/mutation/last-run.json` with `mode: baseline` and exits 0; a later run with `named.ratio < 0.90` or `overall.ratio < 0.85` exits non-zero and the CI `mutation` job fails; `mutation_budget_evidence_is_recorded_and_enforced` pins the schema, the CI step, and the two constants; `contracts/industrial-verification.md` §5 lists ten fuzz targets and the mutation evidence.
- Failure expectation before the fix: the job only writes a step summary and no evidence file exists.

### 36. Checklist re-certification (CER-008; slice 39.6)

```sh
scripts/check-allowlist.sh && scripts/check-panic-allowlist.sh && scripts/check-doc-comments.sh
grep -c '^- \[ \]' docs/specs/001-bolt-foundation/checklists/*.md
```

- Expect: the 17 ERF-013 items are ticked with their passing test names (or remain open with a stated reason), the spec's 2026-12-14 remediation status records the re-certification, and every citation check still passes.
- Failure expectation before the fix: 17 unticked rows name existing tests as "evidence required".

### 37. Reference surface completeness (CER-009; slice 39.7; Phase 42–43)

```sh
cargo nextest run --test api_surface
grep -n 'StrictMode\|GoString' docs/specs/001-bolt-foundation/api-contract.md
```

- Expect: `api-contract.md` §9 lists `DB.StrictMode`, `DB.String`, and `DB.GoString` as Provided (Phase 42); after Phase 43 the ledger has 241 Provided / 0 Excluded, §10 names no library symbol, and `tests/api_surface.rs` plus `tests/reference_surface.rs` prove every non-public surface remains unreachable.

### 38. Packageable crate (CER-010; slice 39.8; CD-6)

```sh
cargo package --allow-dirty --list
cargo package --allow-dirty           # dry run; cargo publish --dry-run at release time
cargo nextest run --test verification_contract
```

- Expect: the list contains only `src/**`, `examples/**`, `Cargo.toml`, `LICENSE`, `README.md` (plus the generated `Cargo.lock`); the manifest carries `description`, `license`, `repository`, `documentation`, `readme`, `keywords`, `categories`, and `include`; `CHANGELOG.md` holds an `## [Unreleased]` entry with the v1.4.0 boundary and documented deviations and names no version beyond `0.0.1`; `Cargo.toml` `version` and README's `boltdb-rs = "0.0.1"` are unchanged; `SECURITY.md` exists; `crate_manifest_metadata_and_package_include_are_complete` passes.
- Failure expectation before the fix: 463 packaged files including `verify/`, `tests/`, `docs/`, and `scripts/`.

### 39. Lane-scoped landing (CER-011; slice 39.9)

```sh
git log --oneline origin/master..HEAD
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo nextest run && cargo test --doc
```

- Expect: the Phase 38 and Phase 39 work lands in the order test(btree) → fix(db)/refactor(common) → fix(cursor|bucket|node|tx) → fix(tx) sync+pin → perf(tx) → test harness → verify models/evidence → docs (including the mdBook tree `README.md` links), each commit green on the full gate and named by user-visible capability; the evidence commit follows the last implementation commit.
- Failure expectation before the fix: one uncommitted mass of 69 modified and ~30 untracked files.

### 40. Hygiene follow-ups (CER-012; slice 39.10)

```sh
grep -rn 'const _: () = assert!' src | wc -l     # 0
cargo +nightly kani --version && scripts/verify.sh kani
```

- Expect: every const assertion uses `::core::assert!`, the nightly rustc future-incompatibility report for `src/common/*` disappears from the Kani run, and `NodeArena::free`/`dereference` are gone with `cargo clippy --all-targets -- -D warnings` clean.

### 41. Reference creation mode (PCA-001; slice 41.1; CD-7)

```sh
cargo nextest run --test options -E 'test(=creation_mode)'
grep -n 'pub fn mode' src/db.rs
```

- Expect: `Options::mode(0o600)` creates a new database whose mode bits are `0o600` (umask permitting); the default keeps `0o666 & !umask`; an existing file keeps its mode; a read-only open of a missing path returns `Error::Io(NotFound)` and creates nothing; `Tx::copy_file` still preserves the source mode.
- Failure expectation before the fix: no `mode` builder exists and every new database is created with the process default mode.
- Result (2026-12-17): PASS — all five `tests/options.rs` creation-mode scenarios pass; `api-contract.md` §3 lists the builder.

### 42. Reference surface ledger (PCA-002, PCA-006; slice 41.3; CD-8)

```sh
python3 scripts/build-reference-symbol-ledger.py --bbolt-dir "$BBOLT_ROOT" --check
cargo nextest run --test reference_surface
```

- Expect: the ledger reports 241 symbols (241 provided, 0 excluded after Phase 43) and `--check` is byte-identical; the contract test passes with and without `BBOLT_ROOT` (the live check is skipped, never failed open, when unset); removing a ledger row or changing a classification fails the test.
- Result (2026-12-19): PASS — 241 symbols, 241 provided / 0 excluded; `tests/reference_surface.rs` checks both directions and negative fixtures, and `tests/api_surface.rs` is ledger-driven. (The Phase 42 closure result was 209 provided / 32 excluded before CD-12.)

### 43. Parity assertion-class coverage (PCA-003–PCA-005; slice 41.2; CD-9)

```sh
cargo nextest run --test transaction -E 'test(=bucket_get_returns_none_for_nested_bucket_key) | test(=read_only_commit_returns_tx_not_writable)'
grep -c 'coverage repair pending' docs/specs/001-bolt-foundation/parity-matrix.md   # 0
```

- Expect: both tests pass for inline and spilled children, writable and read-only transactions, and after reopen; rows 4 and 251 carry no pending marker and rows 30, 38, 39, 84, 121, and 194 cite the assertion-class tests.
- Result (2026-12-17): PASS — both direct tests pass; `coverage repair pending` count is 0; rows 4 and 251 and the six assertion-class rows are re-cited.

### 44. Fill percent like the reference (FR-066a; slice 42.1)

```sh
cargo nextest run --test transaction -E 'test(=fill_percent)'
```

- Expect: `fill_percent()` is `0.5` for new and opened buckets; `set_fill_percent(0.05)`/`(1.5)` act as `0.1`/`1.0`; a 1024-byte-page bucket with ~600 records has the Go-equal page count at `1.0` and `0.5`; children do not inherit the parent's value.
- Result (2026-12-17): PASS — defaults/clamps, no inheritance, and Go-equal page counts at 0.1/0.5/0.7/1.0 pass.

### 45. Check, strict mode, page info, and inspection (FR-066b–FR-066h; slices 42.2–42.7)

```sh
cargo nextest run --test transaction -E 'test(=check) | test(=strict_mode) | test(=page_) | test(=inspect)'
tests/go/bin/interop check target/tmp/strict-failed.db   # prior committed state still valid
```

- Expect: `Tx::check` returns no errors on every Rust-produced file and Go-equal messages on the corrupted fixtures; `set_strict_mode(true)` turns a corrupted commit into `Error::CheckFailed` with the prior state intact; `Tx::page` classifies meta/leaf/branch/freelist/free pages and returns `FreePagesNotLoaded` without a loaded freelist; `inspect` reproduces the `TestBucket_Inspect` structure.
- Result (2026-12-17): PASS — `Tx::check` matches Go `check_messages` on misplaced-page and corrupted-leaf fixtures; strict-mode rollback preserves prior state; `Tx::page` classifies all five types and returns `FreePagesNotLoaded` without preload; `inspect` matches the nested/empty/spilled structure.

### 46. Compaction (FR-066i; slice 42.8)

```sh
cargo nextest run --test transaction -E 'test(=compact)'
tests/go/bin/interop check target/tmp/compacted.db
```

- Expect: the compacted file is logically equal to the source (same buckets, keys, values, sequences in order), passes the Go `check`, is no larger than the source after deletion churn, and a small `tx_max_size` yields several destination commits; a non-empty destination returns `Error::BucketExists` like the reference.
- Result (2026-12-17): PASS — Go dump equality and `check` pass; churn space is reclaimed; small `tx_max_size` produces multiple meta generations; duplicate destination bucket names return `BucketExists`.

### 47. Pluggable logging like the reference (FR-067a–FR-067c; Phase 43 T371/T372/T375)

```sh
cargo nextest run --test logger
cargo nextest run --test log_facade
tests/go/bin/interop log target/tmp/log.db
```

- Expect: a default open emits nothing; `env_logger::init()` (or `tracing_subscriber` + `tracing_log::LogTracer::init()`) makes the engine lines appear at target `boltdb` with no boltdb adapter; an installed `Logger` receives the reference lines and the facade stays silent (`Opening db file (...) with mode ...`, `Starting a new transaction [writable: true]`, `Committing transaction <id>`, `Creating bucket "widgets"`, `Putting key "foo"`); the Rust recording-logger lines are equal to the oracle `log` output after path normalization.
- Result (2026-12-18): PASS — `tests/logger.rs` and `tests/log_facade.rs` pass (21 tests); default opens are silent, facade and installed-logger dispatch meet CD-14, and the recording logger matches the oracle `log` mode after path/pointer normalization.

### 48. Write flag and open hook (FR-067d/FR-067e; Phase 43 T373/T374)

```sh
cargo nextest run --test transaction -E 'test(=write_flag)'
cargo nextest run --test options -E 'test(=open_file_hook)'
```

- Expect: `write_flag` 0 is byte-identical to today's `write_to`; a non-zero flag re-opens the path through `open_file` with `O_RDONLY | flag`; the hook receives `O_RDWR | O_CREAT` and `Options::mode` on a writable open; the unset hook keeps the `OpenOptions` path byte-identical.
- Result (2026-12-18): PASS — `tests/transaction.rs` write-flag cases and `tests/options.rs` open-hook cases pass; flag 0 preserves snapshot bytes, flag re-open outputs pass the Go `check`, and hook flags/mode/default-path assertions pass.

### 49. Reference CLI as an example binary (FR-068a; Phase 44 T378)

```sh
cargo build --example bbolt --features surgery
cargo nextest run --test cli_parity
```

- Expect: `examples/bbolt.rs` exposes the reference subcommands (`info`, `stats`, `dump`, `page`, `page-item`, `buckets`, `keys`, `get`, `pages`, `bench`, `compact`, `check`, `inspect`, `version`, `surgery …`) with the reference output and exit codes; `tests/cli_parity.rs` compares stdout/stderr/exit code with the Go CLI built from the oracle on the shared fixtures.
- Result (2026-12-18): PASS — `tests/cli_parity.rs` builds the Rust example and Go CLI, all listed command comparisons pass (stdout, stderr, exit code), and compacted outputs pass Go `check`.

### 50. Surgery feature, failpoints, and power loss (FR-068b–d; Phase 44 T379–T381)

```sh
cargo nextest run --features surgery --test surgery
cargo nextest run --test failpoint --test powerfailure --test parity_contract
```

- Expect: every surgery product passes the Go `check`; each failpoint surfaces as an error or recovers like the reference (never a panic); every power-loss schedule leaves an openable, committed, `check`-clean generation; `tests/parity_contract.rs` reports 282 mapped / 0 excluded.
- Result (2026-12-18): PASS — `tests/surgery.rs`, `tests/failpoint.rs`, `tests/powerfailure.rs`, and `tests/parity_contract.rs` pass; surgery products pass Go `check`, fault schedules preserve committed generations, and the parity matrix is 282 mapped / 0 excluded.
