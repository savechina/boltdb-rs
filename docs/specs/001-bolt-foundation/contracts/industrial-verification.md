# Industrial Verification and Public Example Contract

**Status**: Normative for FR-057–FR-061 acceptance; FR-062 Kani coverage is normative in [kani-coverage.md](kani-coverage.md)  
**bbolt pin**: v1.4.0 @ `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`  
**Public API contract**: [../api-contract.md](../api-contract.md)  
**Durable format contract**: [file-format.md](file-format.md)

> **Compatibility boundary**: the bundle proves the pinned bbolt v1.4.0
> standard-engine surface only. It makes no claim against bbolt `main`, later
> releases, or unreleased API; see
> [main-scope-gap-analysis.md](main-scope-gap-analysis.md).

## 1. Package and library identity

- Cargo dependency/package identity: `boltdb-rs`.
- Public Rust library identity/import path: `boltdb`.
- Supported examples and docs use `boltdb::DB`, `boltdb::Options`, `boltdb::Result`, and related public exports.
- `boltdb_rs` is prohibited in supported README/docs/rustdoc/tests/examples/benches.
- Contract evidence parses Cargo metadata and asserts both identities independently.

## 2. Conversion-equivalence ledger

`verify/evidence/conversion-ledger.json` is authoritative and schema-versioned.

Every row MUST contain:

1. unique stable `id`;
2. kind (`test`, `example`, `benchmark`, `workflow`, or `module-boundary`);
3. pinned bbolt revision plus source path/entry or module anchor;
4. referenced FR/API/file-format contracts;
5. input fixture, generator, or explicit reason no dataset is needed;
6. executable Rust artifact(s);
7. coverage class (`direct`, `represented`, `benchmark-derived`, or `excluded`);
8. named comparator and result schema for in-scope rows;
9. dynamic evidence and, when required by the affected invariant, formal/bounded/DST/property evidence;
10. latest run status and provenance/reviewer.

Coverage semantics:

- `direct`: one source contract maps to a named executable Rust artifact; all ten Go examples use direct runnable examples.
- `represented`: multiple related source contracts map to one broader Rust model/differential/interop/property artifact; all covered contracts are listed.
- `benchmark-derived`: workload/data shape is reused for correctness/model/property validation; timing is never transferred as correctness.
- `excluded`: a validated out-of-scope capability; after Phases 43–44 every pinned v1.4.0 library symbol and every parity-matrix entry point is mapped with zero rows excluded.

CI MUST reject duplicate IDs, missing files/artifacts, unpinned references, pending latest runs, unnamed comparators, incomplete provenance, and in-scope rows without executable evidence.

## 3. Comparator contract

| Mode | Use | Equality rule |
|---|---|---|
| `file-bytes` | files that must be readable in both implementations and format fixtures | exact bytes or canonical durable inventory explicitly declared by the row |
| `semantic-event` | API workflows, cursors, transactions, recovery paths | ordered normalized events and final visible state match |
| `error-kind` | expected operational failures | pinned Rust public error variant maps to the declared Go observable failure class |

Reports MUST preserve actual/expected evidence and a reproduction command for every failure. Comparator normalization MUST be versioned; silently changing it resets affected rows.

## 4. External verification bundle

Minimum bundle:

```text
verify/evidence/
  manifest.json
  conversion-ledger.json
  datasets/*.json
  schemas/*.json
  README.md
```

Runner interface:

```bash
scripts/run-verification.sh --bbolt-dir <pinned-bbolt> --output-dir <report-dir> --profile smoke
```

The runner MUST:

1. validate pinned revisions and dataset hashes;
2. validate the recorded Rust package revision against the checked-out revision and reject stale evidence when implementation or verification sources changed since that revision;
3. generate deterministic fixtures;
4. run the Go oracle commands and Rust commands;
5. execute comparators by declared mode;
6. emit `verification-report.json`;
7. exit nonzero for any failed in-scope row, invalid schema, missing evidence, pending proof mapping, or stale/unclassified row.

The report is machine-readable and includes tool versions, row status, hashes, logs/output locations, and reproduction commands. Benchmark wall-clock comparisons are outside this contract and governed by FR-044.

## 5. Continuous dynamic, fuzz, and DST harnesses

Dynamic and formal evidence are complementary. The current portable gates are:

```bash
scripts/run-integrated-verification.sh  # wide property + DST + formal + fuzz + contract
scripts/verify.sh verus
scripts/verify.sh tla
scripts/verify.sh kani
scripts/run-fuzz.sh
cargo bench --bench foundation -- --quick
```

Release/integrated verification MUST run the canonical Kani harness set and MUST fail when Kani is absent or does not match `verify/formal/kani/kani.json`. A local developer may skip Kani with `BOLTDB_KANI_ALLOW_SKIP=1`, but that skip is not release evidence and must not appear as a passing ledger/report row. The canonical manifest and enforcement rules are in [kani-coverage.md](kani-coverage.md).

`run-fuzz.sh` owns ten structured public-API targets and uses `cargo fuzz`
(the count follows `fuzz/fuzz_targets/`; CER-013 corrected the former "eight"):
nightly builds use the address sanitizer; stable builds use `--sanitizer none`,
which still instruments coverage and links weak stubs for libFuzzer's optional
sanitizer hooks so the no-sanitizer startup is warning-free. A direct binary
replay is the last resort when cargo-fuzz is unavailable.

| Target | Differential or safety contract |
|---|---|
| `kv_model` | Put/get/range/reopen results match `BTreeMap` and cursor order |
| `nested_bucket_model` | Child bucket lifecycle and nested records match the ordered model |
| `cursor_order` | Forward and reverse traversal agree across boundaries |
| `transaction_export` | A pinned read generation exports and reopens identically |
| `freelist_churn` | Large-value insert/delete/reopen reuse does not lose records |
| `writer_serialization` | Concurrent writers never lose an increment |
| `malformed_file_recovery` | Malformed candidate input either errors or exposes bounded state without panic |
| `durable_reopen` | Random operation sequences survive close/reopen |
| `meta_semantic_constraints` | Malformed or contradictory metadata is rejected or recovers from the valid slot without exposing records |
| `regime_model` | Small-page regimes (merge, deep, prepend) keep the model, the page-graph checker, and the reference consistent |

Every fuzz run MUST emit machine-readable evidence under `verify/evidence/fuzz/`
recording the target name, seed, run limit, instrumentation/sanitizer mode,
status, and minimized failures. The release gate MUST consume the latest
evidence and fail when it is missing, stale, or below the declared budget
(FR-053). `scripts/run-integrated-verification.sh` runs Shuttle for 4,096
reader/writer schedules and the property model for 1,024 cases; every ordinary `cargo test`
run includes a 512-schedule DST smoke and 48 property cases. The DST invariant is
that a read transaction pinned before a writer remap retains its exact
generation, while writer publication and post-commit state remain visible.

The seed is never optional in evidence: `scripts/run-fuzz.sh` passes
`FUZZ_SEED` (default `20261208`, the CI seed) as `-seed` and the evidence
writer refuses an empty seed (CER-006, CD-4). The Go oracle
`tests/go/bin/interop` exposes a `stats <db>` mode that prints one JSON
`BucketStats` object per bucket path from `Bucket.Stats()`; the Rust side
prints the same shape from `Bucket::stats()` and
`tests/interop.rs::bucket_stats_match_go_on_both_implementations_files`
compares them field by field on Go-written and Rust-written files (CER-002,
CD-2). Mutation evidence follows the same fail-closed rule:
`scripts/mutation-budget.py` reads `target/mutants/mutants.out/outcomes.json`
and `mutants.json`, writes `verify/evidence/mutation/last-run.json`
(`mode: baseline` on the first scheduled run, `enforced` afterwards), and
fails below ≥90 % caught+timeout for the named rebalance/split/spill/seek/
next/prev functions or ≥85 % overall (CER-007, CD-5).

The stable-toolchain property gate lives in `tests/property_verification.rs` and
is included by ordinary `cargo test`. Proptest applies random put/delete
sequences to the public DB API, compares every committed cursor image with an
independent `BTreeMap` model, shrinks failures, and checks durable reopen.

The Verus formal track lives in the `verify/formal/` crate (lone
out-of-workspace crate depending only on pinned `vstd`; toolchain pinned in
`verify/formal/verus.json`) and is run by `scripts/verify.sh verus`. It proves, for
all inputs, that the little-endian page-header codec round-trips and rejects
malformed flag/short images, and that the bucket-header codec round-trips and
rejects short values. The executable mirrors are mounted under plain `cargo
test` by the in-crate `formal_pin` tests, which pin them byte-for-byte to the
production `PageHeader`/`InBucket`. `scripts/run-integrated-verification.sh`
runs the formal proofs, formal congruence pins, property gate, DST sweeps, fuzz
targets, and evidence contract as one gate.

The bounded Kani harnesses use one canonical file per Kani-eligible feature under
`verify/formal/kani/<feature>.rs`, compile only under `cfg(kani)`, and are
inventoried by `verify/formal/kani/harnesses.json`. `page_format.rs` is the
reference harness, not the whole Kani scope: the inventory also covers meta,
inode/`NodeData`, bucket-header, freelist, node-arena, and pure transaction
bounds. Every feature harness is also the canonical sample; there is no separate
`samples/` tree. `tests/verification_contract.rs` rejects missing, unregistered,
duplicate, or retired harnesses and MUST NOT hardcode a proof count. The
release/integrated gate runs every registered harness and fails closed when
Kani is absent, mismatched, or unregistered; only a local developer run may set
`BOLTDB_KANI_ALLOW_SKIP=1`, and that skip is not release evidence.

`verify/specs/BoltCommon.tla`, `BoltCommit.tla`/`BoltCommit.cfg`, and
`BoltBtree.tla`/`BoltBtree.cfg` are coupled TLA+ models of the commit protocol
and B+tree state (meta-page selection without physical-slot parity, copy-on-write
allocation, atomic publication, freelist no-reuse of reader-pinned pages, fixed
lock order, stale handles/close, and split/merge/rebalance/spill). Run them with
`scripts/verify.sh tla` (TLC); it verifies Java and the pinned `tla2tools.json`
jar checksum, evaluates the declared defect matrix in
`verify/specs/outcomes.json`, and fails closed when Java or the pinned jar is
absent, unfetchable, or mismatched (no silent skip). These layers complement—not
replace—the Verus proofs, property testing, fuzzing, DST, and the Go
differential suite.

`cargo bench --bench foundation -- --quick` is a bounded Criterion smoke; timing
alone is never correctness evidence and FR-044 controls release baselines.

## 6. Direct public examples

All ten direct mappings are required:

| Go entry | Rust target |
|---|---|
| `ExampleBucket_Put` | `examples/bucket_put.rs` |
| `ExampleBucket_Delete` | `examples/bucket_delete.rs` |
| `ExampleBucket_ForEach` | `examples/bucket_for_each.rs` |
| `ExampleCursor` | `examples/cursor.rs` |
| `ExampleCursor_reverse` | `examples/cursor_reverse.rs` |
| `ExampleDB_Update` | `examples/db_update.rs` |
| `ExampleDB_View` | `examples/db_view.rs` |
| `ExampleDB_Begin` | `examples/db_begin.rs` |
| `ExampleTx_Rollback` | `examples/tx_rollback.rs` |
| `ExampleTx_CopyFile` | `examples/tx_copy_file.rs` |

Every target MUST compile and execute with:

```bash
cargo run --example <target>
```

Requirements:

- use only public `boltdb` imports;
- be deterministic and terminating;
- require no environment variables, network, flags, or pre-existing files;
- create temporary state and clean it up;
- print stable output and/or assert committed state;
- contain no `unsafe`;
- carry bbolt revision/source/ledger metadata;
- pass formatting, Clippy, and CI execution.

## 7. Grouped public examples

Required companion workflows:

| Group | Rust target | Related contracts |
|---|---|---|
| Bucket lifecycle | `examples/grouped_bucket_workflow.rs` | Put + Delete + ForEach |
| Cursor traversal | `examples/grouped_cursor_workflow.rs` | Cursor + reverse Cursor |
| DB transaction forms | `examples/grouped_db_transaction_workflow.rs` | Update + View + Begin |
| Transaction durability | `examples/grouped_tx_durability_workflow.rs` | Rollback + CopyFile |

Grouped examples follow every direct-example quality rule and MUST link every represented Go source. They are supplemental evidence and do not replace direct mappings.

## 8. LLM-assisted artifact contract

Any materially LLM-assisted implementation, fixture, dataset, test, proof harness, example, migration, or documentation artifact MUST record:

1. artifact path/revision;
2. origin (`human` or `llm-assisted`);
3. model/tool identity/version when applicable;
4. durable prompt/task digest or task reference;
5. human reviewer and review date;
6. owning contracts and evidence links.

Acceptance requires the same industrial ladder as human work: contract extraction, executable validation, differential/model/Go comparison where applicable, invariant-specific formal/bounded/DST/recovery/safety checks, human review, and ledger update. Generation alone is never acceptance evidence.

## 9. Acceptance summary

- Cargo package and library identities are independently verified.
- Every conversion row is mapped, named, compared, executed, and auditable.
- The external bundle passes its release profile and emits a reproducible report.
- Ten direct examples and every required grouped workflow run in CI.
- Fuzz, DST, and benchmark smoke entry points remain reproducible and use only supported public APIs.
- The Kani-eligible feature inventory is fully registered in `verify/formal/kani/harnesses.json`; every harness passes its bounded property and the release gate fails closed when Kani is unavailable.
- LLM-assisted artifacts have complete provenance and full verification evidence.
- No accepted artifact claims Go equivalence outside its explicit comparator and proof boundary.
