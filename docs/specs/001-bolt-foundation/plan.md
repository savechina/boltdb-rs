# Implementation Plan: Bolt Foundation

**Branch**: `001-bolt-foundation` | **Date**: 2026-12-06 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `docs/specs/001-bolt-foundation/spec.md`

## Summary

Complete the Bolt-compatible embedded key/value foundation by stabilizing a Rust-idiomatic public workflow contract, preserving the pinned etcd-io/bbolt file format and transaction behavior, proving ordered-tree correctness before implementation acceptance, and retaining the simplest architecture that satisfies persistence, recovery, concurrency, bucket, cursor, statistics, and copy workflows.

The implementation will expose an inherent public facade (`DB`, `Tx`, `Bucket`, `Cursor`, `Entry`, options, errors, and statistics), keep page/node/freelist internals private, use one private `SpillSink` spill boundary for future storage evolution, preserve the pinned v1.4.0 file layout, and gate every slice on behavior tests before correctness, recovery, compatibility, and documentation gates. Zero-copy reads are the default snapshot model; after correctness/safety gates, a release benchmark baseline and 5% regression budget are mandatory.

The 2026-12-06 completion design adds an industrial conversion-equivalence program: keep the Cargo package `boltdb-rs` while exposing the importable library target `boltdb`; provide a machine-readable Go/Rust conversion ledger and external verification bundle; require provenance and the same evidence ladder for LLM-assisted artifacts; and publish ten direct plus grouped runnable Rust workflows for every in-scope bbolt example.

The 2026-12-06 Kani design expands bounded formal coverage from the page-header sample to every Kani-eligible feature behavior. Harnesses live only at `verify/formal/kani/<feature>.rs`, are mounted into the production crate under `#[cfg(kani)]`, and are inventoried by `verify/formal/kani/harnesses.json`. `verify/formal/src/` remains Verus-only; there is no separate samples tree. The release/integrated gate pins Kani 0.68.0 with CBMC 6.11.0 and fails rather than skips when the toolchain is absent or mismatched; non-Kani I/O, mapping, locking, and concurrency behaviors remain owned by Verus, TLA+, fuzz, Shuttle/ffs, and integration tests.

**2026-12-01 planning direction (user)**: reuse the sound parts of the current implementation rather than rewrite from zero; learn from established Rust port exemplars (redb, sled, heed) instead of transliterating Go; provide the external API exactly per `api-contract.md`; design internals Rust-natively (owned arenas, slice-based zero-copy views, iterators, RAII) rather than as a literal Go translation; achieve performance through design (locality, fewer allocations, small critical sections) within the correctness-first gate; and reuse open-source crates to eliminate hand-written `unsafe`. The concrete keep/repair/replace inventory is `api-contract.md §13`; the crate and design strategy is the "Reuse & Crate Strategy" section below.

## Technical Context

**Language/Version**: Rust 2024; MSRV 1.85 (library, verified by `cargo +1.85 check --lib --all-features`); current development toolchain Rust 1.95.0. The full test suite requires Rust >= 1.87 because the Shuttle dev-dependency uses `unsigned_is_multiple_of`; CI enforces the library MSRV separately.

**Primary Dependencies (2026-12-10; T248)**: retain `memmap2 0.9` as the sole mature writable-file mapping boundary under FR-045; keep safe little-endian field decoders for all codecs; retain `fs4` for locking, `parking_lot` for poison-free synchronization, `thiserror` for errors, `page_size`, `bitflags`, `bumpalo` for transaction byte-arena allocation, and `log` for internal diagnostics. The metadata FNV-1a checksum is local to `src/common/meta.rs`; `owned-page` buffers use `Vec<u8>`. `bytemuck`, `bytes`, and `fnv` are **retained by explicit user decision** as manual-code dependencies for future use; they are not on the active codec path (`bytemuck::Pod`/`Zeroable` derives remain prohibited). `Arc<Mmap>` snapshot ownership requires no new dependency. Justify each retained crate in research.md. `tempfile` + `cargo-nextest` remain test/dev tools. No new async/runtime, ORM, serialization, or storage dependency is introduced.

**Storage**: Local, single-file, page-structured database using the pinned bbolt on-disk layout, memory-mapped reads, ordered writes, and atomic metadata commits.

**Testing**: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, `cargo doc --no-deps`, an FR-045 unsafe-allowlist audit, fixture/model/recovery/concurrency integration tests, allocation-counting no-copy tests, remap-independence/failure tests, all direct and grouped `cargo run --example` targets, conversion-ledger/external-bundle checks, provenance audits, the `verification_contract` manifest test and pinned Kani release gate (`scripts/verify.sh kani`), and Criterion release-baseline gates after correctness. Go 1.25.5 is available locally for generating fixtures from the pinned reference.

**Target Platform**: 64-bit little-endian Linux, macOS, and Windows hosts in this foundation. Big-endian and 32-bit targets are not compatibility-claimed.

**Project Type**: Rust library

**Performance Goals**: Correctness, recovery, compatibility, and memory-safety gates come first. Then record a host-local release baseline for point reads, range scans, writes, remap churn, and concurrent readers/writers; prove no per-record mapping-byte copies and no old-reader remap blocking; enforce a 5% regression budget on the representative suite.

**Constraints**: bbolt v1.4.0 compatibility; atomic/durable commits according to selected options; one writable transaction at a time; panic-free expected failures; transaction-bounded byte views; no network/distributed access; no administration/diagnostic/repair/compaction/CLI surface. Kani covers only bounded local invariants; every Kani-eligible feature behavior has a manifest-registered harness, every non-Kani feature names another executable verification owner, Kani is required for release evidence but optional for ordinary consumers and local test loops.

**Scale/Scope**: Complete standard engine API excluding excluded diagnostics; representative reference tests, cross-implementation fixtures, at least 10,000 randomized ordered-tree operations, 32 concurrent readers with one writer, and failure/recovery scenarios.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Initial check | Post-design check | Evidence |
|---|---|---|---|
| I. First-Principles Simplicity | PASS | PASS WITH JUSTIFIED INTERNAL SEAM | The design reuses the existing page/node/transaction architecture, exposes no public traits, adds no async or distributed mode, and defers tuning until measured. One private `SpillSink` seam is retained for the user-selected future-storage evolution boundary. |
| II. Library API Compatibility | PASS | PASS | `api-contract.md` is the normative v0 baseline and must be completed before functional slices; later changes require SemVer review. |
| III. bbolt File Format Compatibility | PASS | PASS | Compatibility is pinned to etcd-io/bbolt v1.4.0 commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`; `contracts/file-format.md` defines layout and fixtures. |
| IV. Architecture Quality | **FAIL (2026-12-02 audit)** | **PASS (this design)** | The shipped foundation used an ordered-map staging engine: `node` did not own in-memory tree changes and `cursor` did not traverse the tree (audit K1/K2). This plan restores the mandated architecture — a live page-oriented B+tree: `node` owns put/del/split/rebalance/deref, `cursor` owns page/node-stack traversal, `bucket` owns lazy materialization, with multi-level recursive spill. Locking/mapping/recovery/freelist/atomic-commit layers are retained. |
| V. Test-First and Compatibility Verification | PASS | PASS | Interface/sample, model, format, recovery, and concurrency tests precede implementation acceptance; no test may be weakened to match current behavior. FR-062 adds a manifest-first Kani contract: harness inventory and release gate are defined before coverage expands, and proof count is never used as coverage evidence. |
| VI. Rust Engineering Quality | PASS WITH MIGRATION | PASS WITH MIGRATION | Expected failures return errors; safe little-endian field decoding, `memmap2`, `fs4`, and `parking_lot` eliminate hand-written casting. The final gate is an unsafe allowlist audit with only documented mapping/arena findings; temporary unsafe boundaries remain private, documented, and tested. Performance follows correctness and uses a fixed baseline budget. |
| VII. Documentation and Interface Examples | PASS | PASS | `api-contract.md` and `quickstart.md` require runnable examples for major workflows; public items require rustdoc before merge. |

## Project Structure

### Documentation (this feature)

```text
docs/specs/001-bolt-foundation/
├── plan.md                 # This plan
├── research.md             # Resolved technical decisions
├── data-model.md           # Durable and transactional state model
├── api-contract.md         # Normative public API contract required by the spec
├── parity-matrix.md        # 282-entry pinned-reference coverage matrix
├── quickstart.md           # Validation and gate-run guide
├── checklists/
│   └── requirements.md
└── contracts/
    ├── README.md           # Contract index; points to the normative API contract
    ├── file-format.md      # Pinned bbolt file compatibility contract
    ├── industrial-verification.md # Package/library identity, ledger, bundle, examples
    ├── kani-coverage.md    # Kani inventory, manifest, location, toolchain pin, gate
    ├── main-scope-gap-analysis.md # Non-claim inventory of bbolt main-only API/behavior
    └── engine-feature-map.md # bbolt v1.4.0 engine feature -> Rust surface/evidence/status
```

### Source Code (repository root)

```text
src/
├── lib.rs                  # Public facade exports and crate-level contract examples
├── db.rs                   # DB open/lifecycle, managed/manual transactions, stats, sync
├── tx.rs                   # Tx lifecycle, root traversal, commit/rollback/copy workflows
├── bucket.rs               # Bucket/nested-bucket lifecycle, records, sequences, stats
├── cursor.rs               # Positioned traversal and cursor delete
├── node.rs                 # In-memory tree mutation/rebalance/spill logic
├── freelist.rs             # Page accounting, persistence encodings, allocation
├── errors.rs               # Public Error and Result
├── os.rs                   # Platform limits and platform-specific storage support
└── common/                 # Meta, page, inode, bucket-header, and shared type encoding

tests/
├── common/mod.rs           # Shared temporary paths, model helpers, deterministic seeds
├── api_contract.rs         # Public workflow and error-mapping contract tests
├── file_format.rs          # Pinned fixture round-trip and byte-level compatibility tests
├── btree_model.rs          # Deterministic/random ordered-tree model and invariant tests
├── btree_engine.rs         # Live node/cursor/spill engine acceptance
├── transaction.rs          # Commit, rollback, snapshot, durability-boundary tests
├── concurrency.rs          # Multi-reader/single-writer and cross-process lock tests
├── zero_copy_read.rs       # Mapping snapshot lifetime and remap-independence tests
├── recovery.rs             # Meta selection, corruption rejection, interruption recovery
├── examples_contract.rs    # Cargo identity, direct/grouped example inventory, ledger links
├── verification_contract.rs # Manifest-driven Kani inventory and formal/evidence contract
└── fixtures/bbolt/v1.4.0/  # Versioned files generated from the pinned reference

examples/
├── foundation.rs                      # General onboarding sample (not one of the ten direct mappings)
├── bucket_put.rs                      # Direct: ExampleBucket_Put
├── bucket_delete.rs                   # Direct: ExampleBucket_Delete
├── bucket_for_each.rs                 # Direct: ExampleBucket_ForEach
├── cursor.rs                          # Direct: ExampleCursor
├── cursor_reverse.rs                  # Direct: ExampleCursor_reverse
├── db_update.rs                       # Direct: ExampleDB_Update
├── db_view.rs                         # Direct: ExampleDB_View
├── db_begin.rs                        # Direct: ExampleDB_Begin
├── tx_rollback.rs                     # Direct: ExampleTx_Rollback
├── tx_copy_file.rs                    # Direct: ExampleTx_CopyFile
├── grouped_bucket_workflow.rs         # Related Put/Delete/ForEach workflow
├── grouped_cursor_workflow.rs         # Related forward/reverse cursor workflow
├── grouped_db_transaction_workflow.rs # Related Update/View/Begin workflow
└── grouped_tx_durability_workflow.rs  # Related rollback/copy durability workflow

verify/
├── formal/
│   ├── Cargo.toml          # Lone out-of-workspace Verus sidecar
│   ├── verus.json          # Pinned Verus toolchain
│   ├── src/                # Verus proof mirrors only
│   └── kani/
│       ├── README.md       # Reference harness and invocation
│       ├── kani.json       # Pinned Kani/CBMC/Rust toolchain
│       ├── harnesses.json  # Named harness inventory
│       └── <feature>.rs    # One bounded Kani harness file per feature
├── specs/
│   ├── Bolt.tla            # TLA+ commit protocol model
│   └── Bolt.cfg
└── evidence/
    ├── manifest.json       # Pinned revisions, tool versions, datasets, comparator profiles
    ├── conversion-ledger.json # Authoritative equivalence/provenance ledger
    ├── datasets/           # Deterministic operations and expected-result datasets
    ├── schemas/            # Ledger, result, comparator, provenance, and report schemas
    └── README.md           # External-user bundle instructions

scripts/
├── verify.sh                     # verus|tla|kani dispatcher and pinned toolchain checks
├── run-examples.sh               # Executes every direct/grouped public example
├── make-verification-datasets.py # Regenerates deterministic datasets/hashes
└── run-verification.sh           # Runs Go/Rust evidence and emits the equivalence report
```

**Structure Decision**: Keep the single-library crate structure. Public behavior lives in four consumer-facing types plus their value types; all page, node, freelist, transaction cell, and mmap details remain private or `pub(crate)`. No separate service, CLI, or workspace is added. Verification datasets, Kani harnesses, and examples are release artifacts/tooling, not engine modules, and contain no database correctness logic.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|---|---|---|
| One private `SpillSink` trait seam | A second storage backend (memory) is a verified future need; one spill seam isolates it without expanding public API. | A fully concrete boundary would require replacing spill call sites when the second backend lands. |
| ~~Public trait ecosystem / sealing / cell generics~~ (removed) | ~~bbolt-rs layered pattern~~ | Rejected 2026-12-01 as over-engineering (constitution I): no multi-backend/multi-handle/public-extension need in the foundation. |

## Reuse & Crate Strategy (2026-12-01)

Planning policy from the user: **reuse sound existing code, learn from Rust port exemplars, expose the contract API, design internals Rust-natively (not a literal Go translation), optimize performance by design, and reuse open-source crates to minimize `unsafe`.**

### Reuse disposition (selective, not wholesale)

Authoritative inventory: `api-contract.md §13`. Summary:

- **Keep**: format-pinned durable layouts (16B page header, 16B branch/leaf elements, 64B meta, 16B bucket header), FNV-1a meta checksum, `PgIds` merge/dedup, and the put/split/spill/rebalance algorithm scaffolding.
- **Repair**: inverted `node.del`/`node.read` guards, `node.size` extra term, `split_index` off-by-one, branch/leaf `pos` decode, freelist overflow count/ids, cursor double-borrow and `u32` underflow, `write_inode_to_page` pointer arithmetic.
- **Replace**: raw-pointer/shared-cell ownership (`RefCell` cells, `*const RawBucket`, fabricated `&'tx`, `unsafe Send/Sync`), the public surface (exports/signatures/`Error`/`Options`), the freelist placeholder, and the live-atomic statistics design.

### Crate-backed unsafe elimination

| Concern | Crate (already declared) | Unsafe reduction |
|---|---|---|
| Page/meta/element decoding | std little-endian field readers/writers | zero crate unsafe; explicit bounds/count checks; no `Pod` implementation needed |
| File mapping | `memmap2` | mapping unsafe confined to its safe `Mmap`/`MmapMut` API |
| File locking | `fs4` | cross-platform flock behind safe API |
| Internal synchronization | `parking_lot` `Mutex`/`RwLock` | no poisoning → removes `unwrap()`-on-poison panic paths (FR-015) |
| Errors | `thiserror` | `Io(#[from] io::Error)` preserves source |
| Checksum / page size / flags | local FNV-1a / `page_size` / `bitflags` | exact primitives, no custom unsafe |

Dependency status (T248/T299): `once_cell` → `std::sync::OnceLock`; `memoffset` → `core::mem::offset_of!`; `bytes`, `fnv`, and `bytemuck` are retained by explicit user decision as manual-code/future-use dependencies, not active codec paths, and are the only `cargo-machete` ignores; `log` remains for internal diagnostics. Final gates: unsafe allowlist audit, pinned `cargo machete`, and panic-source allowlist. Net: safe codecs and crate-owned unsafe confined to mapping/arena boundaries, same format output.

### Rust-native internal design (not Go transliteration)

- **Ownership**: transaction-scoped owned staging (ordered bucket-path map + append-only `byte_arena`, stable `PgId` identifiers); parent/child are map keys, never raw pointers or shared cells (FR-031, mechanism revised 2026-12-02). Public handles are `Arc` over lock-protected state → `Send + Sync` by construction, no `unsafe impl` (FR-032).
- **Zero-copy reads**: keys/values are `&'tx [u8]` slices into an immutable `Arc<Mmap>` mapping snapshot owned by the read transaction; writes materialize only touched paths and stage owned `Vec<u8>` pages for copy-on-write commit.
- **Traversal**: cursor stack is a `Vec` of borrowed page/node frames with owned indices; iteration uses checked `count()` guards (no `u32` underflow), single mutable borrow per step.
- **Value types**: stats are plain `i64` snapshot structs (`Clone+Copy`), not live atomics; options are a private-field builder; errors are one `thiserror` enum.
- **One private seam**: a single private `SpillSink` spill boundary for future storage evolution (FR-034); no public traits.

### Performance by design (within the correctness-first gate)

Design choices that reduce cost without premature tuning: contiguous arena slots and `Vec`-backed pages for locality; `Vec::with_capacity` on known sizes; slice borrows instead of per-record copies on reads; `parking_lot` short critical sections; ascending dirty-page writes. Per FR-025/SC-011 these are architectural defaults, not benchmark-driven changes; a `criterion` baseline is added only after correctness/recovery/compatibility gates pass and a measured need exists.

### Port exemplars (reference patterns, not dependencies)

- **redb**: `&self` methods + `Result`, consuming `commit()`, drop-rollback, lifetime-bound table/guard reads.
- **heed** (LMDB): `RoTxn<'env>`/`RwTxn<'env>` lifetime-bound transactions, `Option<&[u8]>` zero-copy gets.
- **sled**: `Clone + Send + Sync` DB handle, `Option` for absent, `open_tree` namespaces.
These inform the public ergonomics already fixed in `api-contract.md`; bbolt remains the behavioral and file-format oracle.

## API Design & Developer-Usage Review (2026-12-01)

Walkthrough of the public contract (`api-contract.md`) from a consumer's perspective, benchmarked against redb/heed/sled ergonomics. Findings and dispositions:

| # | Observation | Severity | Disposition |
|---|---|---|---|
| A | §11 samples used `let mut users/root/cursor/tx/bucket` although all ops are `&self` | Medium | Fixed: samples now bind immutably; matches the `&self` + internal-serialization decision |
| B | Read sample mapped a missing record to `Error::BucketNotFound` (semantically wrong; no `KeyNotFound` exists) | Medium | Fixed: sample uses `Option` handling (`.expect` in tests / caller error in apps); documented missing→None |
| C | Handle lifetime model must be `Arc`-shared + lifetime-tagged, not `&'tx Tx` borrows, or consuming `commit(self)`/`rollback(self)` won't compile with live handles | High (design correctness) | Recorded as a binding implementation constraint in §11 notes; verify in T011 + T052 (`Send`/`Sync` + stale-handle compile tests) |
| D | Managed closures return `Result<()>`, so values can't be returned directly | Low (inherent to bbolt model) | Documented capture pattern + manual `begin()` for value-returning reads; keep contract shape |
| E | `Cursor` is not an `Iterator`; forward iteration uses explicit `next()` | Low (optional) | Keep explicit bidirectional/seek methods (bbolt parity); optional additive `.iter()` adapter post-foundation, not in scope now |
| F | `write_to<W: io::Write>(writer: W)` sample passed owned `sink`, consuming it | Low | Fixed: sample passes `&mut sink` |
| G | Long-lived readers can block writer remap (inherited bbolt caveat) | Medium (docs) | Documented `initial_mmap_size` guidance in §11 notes; cover in getting-started (T059) |
| H | `Error` drops `PartialEq` (io payload) → tests can't `assert_eq!` on errors | Low | Use `matches!`/helper assertions in tests (T003 error-assertion helpers) |

**Ergonomic verdict**: the contract already matches idiomatic Rust embedded-store shape (redb/heed/sled): `Clone+Send+Sync` DB handle, lifetime-bound zero-copy `&'tx [u8]` reads, `Option` for absent / `Result` for failure, builder options, RAII drop-rollback, consuming commit. The remaining work is implementation soundness (finding C) and documentation, not API reshaping. No public signature changes are required by this review.

## Design Simplification Review (2026-12-01; tree mechanism superseded by “Complete B+tree Engine Architecture”)

Critical review of the adopted bbolt-rs layered-trait design (FR-040) against over-engineering, SRP/KISS/LSP, cohesion/coupling, clean architecture, and constitution I (Occam's Razor, non-negotiable).

### Over-engineering assessment

The bbolt-rs reference carries **12 public traits + 14 private traits + 65 public structs (~91 entities)**. That complexity is *earned by its scope*: two backends (file + memory), four transaction handle flavors (`TxImpl`/`TxRef`/`TxRwImpl`/`TxRwRef`), a public trait ecosystem, and generic Miri-tested cell/arena machinery. **Our foundation has one file backend, one handle per concept, and no public-extension need.** Importing the full pattern multiplies entities without a verified state/transition/boundary/verification need — a constitution I violation.

### Principle scorecard

| Principle | Current bbolt-rs pattern | Verdict |
|---|---|---|
| SRP | Modules are cohesive, but each concept spans public-trait / Rw-trait / impl / `*IApi` / cell layers (≈5 representations of one responsibility) | Entity fragmentation |
| KISS | Sealed traits + blanket impls + `UnsealTx` + `SplitRef<R,B,W>` generics + bumpalo | Over-complex for single-backend scope |
| LSP | Rw traits extend read traits (substitutable) but no external polymorphism is consumed | Satisfied but unused — abstraction without a consumer |
| Cohesion / Coupling | Good module boundaries; 3-layer trait coupling per concept raises coupling | Reduce layers |
| Clean Architecture | Dependencies point inward (public → internal → codec); `SpillSink` is a clean boundary | Keep the seam, drop the rest |
| Occam (constitution I) | ~26 traits for needs we do not have | **Violation — simplify** |

### Extensibility trade-offs (Rule of Three)

| Future need | Abstraction | Decision |
|---|---|---|
| Second backend (memory) | ONE private `SpillSink` trait seam | **Keep** — single justified seam |
| Compile-time read-only safety | type-state generic / trait split | **Defer** — runtime check matches reference; additive later |
| Public extension / test substitution | public traits | **Drop** — no consumer; concrete suffices |
| Multiple handle flavors (owned/borrowed) | `TxImpl`/`TxRef` split | **Drop** — one `Arc` handle per concept |
| Arena performance | `bumpalo` byte arena | **Use** for transaction-lifetime byte slices; live nodes use the hand-written generational slab; further allocator upgrades only after measurement (FR-025) |

Rule: introduce an abstraction only when a second concrete use exists. Single backend ⇒ no trait ecosystem.

### Struct complexity (cohesion vs fragmentation)

Handles must be **thin** (`Arc` wrapper ≈ one pointer) — neither god-structs nor fragmented micro-types. State lives in `RawDB`/`RawTx` with clear field groups; responsibilities split by **module** (db/tx/bucket/cursor/node/freelist/common), not by trait layer. The bbolt-rs `TxR`/`TxW`/`TxRW`/`BCell`/`SplitRef` fragmentation is excessive for our scope.

### Simplified architecture (recommended)

- **Public**: concrete `DB`/`Tx<'tx>`/`Bucket<'tx>`/`Cursor<'tx>`/`Entry<'tx>` + `Options`/`Error`/`Stats`/`FreelistType`; inherent `&self` methods; runtime read-only checks (`TxNotWritable`/`DatabaseReadOnly`) for reference parity.
- **Internal**: `Arc<RawDB>`/`Arc<RawTx>` + `parking_lot` (`Send + Sync` by construction, no `unsafe impl`); ONE private `SpillSink` seam; live `NodeArena`, mapped read cursors, and write-path node staging; safe little-endian codec; freelist enum.
- **Naming taxonomy**: public handles use bare bbolt-facing names; shared private state uses `RawDB`/`RawTx`/`RawBucket`/`RawCursor`; live tree storage uses `NodeArena`/`NodeId`/`Node`/`Inode`/`ElemRef`; page/bucket codecs use `Page`/`OwnedPage`/`BranchPageElement`/`LeafPageElement`/`InBucket`/`Meta`; staging uses `*Stage` and serialized whole-node payloads use `NodeData`; preserve bbolt `Inode`, `InBucket`, and `ElemRef` names. Prohibit new `*Inner`, `*Tree`, `*Impl`, `RawPage`, `RawNode`, `NodeEntry`, `NodeItem`, `NodeElem`, and `BTreeArena`.
- **Escape prevention**: `'tx` lifetimes (compile-time) — no sealing-trait machinery needed.
- **Deps**: memmap2/fs4/parking_lot/thiserror/page_size/bitflags; local FNV-1a; `bumpalo` byte arena; `log` diagnostics; `bytemuck`/`bytes`/`fnv` retained by explicit user decision for manual code/future use (not active codec paths; `Pod`/`Zeroable` derives prohibited).

### Pros / cons of simplifying

- **Pros**: far fewer entities (Occam-compliant), smaller API surface, easier implement/test/maintain, faster MVP, reference-parity read-only behavior, no trait compatibility burden.
- **Cons**: lose compile-time read-only safety (mitigated: runtime check + tests; type-state additive later); lose public-trait "development abstraction" (mitigated: private `SpillSink` seam + cohesive modules give internal abstraction); arena perf deferred (mitigated: hand-written slab adequate; external handle containers and bump allocation upgrades only if measured).

**Net**: keep the *soundness* wins (Arc + locks + arena + lifetimes) and the ONE justified seam; drop the unjustified trait ecosystem. This supersedes the elaborate FR-040 adoption and restores constitution I compliance. FR-034/FR-040 revised accordingly; research §16 records the decision.

## Combined Review Ledger

### Review target and scope

- Target: `docs/specs/001-bolt-foundation/plan.md` and the small current branch diff.
- User selection: A + B on 2026-12-01.
- Review workflows requested: CEO, Engineering, and DX.

### Reality rows

| Row | Finding | Receipt |
|---|---|---|
| premise-table | The plan claims a compatible Rust facade and pinned file format, but current source does not yet implement it. | `docs/specs/001-bolt-foundation/api-contract.md:1`; `src/lib.rs:43`; `src/db.rs:391` |
| already-done | No prior origin/master implementation of the planned safe facade was found; recent history is partial unsafe scaffolding. | `git log origin/master --oneline -- src/db.rs src/tx.rs src/bucket.rs src/cursor.rs` |
| surface-check | The documented public API is not currently exported; `Options`, `Cursor`, and `Entry` are absent from `src/lib.rs`. | `src/lib.rs:43`; `src/lib.rs:58`; `docs/specs/001-bolt-foundation/api-contract.md:11` |
| binding-decisions | User selected original module arrangement; no smaller arrangement is authorized. | `Combined Review Ledger/D1` |
| numbers | Current tests: 26/26 pass. Clippy is not green: 211 warnings. | `cargo nextest run`; `cargo check --lib` on 2026-12-01 |
| deferred-asks | TODO.md still tracks cursor search, bucket API completion, node ownership rewrite, and broad bbolt test migration. | `TODO.md:8`; `TODO.md:18`; `TODO.md:26` |
| pr-count | One PR per wave unless `.gstack/ship-policy.json` says otherwise. | default; no `.gstack/ship-policy.json` present |
| transaction-semantics | Current transaction state uses `RefCell` plus an unsound explicit `Sync`, contrary to FR-032. | `src/tx.rs:108`; `src/tx.rs:136` |
| contract-assumptions | The API contract asserts direct bbolt interoperability against pinned commit v1.4.0; fixtures are still absent. | `docs/specs/001-bolt-foundation/api-contract.md:3`; no `tests/fixtures/bbolt/v1.4.0` |
| perf-table | No benchmark is authorized before correctness gates; current performance claims are absent. | `docs/specs/001-bolt-foundation/plan.md:27` |

REALITY: premise-table pass plan targets contract not yet implemented docs/specs/001-bolt-foundation/api-contract.md:1
REALITY: already-done pass no matching safe-facade implementation found in origin/master 3dde8ec
REALITY: surface-check finding planned exports are absent src/lib.rs:43
REALITY: binding-decisions pass original module arrangement selected docs/specs/001-bolt-foundation/plan.md:139
REALITY: numbers pass 26/26 tests pass; 211 warnings measured docs/specs/001-bolt-foundation/plan.md:118
REALITY: deferred-asks pass TODO entries remain consistent with partial implementation TODO.md:8
REALITY: pr-count pass one-PR default docs/specs/001-bolt-foundation/plan.md:31
REALITY: transaction-semantics finding unsafe Sync contradicts planned transaction model src/tx.rs:136
REALITY: contract-assumptions finding interoperability fixture corpus missing tests/fixtures/bbolt/v1.4.0
REALITY: units pass no unit-sensitive performance thresholds authorized docs/specs/001-bolt-foundation/plan.md:27
REALITY: perf-table pass no benchmark authorized before correctness docs/specs/001-bolt-foundation/plan.md:27
REALITY: dependency-fallback pass foundation can ship independently; no stacked external dependency contract docs/specs/001-bolt-foundation/plan.md:17
REALITY: obligation-tiers pass P1/P2/P3 task tiers exist docs/specs/001-bolt-foundation/tasks.md:213

### D1: Module arrangement

Finding: Scope Challenge complexity gate — many planned modules/types.
Plan baseline: original focused-module architecture from `plan.md:65`.
Runtime evidence: current partial implementation already spans DB, tx, bucket, cursor, node, page, meta, and freelist modules.
State: approved
Actual answer: A — Original arrangement, user chat answer on 2026-12-01.
Accepted scope: preserve the planned module arrangement and ownership boundaries; no reduction to fewer core groups.
History: user answered A after receiving original-versus-smaller-arrangement comparison.

### Scope Challenge result

`scope accepted as-is`

### Findings entering review

1. [CRITICAL] (confidence: 10/10) `docs/specs/001-bolt-foundation/contracts/file-format.md:40` — metadata is declared 56 bytes, but its own table places checksum at offsets 56–63; actual metadata record is 64 bytes with checksum over first 56 bytes.
2. [CRITICAL] (confidence: 10/10) `src/tx.rs:108`, `src/tx.rs:136` — current `Tx` wraps `RefCell` state and explicitly implements `Sync`, violating Rust aliasing safety and FR-032.
3. [CRITICAL] (confidence: 9/10) `src/node.rs:29`, `src/node.rs:183` — current node stores a raw bucket pointer and casts it to `&mut`, creating possible aliasing.
4. [CRITICAL] (confidence: 9/10) `src/bucket.rs:159` — current cursor stores a reference derived from a dropped `Ref` guard.
5. [CRITICAL] (confidence: 9/10) `src/common/page.rs:423` — unchecked byte-slice-to-`Page` casts lack alignment, length, and bounds validation.
6. [CRITICAL] (confidence: 9/10) `src/lib.rs:58` — planned public exports are absent; downstream code cannot use `Options`, `Cursor`, or `Entry`.
7. [CRITICAL] (confidence: 8/10) `README.md:24` — documented example does not compile and overstates feature completeness.

### Architecture review

Second shape considered:

```rust
pub struct DB { /* private */ }
pub struct TxId(u64);
pub struct BucketId(u64);
pub struct CursorId(u64);

impl DB {
    fn tx_get(&self, id: TxId, bucket: &[u8]) -> Result<RecordView>;
    fn tx_put(&self, id: TxId, bucket: &[u8], key: &[u8], value: &[u8]) -> Result<()>;
}
```

This identifier/service shape centralizes all mutation in `DB` but leaks transaction identity and bucket naming into every call. It hides less behind a larger surface than the selected typed-handle facade.

Selected shape: typed `DB`/`Tx`/`Bucket`/`Cursor` handles over one private transaction arena/storage boundary. It hides page casting, lock ordering, tree mutation, and freelist policy behind the public workflow surface.

Red flags addressed:

1. Shallow module — avoid options exposing spill/rebalance stages; keep those private.
2. Information leakage — page IDs, mmap bytes, `repr(C)` page structs, and freelist encodings remain non-public.
3. Temporal decomposition — transaction coordination owns lifecycle, not separate open/validate/spill/save modules exposed publicly.
4. Pass-through methods — public facade methods must translate workflows; do not add trait methods that merely forward equal arguments.
5. Split ownership — one transaction arena owns staged node state and one storage coordinator owns mapped/free state.
6. Two ways — only typed public workflow methods; raw APIs remain private and are removed from the public contract.
7. Importable internals — keep `common`, node, page, raw tx/bucket modules private.
8. Hand-synced list — derive public limits/error mapping from one contract test corpus, not duplicated assertions.

Architecture findings:

1. [CRITICAL] (confidence: 9/10) The original API contract used `&mut self` on cloneable `Send + Sync` handles. This contradicted the approved shared-handle synchronization model; D3 accepted `&self` methods with internal serialization.
2. [INFORMATIONAL] (confidence: 8/10) `contracts/file-format.md` metadata length was corrected from 56 to 64 bytes as a factual review correction; no API behavior decision is required.
3. [INFORMATIONAL] (confidence: 8/10) One private `SpillSink` seam is intentionally retained under user decision D-prior; its cost is accepted for future storage evolution, but only one storage backend may ship.

### R2: Shared-handle method receiver policy

Finding: Architecture finding 1 — synchronized shared handles conflict with `&mut self` public methods.
Plan baseline: API contract currently uses `&mut self` for DB update/batch/begin_writable and most mutating transaction/bucket methods (`api-contract.md:60`, `:121`, `:165`).
Runtime evidence: current DB and transaction types wrap shared `Arc` state (`src/db.rs:378`; `src/tx.rs:112`), and D2 approved synchronized shared handles.

Comparison grid:

| Choice | Current plan | A: `&self` + internal serialization | B: `&mut self` ownership | C: split owned/mutable guard types |
|---|---|---|---|---|
| Shared DB/Tx/Bucket/Cursor handles | Approved | Supported | Not supported | Supported through guard objects |
| Concurrent calls | Serialized | Serialized | Impossible | Serialized only via guard acquisition |
| API shape | Mixed | Uniform | Simple compile-time exclusivity | Extra guard types/lifetimes |
| Agent ergonomics | Mixed | One predictable pattern | Clones appear usable but deadlock on shared writer | Borrow complexity |
| Soundness | Depends on redesign | Strong with documented lock order | Strong but contradicts shared-handle model | Strong but larger API |

Question D3:
D3 — R2: Should synchronized shared handles use `&self` methods with internal serialization?  
Project/branch/task: `master`; Bolt Foundation shared-handle API architecture.  
ELI10: We approved handles that multiple threads can share. If their methods require exclusive `&mut`, clones look usable but cannot actually call those methods on the same binding, and runtime locking still has to protect other paths. A uniform `&self` API puts the lock inside the type.  
Stakes if we pick wrong: The public API either contradicts its concurrency contract or fragments into guard types that users must learn and hold correctly.  
Recommendation: A because one `&self` workflow pattern best matches the approved `Send + Sync` handle model and keeps Rust borrowing predictable.  
Completeness: A=10/10, B=5/10, C=7/10.  
Pros / cons:  
A) `&self` plus internal serialization (recommended)  
  ✅ Public API matches the shared-handle and concurrent-reader contract.  
  ✅ Provides one predictable pattern for human and agent callers.  
  ❌ Lock ordering and deadlocks require explicit documentation and tests.  
B) Keep `&mut self` ownership methods  
  ✅ Compiler enforces exclusive local access without runtime locks for that call.  
  ✅ Simplest for strictly single-owner callers.  
  ❌ Contradicts cloneable shared handles and hides runtime coordination elsewhere.  
C) Split read/write guard types  
  ✅ Makes write access explicit and avoids broad internal locking.  
  ✅ Can optimize read-only shared views.  
  ❌ Adds guard/lifetime types and complicates bucket/cursor handoff.  
Net: A accepts internal locking complexity to keep the public API coherent.

Header: Shared handle receivers  
Options:  
A) `&self` plus internal serialization  
B) Keep `&mut self` ownership methods  
C) Split read/write guard types  

State: approved  
Actual answer: A — `&self` plus internal serialization, user chat answer on 2026-12-01.  
Accepted scope: public DB, transaction, bucket, and cursor operations use `&self`; mutation and lifecycle coordination occur through sound internal synchronization; document lock ordering and add lock-order/deadlock tests.  
History: Raised after D2 approved synchronized shared handles.

### R1: Transaction-derived handle concurrency model

Finding: Engineering Architecture — concurrent clones can share `RefCell` state unsafely.
Plan baseline (historical, superseded 2026-12-01): this review quoted an earlier `Send`-but-not-`Sync` draft; the clarified FR-032 (spec.md:147) and api-contract §2 now require `Send + Sync` with sound internal synchronization.
Runtime evidence: current `Tx` is cloneable and wraps `RefCell<RawTx>` (`src/tx.rs:108`), while an explicit `Sync` implementation exists (`src/tx.rs:136`).

Comparison grid:

| Choice | Current plan | A: non-clone ownership | B: synchronized handles | C: thread-local transactions |
|---|---|---|---|---|
| Separate read txs across threads | Allowed | Allowed | Allowed | Not supported |
| One `Tx`/`Bucket`/`Cursor` chain across threads | Allowed, not simultaneous | Only by ownership transfer | Allowed and serialized | Not supported |
| Concurrent methods on cloned handles | Prohibited by prose only | Mostly prevented; minted handles remain a risk | Prevented by internal locks | Prevented by thread binding |
| Public API impact | Current contract | Smaller aliasing surface, ergonomic loss | Larger interior synchronization, stable ergonomics | Major API regression |
| Soundness | Unproven without ownership redesign | Strong if all minting paths are controlled | Strong if all state is synchronized | Strong but restrictive |

Question D2:
D2 — R1: Which concurrency contract should transaction-derived handles use?  
Project/branch/task: `master`; Bolt Foundation safe-Rust API review.  
ELI10: The current API wants handles that can move to another thread, but clones can expose the same transaction state at the same time. Rust ownership alone does not stop this unless handles cannot be cloned or the shared state is protected.  
Stakes if we pick wrong: Users can trigger data races, corruption, or panics; or the API becomes unnecessarily hard to use.  
Recommendation: B because the workflow already needs multiple bucket/cursor views, so sound internal synchronization gives safe concurrency without making the API unusable.  
Completeness: A=7/10, B=10/10, C=4/10.  
Pros / cons:  
A) Non-clone ownership handles  
  ✅ Removes most clone-based aliasing and keeps runtime overhead low.  
  ✅ Makes ownership transfer explicit at compile time.  
  ❌ Nested buckets and cursors still mint new handles, so every construction path must be proven non-aliasing.  
B) Synchronized transaction handles (recommended)  
  ✅ Supports multiple handles and safe movement across threads.  
  ✅ Matches the requested separate-reader/single-writer workflow.  
  ❌ Adds locking overhead and requires careful lock ordering.  
C) Thread-local transactions  
  ✅ Eliminates cross-thread transaction-state races.  
  ✅ Keeps access patterns simple for single-thread users.  
  ❌ Breaks the approved 32-reader concurrent workload and modern async/thread use.  
Net: B trades some runtime synchronization for a sound, usable multi-handle API.

Header: Transaction concurrency model
Options:  
A) Non-clone ownership handles  
B) Synchronized transaction handles  
C) Thread-local transactions  

State: approved  
Actual answer: B — Synchronized transaction handles, user chat answer on 2026-12-01.  
Accepted scope: transaction-derived handles may be shared across threads; all transaction-derived state is internally synchronized; concurrent public operations serialize safely. Separate read transactions remain concurrent; writable transactions remain globally serialized. Replace the prior `Send`/not-`Sync` contract and remove unsound explicit `Sync` over `RefCell`.  
History: FR-032 selected `Send`/not-`Sync` before this concrete clone-aliasing contradiction was identified.

## Code quality review

Current implementation evidence:

- `src/lib.rs:43` keeps public modules private and exports only `Bucket`, `DB`, `Error`, `Result`, and `Tx`.
- `src/cursor.rs` and `src/bucket.rs` contain multiple `todo!()` traversal and bucket operations.
- `src/node.rs:30` stores a raw bucket pointer; `src/node.rs:183` casts it to `&mut`.
- `src/common/page.rs:423` casts arbitrary byte slices to `Page`; `src/common/page.rs:407` derives payload length from the untrusted page header.
- `src/errors.rs` uses one public `Error` enum and `Result<T>`, matching the Rust-side error convention.
- `README.md:24` shows `DB::open(path, Options)`, `DB::put`, and `DB::get`; none matches the approved transaction API or current export list.

Findings:

1. [CRITICAL] (confidence: 9/10) `api-contract.md:124` — `Tx::move_bucket` permits `source` and `destination` to be `None`, but does not define promotion/demotion, both-`None`, duplicate-handle, wrong-parent, or wrong-kind behavior. `Bucket::move_bucket` exposes one narrower path.
2. [CRITICAL] (confidence: 8/10) `api-contract.md:147` — `Tx::copy_file` says it creates/replaces the destination but does not define same-file resolution, truncation, symlinks, permissions, partial-write recovery, or destination-open failure.
3. [CRITICAL] (confidence: 8/10) `api-contract.md:64` — `batch` permits a clonable handler that may run multiple times, but does not define retryable errors, batch size/delay interaction, commit timing, or callback visibility.
4. [CRITICAL] (confidence: 8/10) `api-contract.md:219` — statistics use unsigned counters and saturating differences, while bbolt uses signed counters and can return negative deltas for out-of-order snapshots.
5. [INFORMATIONAL] (confidence: 9/10) `src/lib.rs:58` — current exports are incomplete; this is a known implementation gap because contract acceptance and T009 require the full facade.
6. [INFORMATIONAL] (confidence: 9/10) public paths contain 47 `todo!()` sites; planned replacement is tracked, but no slice may land with an expected public path reaching one.

Shared-code evaluation: No extraction is recommended now. The proposed `common` modules are already shared by page/node/freelist code. A broader helper layer before the safe facade exists would couple unfinished callers and hide storage invariants; revisit after T007–T013 establish one contract/test corpus.

Code-quality dispositions:

| Finding | Disposition |
|---|---|
| Move-bucket ambiguity | Accepted — D4 selected the explicit transaction-level operation, removed the duplicate Bucket method, and defined root/promotion/demotion/error behavior. |
| Copy-file ambiguity | Accepted — D5 selected atomic replacement, same-file rejection, partial-failure preservation, and explicit symlink/permission behavior. |
| Batch ambiguity | Accepted — D6 selected bbolt-compatible coalescing, idempotent retries, solo fallback, and per-caller result delivery. |
| Incomplete exports and `todo!()` paths | Pending implementation under T007–T013 and task phase dependencies; no new decision required.

### R3: Move-bucket semantics

Finding: Code quality finding 1 — transaction-level bucket movement is ambiguous.
Plan baseline: current contract has `Tx::move_bucket(child, source, destination)` with optional source/destination (`api-contract.md:124`) and `Bucket::move_bucket(name, destination)` (`api-contract.md:168`).
Runtime evidence: existing methods are `todo!()` (`src/bucket.rs:186`), so intended behavior is unimplemented rather than observed.

Comparison grid:

| Choice | Current plan | A: canonical Bucket operation | B: explicit Tx operation |
|---|---|---|---|
| Promotion/demotion | Undefined | Promote by naming child in parent destination; demote only through an explicit root helper | `None` source means top-level child; `None` destination means promotion to root |
| Both `None` | Undefined | Impossible with Bucket operation | Defined as `SameBuckets` or root ambiguity |
| Duplicate handles | Undefined | Accepted as handles to same namespace; checked by identity/key path | Accepted and checked by identity/key path |
| Wrong parent/kind | Undefined | `BucketNotFound` / `IncompatibleValue` | Same mapping |
| API surface | Two methods | One canonical operation | One transaction-level operation |

Question D4:  
D4 — R3: Which move-bucket API should the foundation standardize?  
Project/branch/task: `master`; Bolt Foundation public bucket lifecycle contract.  
ELI10: Moving a nested bucket needs to know its current parent and destination. Optional parent arguments can express promotion and demotion, but undefined combinations invite incorrect calls and inconsistent error handling.  
Stakes if we pick wrong: A caller can corrupt namespace links, lose access to a nested bucket, or receive inconsistent errors for equivalent moves.  
Recommendation: B because explicit transaction-level source/destination maps directly to the reference operation and defines promotion/demotion without adding a separate root helper.  
Completeness: A=7/10, B=10/10.  
Pros / cons:  
A) Canonical Bucket operation  
  ✅ Smaller surface and familiar object-style call.  
  ✅ Easier to validate destination before mutation.  
  ❌ Requires additional API or implicit parent rules for demotion.  
B) Explicit Tx operation (recommended)  
  ✅ Expresses top-level promotion and nesting demotion with explicit optional parents.  
  ✅ Centralizes lock, namespace, freelist, and error handling in transaction coordination.  
  ❌ Optional arguments require exhaustive semantics tests.  
Net: B adds semantic-test burden to remove API ambiguity and avoid two competing move paths.

Header: Move bucket API  
Options:  
A) Canonical Bucket operation  
B) Explicit Tx operation  

State: approved  
Actual answer: B — Explicit Tx operation, user chat answer on 2026-12-01.  
Accepted scope: `Tx::move_bucket(child, source, destination)` is the only public move operation; remove `Bucket::move_bucket`. `None` source selects the transaction root, `None` destination promotes the child to the root, and both `None` addresses the same root and returns `SameBuckets`. Preserve reference error order: closed DB, read-only transaction, different DB, missing source bucket, incompatible source value, same destination namespace, existing destination bucket, incompatible destination value.  
History: New contract gap found during code-quality review.

## Test review

Test framework: Rust `cargo nextest` plus `cargo test --doc`; current suite has 26 passing tests, mostly unit/smoke coverage.

Planned coverage map:

```text
CODE PATHS                                            USER FLOWS
[+] Public API contract                              [+] Open/create/reopen
  ├── [PLANNED] exports/signatures/lifetimes            ├── [PLANNED] valid reference file
  ├── [PLANNED] excluded internals unreachable           ├── [PLANNED] new file
  └── [PLANNED] error/missing-result mapping            └── [PLANNED] invalid file rejected
[+] DB lifecycle                                     [+] Managed transactions
  ├── [GAP] shared-handle lock ordering/deadlock         ├── [PLANNED] update success/error
  ├── [GAP] batch retry/idempotency visibility          ├── [PLANNED] view snapshot
  └── [PLANNED] close/reopen/closed-state               └── [GAP] batch callback side-effect timing
[+] Transactions                                     [+] Nested buckets/cursors
  ├── [PLANNED] commit/rollback/drop                    ├── [PLANNED] create/move/delete
  ├── [PLANNED] snapshot isolation                     ├── [GAP] move promotion/demotion/error order
  └── [GAP] stale clones after commit/rollback          └── [PLANNED] cursor boundaries
[+] Buckets/cursors                                  [+] Copy/statistics
  ├── [PLANNED] CRUD/nested/sequence                    ├── [GAP] copy_file atomic failure cases
  ├── [PLANNED] cursor first/last/next/prev/seek        └── [GAP] signed negative stat deltas
  └── [GAP] batch idempotent retry                     └── [PLANNED] write_to exact size
[+] Ordered tree                                     [+] Compatibility/recovery
  ├── [PLANNED] deterministic split/merge/rebalance     ├── [PLANNED] pinned fixtures both directions
  └── [PLANNED] 10,000 randomized model comparisons    └── [PLANNED] corrupted metadata recovery

COVERAGE: planned coverage is broad; 6 new semantics gaps identified.
GAPS: lock ordering/deadlock, batch retry visibility, stale clones after commit,
      move-bucket promotion/demotion/error order, copy_file failure cases,
      signed statistics deltas.
```

Test findings:

1. [CRITICAL] (confidence: 9/10) D2/D3 require tests for concurrent shared-handle calls, lock ordering, and deadlock freedom; no current test covers them.
2. [CRITICAL] (confidence: 9/10) D6 requires tests for coalescing, callback retry, solo fallback, per-caller error delivery, and side-effect timing; no current test covers them.
3. [CRITICAL] (confidence: 8/10) D2/D3 require tests that commit/rollback through one clone invalidates all other clones safely.
4. [CRITICAL] (confidence: 8/10) D4 requires tests for `None` source, `None` destination, both `None`, duplicate handles, wrong-kind entries, and reference error order.
5. [CRITICAL] (confidence: 8/10) D5 requires tests for existing destination, same-file rejection, partial-write failure, symlink policy, and permission preservation.
6. [CRITICAL] (confidence: 8/10) D7 requires tests for negative deltas on out-of-order snapshots and snapshot immutability.

Dispositions: all six are required proof of already-approved behavior. No new test-policy decision is needed; they are added to the implementation task list and Test Plan artifact.

### Test Plan Artifact

Path: `/Users/weirenyan/.gstack/projects/savechina-boltdb-rs/weirenyan-master-eng-review-test-plan-20261201-003000.md`

```markdown
# Test Plan
Generated by /plan-eng-review on 2026-12-01
Branch: master
Repo: savechina/boltdb-rs

## Affected Pages/Routes
- No web routes; library API and durable file format.

## Key Interactions to Verify
- Shared transaction handles across threads; lock ordering and no deadlock.
- Batch coalescing, retry, solo fallback, and per-caller results.
- Commit/rollback through one clone invalidates remaining clones safely.
- Move-bucket promotion, demotion, root-to-root, duplicate, and wrong-kind cases.
- Copy-file overwrite, same-file rejection, partial failure, symlink, and permissions.
- Signed statistics deltas and snapshot immutability.

## Edge Cases
- Both `None` move-bucket arguments return `SameBuckets`.
  Value: protects=namespace root identity; fails_when=root aliases are treated as distinct; why_new=no current test; seam=none; no_claim=none beyond protects
- Copy destination equals database path.
  Value: protects=live database file; fails_when=copy truncates the open database; why_new=no current test; seam=none; no_claim=filesystem permissions beyond test host
- Out-of-order statistics snapshots.
  Value: protects=signed delta semantics; fails_when=negative delta saturates to zero; why_new=no current test; seam=none; no_claim=none beyond protects

## Critical Paths
- Concurrent shared-handle transaction workflow.
  Value: protects=thread-safe transaction state; fails_when=data race or deadlock; why_new=no concurrency test; seam=none; no_claim=lock-free performance
- Batch retry and atomic group commit.
  Value: protects=idempotent retry and per-caller results; fails_when=side effects duplicate or errors misroute; why_new=no batch test; seam=none; no_claim=production scheduler timing
- Atomic copy-file replacement.
  Value: protects=existing destination on failure; fails_when=partial file replaces good backup; why_new=no copy test; seam=none; no_claim=crash-consistent directory fsync on all filesystems

## Tests to Retire
- None.

## Pending Decisions
- None; all listed tests prove approved D2–D7 behavior.
```

### R6: Batch retry and commit semantics

Finding: Code quality finding 3 — batch callback, retry, and commit behavior was undefined.
Plan baseline: `DB::batch` accepted a clonable callback but did not define retry, coalescing, or result delivery (`api-contract.md:64`).
Runtime evidence: bbolt batches concurrent callers, may invoke callbacks multiple times, retries a failing caller alone, and commits the remaining group (`db.go:966`).

Comparison grid:

| Choice | Current plan | A: once/first error | B: bbolt-compatible | C: serial fallback |
|---|---|---|---|---|
| Coalescing | Undefined | No | Up to max batch size/delay | No |
| Callback retries | Undefined | Never | Allowed; idempotency required | Never |
| Failing caller | Undefined | First error returned | Removed and retried solo | Own update |
| Group commit | Undefined | Stops at first error | Remaining group commits atomically | Each call commits |
| Per-caller result | Undefined | One shared error | Each caller receives own result | Each caller receives own result |

Question D6:  
D6 — R6: What callback and commit semantics should `DB::batch` guarantee?  
Project/branch/task: `master`; Bolt Foundation batch coordination contract.  
ELI10: Batch can combine several callers into one write transaction. Because a callback may run more than once, callers need to know when side effects are safe and how failures are reported.  
Stakes if we pick wrong: Callers may apply duplicate side effects, lose expected retry behavior, or observe another caller’s failure as their own.  
Recommendation: B because bbolt’s documented batch contract requires idempotent callbacks, can retry failed callers alone, and commits once for the successful group.  
Completeness: A=6/10, B=10/10, C=5/10.  
Pros / cons:  
A) Run each callback once and return the first error  
  ✅ Simple and predictable for callers.  
  ✅ Avoids duplicate callback side effects.  
  ❌ Does not match bbolt batch retry/coalescing semantics and can starve later callers.  
B) bbolt-compatible batch retry/commit behavior (recommended)  
  ✅ Preserves reference semantics: callbacks may run multiple times and must be idempotent.  
  ✅ Removes a failing caller, retries it alone, and commits the remaining group atomically.  
  ❌ Requires callback `Clone`, careful error routing, and size/delay coordination tests.  
C) Serial fallback: every batch call becomes one update  
  ✅ Easiest implementation and error reporting.  
  ✅ Eliminates retry ambiguity.  
  ❌ Removes batching value and silently changes concurrency/performance behavior.  
Net: B preserves bbolt compatibility at the cost of more concurrency-test coverage.

Header: Batch semantics  
Options:  
A) Run each callback once and return the first error  
B) bbolt-compatible batch retry/commit behavior  
C) Serial fallback: every batch call becomes one update  

State: approved  
Actual answer: B — bbolt-compatible batch retry/commit behavior, user chat answer on 2026-12-01.  
Accepted scope: concurrent batch callers coalesce up to `max_batch_size`; `max_batch_delay` triggers a pending batch; callbacks are `FnMut + Clone + Send + Sync + 'static`, may run multiple times, and must be idempotent. A failing callback is removed and retried alone through a normal update; the remaining group commits atomically. Each caller receives its own success/error result. Permanent side effects are valid only after `batch` returns success.  
History: New contract gap found during code-quality review.

### R5: Statistics difference representation

Finding: Code quality finding 4 — unsigned saturating statistics diverge from the reference.
Plan baseline: `Stats`, `TxStats`, and `BucketStats` use unsigned counters and saturating differences (`api-contract.md:219`).
Runtime evidence: bbolt statistics use signed integers; `Sub` can return negative deltas when snapshots are compared out of order.

Comparison grid:

| Choice | Current plan | A: signed counters/nanoseconds | B: separate delta types | C: unsigned saturating |
|---|---|---|---|---|
| Snapshot counters | `u64` | `i64` | `u64` snapshots | `u64` |
| Elapsed fields | `Duration` | `i64` nanoseconds | `Duration` snapshots | `Duration` |
| Out-of-order difference | Saturates to zero | Negative signed values | Negative values in delta types | Saturates to zero |
| Reference parity | Divergent | Exact | Exact with more types | Divergent |
| Public surface | Three structs | Three structs | Five or more structs | Three structs |

Question D7:  
D7 — R5: How should statistics differences preserve bbolt’s signed semantics?  
Project/branch/task: `master`; Bolt Foundation statistics contract.  
ELI10: bbolt returns negative differences when a newer snapshot is subtracted from an older one. Unsigned saturating subtraction silently reports zero, which can hide a counter reset or comparison mistake.  
Stakes if we pick wrong: Monitoring and debugging tools see false zero deltas instead of real out-of-order or reset conditions.  
Recommendation: A because it preserves reference behavior with the smallest public type surface.  
Completeness: A=10/10, B=9/10, C=4/10.  
Pros / cons:  
A) Signed counters and nanosecond fields (recommended)  
  ✅ Exactly matches bbolt’s signed counter and elapsed-time differences.  
  ✅ Keeps the existing three statistics structs and avoids extra delta types.  
  ❌ `i64` nanosecond fields are less ergonomic than `Duration`.  
B) Separate signed delta types  
  ✅ Keeps snapshot fields ergonomic with `Duration`.  
  ✅ Represents negative deltas precisely.  
  ❌ Adds public delta structs and conversion methods.  
C) Unsigned saturating differences  
  ✅ Simple and panic-free.  
  ✅ Natural for non-negative live counters.  
  ❌ Silently changes observable bbolt statistics behavior.  
Net: A trades some time-field ergonomics for exact reference parity and a smaller API.

Header: Statistics differences  
Options:  
A) Signed counters/nanoseconds  
B) Separate delta types  
C) Unsigned saturating  

State: approved  
Actual answer: A — Signed counters/nanoseconds, user chat answer on 2026-12-01.  
Accepted scope: `Stats`, `TxStats`, and `BucketStats` use signed `i64` counters and signed `i64` nanosecond elapsed-time fields. `difference` performs ordinary signed subtraction and can return negative values for out-of-order snapshots. No saturating subtraction or extra delta types.  
History: New contract gap found during code-quality review.

### R4: Copy-file destination and failure semantics

Finding: Code quality finding 2 — `Tx::copy_file` does not define destination replacement or failure behavior.
Plan baseline: contract says it creates/replaces the destination and applies a policy “documented by tests” (`api-contract.md:147`).
Runtime evidence: no current implementation exists; behavior is proposed, not observed.

Comparison grid:

| Choice | Current plan | A: atomic replace | B: direct truncate/write | C: destination must not exist |
|---|---|---|---|---|
| Existing destination | Undefined | Replaced atomically after complete temp copy | Truncated immediately | Rejected with `AlreadyExists` |
| Same database destination | Undefined | Rejected before mutation | Dangerous truncation possible | Rejected |
| Partial write | Undefined | Original unchanged; temp removed | Destination may be partial | No mutation after validation |
| Permissions | Undefined | Unix source mode retained; Windows default ACL | Same policy | Same policy |
| Crash safety | Undefined | Pre-existing destination survives | Destination may be corrupt | Destination absent until later rename |
| Ergonomics | Undefined | Natural overwrite semantics | Natural but risky | Caller must delete first |

Question D5:  
D5 — R4: What destination and failure semantics should `Tx::copy_file` use?  
Project/branch/task: `master`; Bolt Foundation snapshot-copy contract.  
ELI10: Copying a database snapshot must decide what happens when the destination exists and when the copy fails halfway. Atomic replacement keeps an old good file until a complete new file is ready.  
Stakes if we pick wrong: A failed copy can destroy the only backup or leave a truncated file that looks valid.  
Recommendation: A because atomic replacement gives safe overwrite semantics without requiring callers to delete backups first.  
Completeness: A=10/10, B=4/10, C=7/10.  
Pros / cons:  
A) Atomic replace (recommended)  
  ✅ Pre-existing destination survives partial writes and crashes.  
  ✅ Rejects same-file destinations and supports natural overwrite behavior.  
  ❌ Requires temporary-file and rename handling across platforms.  
B) Direct truncate/write  
  ✅ Simple implementation and predictable byte order.  
  ✅ Avoids rename permission quirks.  
  ❌ Can destroy an existing backup before failure.  
C) Destination must not exist  
  ✅ Avoids accidental overwrite.  
  ✅ Simple validation before work.  
  ❌ Makes routine backup rotation awkward and still needs rename handling.  
Net: A adds implementation complexity to make snapshot copying recoverable.

Header: Copy-file semantics  
Options:  
A) Atomic replace  
B) Direct truncate/write  
C) Destination must not exist  

State: approved  
Actual answer: A — Atomic replace, user chat answer on 2026-12-01.  
Accepted scope: `copy_file` rejects same-file destinations before mutation; writes a complete temporary file in the destination directory, flushes it, and atomically replaces an existing destination. Partial-write failure removes the temporary file and preserves the previous destination. Unix retains source mode; Windows uses default destination permissions. Symlink policy is documented and tested.  
History: New contract gap found during code-quality review.


## Performance review

Evidence and limits:

- No benchmark is authorized before correctness, recovery, compatibility, and documentation gates pass (`plan.md:27`).
- Current code has 273 Clippy errors under `cargo clippy --all-targets -- -D warnings`; the quality gate is not green.
- Current page/inode read paths clone keys and values into `Vec`s (`src/common/node_entry.rs:150`), conflicting with the transaction-borrowed zero-copy goal; this is scaffolding to replace, not a measured final-path result.
- Current node/bucket caches use `RefCell<HashMap<...>>` (`src/bucket.rs:340`, `src/bucket.rs:347`); D2/D3 require sound synchronization and documented lock ordering.
- No-freelist recovery can scan the full database; this is a known bbolt trade-off and must be documented rather than benchmarked now.

Findings:

1. [CRITICAL] (confidence: 9/10) `src/common/node_entry.rs:150` clones every key/value into owned `Vec`s. If retained on the read path, this defeats zero-copy reads and multiplies allocations. The plan already requires transaction-borrowed views; implementation must remove these clones from the public read path.
2. [CRITICAL] (confidence: 8/10) `src/bucket.rs:340`, `src/bucket.rs:347` use shared mutable maps without a documented lock order. D2/D3 require a single lock-order contract and deadlock tests before concurrency claims are accepted.
3. [INFORMATIONAL] (confidence: 8/10) `copy_file` atomic replacement needs same-filesystem temporary-file and directory-sync behavior to make crash safety real; add this to the copy-file test matrix.
4. [INFORMATIONAL] (confidence: 7/10) Long-lived read transactions pin old pages and can block mmap growth; document this operational trade-off and test `initial_mmap_size` behavior.
5. [INFORMATIONAL] (confidence: 8/10) No benchmark is required now. Establish a baseline only after correctness, compatibility, recovery, and documentation gates pass.

Performance dispositions:

| Finding | Disposition |
|---|---|
| Zero-copy read-path clones | Accepted as implementation requirement; covered by T030/T035 and model tests. |
| Lock ordering and deadlock risk | Accepted; D3 requires documented lock order and tests. |
| Copy-file directory durability | Accepted; add to D5 test matrix. |
| Long reader/mmap growth trade-off | Accepted as documentation/test requirement. |
| Benchmark timing | Confirmed deferred until correctness gates pass. |

## Final planning decisions

No new TODO decisions were raised. All review findings map to existing plan requirements or the approved D2–D7 contract changes.

## Approval readiness

`Approval readiness: PASS` — D1, D2, D3, D4, D5, D6, and D7 each cite the user's actual answer and accepted scope. No unresolved review decision remains.

## Required outputs

### NOT in scope

- Administrative, diagnostic, surgery, compaction, CLI, deep inspection, page-detail, repair, and pluggable logging workflows.
- Raw page/FFI access and low-level durable-layout bindings.
- Remote/distributed access and alternative file formats.
- Benchmarks before correctness gates pass.

### What already exists

- Pinned bbolt v1.4.0 reference at commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`.
- Existing page, inode, meta, node, freelist, error, and testing scaffolding under `src/`.
- 26 passing current tests, but only unit/smoke coverage.
- SDD artifacts: `spec.md`, `plan.md`, `research.md`, `data-model.md`, `api-contract.md`, `contracts/file-format.md`, `quickstart.md`, and `tasks.md`.

### Diagrams

```text
DB open -> lock -> mmap -> validate meta0/meta1 -> select highest valid txid
       -> load freelist -> root namespace

read tx  -> snapshot meta -> immutable mapped pages -> bucket/cursor views
write tx -> writer lock -> staged arena -> rebalance/spill -> allocate pages
         -> write dirty pages -> sync data -> write alternate meta -> sync meta
         -> release writer -> commit callbacks

failure before meta sync -> old generation survives
failure after meta sync  -> new generation visible
```

### Failure modes

| Path | Realistic failure | Handling | User result | Critical gap |
|---|---|---|---|---|
| Open | Invalid magic/version/checksum | Reject before mutation | Actionable error | No |
| Open | One valid meta copy | Select valid generation | Database opens | No |
| Commit | Data write fails | Rollback; old meta remains | Error; old data safe | No |
| Commit | Meta sync fails | Reopen old generation | Error; old data safe | No |
| Shared handles | Concurrent mutation | Internal serialization | Serialized calls | No |
| Batch | Callback fails | Retry failing caller alone | Per-caller error | No |
| Copy | Partial write | Temp removed; old destination preserved | Error; old backup safe | No |
| Copy | Same-file destination | Reject before mutation | Error | No |
| Move bucket | Both parents root | `SameBuckets` | Error | No |
| Stats | Out-of-order snapshots | Signed negative delta | Negative values | No |

### Worktree parallelization strategy

| Step | Modules touched | Depends on |
|---|---|---|
| Contract/test harness | `tests/`, `docs/specs/001-bolt-foundation/` | — |
| Safe facade and errors | `src/lib.rs`, `src/errors.rs`, `src/db.rs`, `src/tx.rs`, `src/bucket.rs`, `src/cursor.rs` | Contract/test harness |
| Format codecs and arena | `src/common/`, `src/node.rs`, `src/freelist.rs` | Safe facade |
| Transaction/commit/recovery | `src/db.rs`, `src/tx.rs`, `src/freelist.rs` | Format codecs and arena |
| Concurrency/batch | `src/db.rs`, `src/tx.rs` | Transaction/commit |
| Compatibility/docs | `tests/fixtures/`, `docs/`, `README.md` | All runtime slices |

Parallel lanes: Lane A contract/tests; Lane B format codecs; Lane C docs scaffolding. Shared runtime modules remain sequential.

## Implementation Tasks

Synthesized from this review's findings. Each task derives from a specific finding above.

- [X] **T067 (P1, human: ~4h / CC: ~20min)** — concurrency — Add shared-handle lock-order and deadlock tests  
  - Surfaced by: Test review — D2/D3 concurrency proof missing  
  - Files: `tests/concurrency.rs`  
  - Verify: `cargo nextest run concurrency`
- [X] **T068 (P1, human: ~4h / CC: ~20min)** — batch — Add coalescing, retry, solo fallback, and per-caller result tests  
  - Surfaced by: Test review — D6 batch semantics missing  
  - Files: `tests/concurrency.rs`  
  - Verify: `cargo nextest run concurrency`
- [X] **T069 (P1, human: ~2h / CC: ~10min)** — transaction — Add clone invalidation tests after commit/rollback  
  - Surfaced by: Test review — D2/D3 stale clone behavior missing  
  - Files: `tests/transaction.rs`  
  - Verify: `cargo nextest run transaction`
- [X] **T070 (P1, human: ~3h / CC: ~15min)** — bucket — Add move promotion/demotion/root/error-order tests  
  - Surfaced by: Test review — D4 semantics missing  
  - Files: `tests/api_contract.rs`  
  - Verify: `cargo nextest run api_contract`
- [X] **T071 (P1, human: ~3h / CC: ~15min)** — copy — Add atomic replace, same-file, partial-failure, symlink, and permission tests  
  - Surfaced by: Test review — D5 semantics missing  
  - Files: `tests/transaction.rs`  
  - Verify: `cargo nextest run transaction`
- [X] **T072 (P1, human: ~2h / CC: ~10min)** — stats — Add signed negative-delta and snapshot-immutability tests  
  - Surfaced by: Test review — D7 semantics missing  
  - Files: `tests/api_contract.rs`  
  - Verify: `cargo nextest run api_contract`
- [X] **T073 (P1, human: ~2h / CC: ~10min)** — format — Add 64-byte metadata/checksum boundary fixture assertions  
  - Surfaced by: Architecture review — metadata size corrected  
  - Files: `tests/file_format.rs`  
  - Verify: `cargo nextest run file_format`
- [X] **T074 (P2, human: ~2h / CC: ~10min)** — docs — Document lock ordering, copy durability, and reader/mmap trade-offs  
  - Surfaced by: Performance review — operational guidance missing  
  - Files: `docs/arch.md`, `docs/getting-started.md`  
  - Verify: `cargo doc --no-deps`

### Unresolved decisions

None.

### Completion summary

- Step 0: Scope Challenge — scope accepted as-is.
- Reality rows: 7/7 applicable rows emitted (`PLAN_REALITY: complete`), 0 unverified premises.
- Architecture Review: 3 issues found, 1 accepted change (D3) and 2 informational.
- Code Quality Review: 6 issues found; D4–D7 resolved four contract gaps, two remain implementation tasks.
- Test Review: diagram produced, 6 gaps identified.
- Performance Review: 5 issues found, all mapped to implementation/documentation tasks.
- NOT in scope: written.
- What already exists: written.
- TODOS.md updates: 0 items proposed.
- Failure modes: 0 critical gaps flagged.
- Unresolved decisions: 0 in this review.
- Outside voice: Claude Code unavailable because the custom Anthropic endpoint has no frontier plan-review model configured.
- Parallelization: 3 lanes, 2 parallel / 1 sequential.
- Lake Score: 7/7 answers selecting a 10/10 option / 7 scored decisions.

## DX Review Scorecard

```text
+====================================================================+
|              DX PLAN REVIEW — SCORECARD                             |
+====================================================================+
| Dimension            | Score  | Prior  | Trend  |
|----------------------|--------|--------|--------|
| Getting Started      | 4/10   | 4/10   | —      |
| API/CLI/SDK          | 7/10   | 5/10   | ↑      |
| Error Messages       | 5/10   | 4/10   | ↑      |
| Documentation        | 4/10   | 3/10   | ↑      |
| Upgrade Path         | 4/10   | 4/10   | —      |
| Dev Environment      | 5/10   | 5/10   | —      |
| Community            | 3/10   | 3/10   | —      |
| DX Measurement       | 3/10   | 3/10   | —      |
+--------------------------------------------------------------------+
| TTHW                 | 15 min | 15 min | —      |
| Competitive Rank     | Needs Work                                |
| Magical Moment       | missing via compiling transaction example |
| Product Type         | Library/SDK                               |
| Mode                 | DX POLISH                                 |
| Overall DX           | 4/10   | 4/10   | —      |
+====================================================================+
| DX PRINCIPLE COVERAGE                                               |
| Zero Friction      | gap                                         |
| Learn by Doing     | gap                                         |
| Fight Uncertainty  | gap                                         |
| Opinionated + Escape Hatches | covered                          |
| Code in Context    | gap                                         |
| Magical Moments    | gap                                         |
| Agents Are Users   | gap                                         |
+====================================================================+
```

DX verdict: the plan improves API clarity, but current getting-started documentation is broken and error/debug guidance is incomplete. This is critical DX debt until T063/T074 land.

## CEO Review Summary

The plan is strategically sound: it targets a real compatibility gap, pins the reference, and prioritizes correctness before performance. The largest product risk is not scope ambition but trust: a storage library with unsound concurrency or unreadable files has no adoption path. The approved D2–D7 decisions reduce that risk. No scope expansion is recommended until the MVP (Setup + Foundation + US1) proves safe open/recovery.
## Live DX Audit — 2026-12-01 (`/devex-review`)

Measured on the working tree at `3dde8ec` (dirty: formatting-only changes plus untracked test artifacts). Evidence sources: TESTED = commands run or pages driven in a headless browser; INFERRED = read from files. Product type: Library/SDK. Boomerang baseline: `/plan-devex-review` 2026-11-30 (rubric `agent-ready-v1`, comparable).

### Getting-started audit (TESTED)

```
GETTING STARTED AUDIT
=====================
Step 1: cargo add boltdb-rs (README install line)         Time: 1s    Friction: BLOCKER  Evidence: "the crate `boltdb-rs` could not be found in registry index"
Step 2: workaround: path/git dependency (undocumented)     Time: ~9s cached  Friction: high  Evidence: dependency build emits 212 warnings (38 unused var, 21 unused import, 9 E0133 unsafe-op, 9 elided-lifetime)
Step 3: paste README snippet verbatim                      Time: 1s    Friction: BLOCKER  Evidence: 4 compile errors — E0433 `Options` not in `self`, E0061 `DB::open` takes 1 arg, E0599 `DB::put`, E0599 `DB::get`
Step 4: minimal DB::open(path)                             Time: 1s    Friction: silent failure  Evidence: returns Ok for a nonexistent directory, a plain-text file, and an empty path; update() never commits; close/sync/stats/info/batch are todo!() (48 todo!() in src)
Step 5: look for examples/docs                             Time: —    Friction: BLOCKER  Evidence: examples/ empty; docs/getting-started.md is 0 bytes; docs/arch.md is an outline with `plantuml a -> b`; README ends with "This is a placeholder..."
TOTAL: 5 steps, TTHW NOT ACHIEVABLE (Red Flag: > 10 min)
```

Score **1/10**. A 10 for this crate: `cargo add boltdb-rs` resolves, README snippet compiles unchanged, `cargo run --example foundation` demonstrates open/update/view/cursor/commit, and `docs/getting-started.md` walks the same flow in under 5 minutes.

### API/SDK ergonomics audit (TESTED via rustdoc + scratch build)

- Effective public surface: `DB { open, open_with, path }`, `Tx` (no public methods), `Bucket` (no public methods; `pub Arc<BucketCell<'tx>>` tuple field exposes a private type in docs), `Error`, `Result`. `Options` lives in a private module, so `open_with` cannot be called. `Cursor`, `Entry`, `Stats`, `TxStats`, `BucketStats`, `FreelistType`, `Info` are not exported. `DbApi`/`TxApi`/`BucketApi`/`CursorApi` are `pub` traits in private modules (unreachable, non-idiomatic `*Api` suffix). Rustdoc search for `cursor`, `options`, `stats` finds nothing because nothing public exists.
- Runtime behavior: `RawDB::new` performs no I/O; every open "succeeds". `update` discards the commit; `batch`, `close`, `sync`, `stats`, `info` panic via `todo!()`.
- Naming inventory relevant to the approved "reuse Raw* internals" direction: `RawDB`, `RawTx`, `RawBucket`, `RawCursor`, `RawNode` exist as `pub(crate)` storage-backed handles beside the public `DB`/`Tx`/`Bucket`/`Cursor` wrappers — a sound private convention (document it once in a module doc: `Raw* = storage-backed handle; the public wrapper is the safe API`). Pages are `Page` (mapped view) and `OwnedPage` (staged); there is no `RawPage` type — if the prefix convention is kept, `Page` is the candidate for a crate-private rename, no public impact. `DB` (not `Db`) is pinned by `api-contract.md` for bbolt familiarity; acceptable and consistent with `rocksdb`'s Rust binding.
- Rust-convention gaps: `Error::Io(String)` drops `io::Error` (no `source()`, no path); public `set_*` setters on `Stats` mirror Go exported fields (prefer `pub` fields or getters); free `clone_bytes()` duplicates `slice::to_vec`; no `[lints]` section; no `rust-version` (MSRV 1.85 is decided but undeclared); `cargo package` warns no description/license/repository, so `cargo publish` cannot succeed.

Score **2/10**. A 10: contract API exported with builder-style `Options`, every public item carrying a compiling `# Examples` doctest, `cargo-semver-checks` in CI, zero `todo!()` on public paths.

### Error-message audit (agent-ready; behavior TESTED, texts INFERRED from `src/errors.rs`)

- **CAP4 — failure signalled as success**: `DB::open` returns `Ok` on a nonexistent directory, a non-bolt text file, and `""`. An unattended agent would report success. Score capped at 4/10; reported as a must-fix before any release.
- **CAP6 — missing fix/recovery/context**: messages are `#[error("io error: {0}")]`, `"invalid database"`, `"timeout"`, `"resize failed"`, `"tx not writable"`; `Io(String)` is built from `e.kind().to_string()` so the path and OS error are lost; `From<&'static str>` feeds `Unexpected(&'static str)`. No `source()` chain anywhere.
- Panics on expected failure paths: 48 `todo!()` in `DbApi`, `BucketApi`, cursor helpers. Constitution requires panic-free expected failure paths.
- Error doc comments are Go comments (`/// ErrConfig`, "Returned when io be opened failed").

Score **2/10**. A 10: `Error` variants carry `path`/`expected`/`actual`, `#[source] io::Error`, "what: …; fix: …" texts, a stable error kind for agents, and `tests/error_paths.rs` asserting each public failure.

### Documentation audit (TESTED via rendered rustdoc in headless Chromium; screenshots in `/tmp/boltdb-dx-shots/`)

- rustdoc landing page shows the Go package doc verbatim ("package bbolt implements a low-level key/value store in pure Go", "will cause Go to panic"); crate items list `Bucket`, `DB`, `Tx`, `Error`, `Result` only; no `# Examples` (`cargo test --doc`: 0 tests); no repository/homepage link.
- `DB` page documents three functions; `open_with` links to the unreachable `Options`. `Bucket` page renders `pub struct Bucket<'tx>(pub Arc<BucketCell<'tx>>)` with no methods.
- `docs/getting-started.md` is empty; `docs/arch.md` is a placeholder outline; README claims "Supports all BoltDB features" against 48 `todo!()`; no CHANGELOG, CONTRIBUTING, compatibility matrix, or format documentation is tracked (`docs/specs` is gitignored).

Score **1/10**. A 10: crate doc with a compiling quick-start, per-type doctested examples, tutorial in `docs/getting-started.md`, page-format/B+tree/transaction architecture in `docs/arch.md`, bbolt compatibility matrix, docs.rs build with `--all-features`.

### Upgrade-path audit (INFERRED)

- No CHANGELOG, no semver/MSRV policy text, no migration guide, zero Rust `#[deprecated]` attributes (the 12 grep hits are commented-out Go `Deprecated:` notes in `src/tx.rs`), version `0.0.1`, format-compat pin exists only in ignored spec files.

Score **1/10**. A 10: Keep-a-Changelog CHANGELOG, semver + MSRV policy, `cargo-semver-checks` gate, `#[deprecated(since, note)]` with migration notes, bbolt file-format read/write compatibility table per release.

### Developer-environment audit (commands TESTED, files INFERRED)

- No CI: `.github/` absent (GitHub API 404). `cargo fmt --check` passes. `cargo clippy --all-targets -- -D warnings` fails with 310 error lines across 12 kinds; plain `cargo build` emits 212 warnings. `cargo nextest run`: 26/26 pass (handoff). Edition 2024 declared; MSRV undeclared; no `rust-toolchain.toml`.
- `tests/common/mod.rs` is empty; `src/testing.rs` helpers are `#[cfg(test)]` so integration tests cannot reuse them; `tests/` mixes Go sources (`main.go`, `go.mod`) with Rust tests. Hygiene: `src/common/.mod.rs.swp`, `tests/test.db`, `tests/boltdb_test` are untracked artifacts; `docs/specs` is intentionally gitignored, so the SDD artifacts remain local review inputs rather than committed files. T254 keeps that ignore by explicit user decision.
- Historical review: 12 direct dependencies at audit time; `once_cell` and `bytes` were candidates to drop. Current state (2026-12-10, T248): 11 direct dependencies; `bytemuck`, `bytes`, and `fnv` are retained by explicit user decision for manual code/future use, not active codec paths.

Score **3/10**. A 10: GitHub Actions on 3 OS (fmt, clippy `-D warnings`, nextest, doctests, MSRV 1.85 + stable, `cargo-semver-checks`, `cargo-deny`), shared `tests/common` helpers, local gitignored SDD artifacts, ignore rules for `*.db`/`*.swp`.

### Community audit (GitHub TESTED via `gh`; outbound links INFERRED)

- `savechina/boltdb-rs`: public, Apache-2.0, description "boltdb is  rust implement", 0 stars, 1 fork, issues enabled (0 open), discussions disabled, no `.github/` templates, no CONTRIBUTING/SECURITY, no topics, no badges, README links only to etcd-io/bbolt (attribution present, good).

Score **2/10**. A 10: CONTRIBUTING.md mirroring the AGENTS.md gates, bug/compatibility issue templates (bbolt version, Rust version, OS, repro db, expected Go behavior), PR template, Discussions enabled, CI badge, roadmap tied to bbolt versions.

### DX-measurement audit (INFERRED)

- No issue templates, no release checklist, no benchmark baseline (correctly gated behind correctness by the constitution), no docs build badge, no TTHW instrumentation.

Score **2/10**. A 10: issue templates capturing environment + reference behavior, criterion benchmarks once the correctness gate passes, docs.rs badge, release checklist, compatibility-gap report form tied to the bbolt test matrix.

### Live DX scorecard

```
+====================================================================+
|              DX LIVE AUDIT — SCORECARD                              |
+====================================================================+
| Dimension            | Score  | Evidence                                   | Method   |
|----------------------|--------|--------------------------------------------|----------|
| Getting Started      |  1/10  | cargo add fails; README snippet 4 errors; DB::open no-op | TESTED |
| API/CLI/SDK          |  2/10  | rustdoc surface = DB{open,open_with,path}; Options unreachable | TESTED |
| Error Messages       |  2/10  | open() returns Ok on bad paths (CAP4); Io(String) loses source | PARTIAL  |
| Documentation        |  1/10  | rustdoc = Go doc verbatim; getting-started.md 0 bytes | TESTED |
| Upgrade Path         |  1/10  | no CHANGELOG/policy/deprecations            | INFERRED |
| Dev Environment      |  3/10  | no CI; clippy 310 error lines; fmt pass; tests 26/26 | PARTIAL  |
| Community            |  2/10  | 0 stars, no templates/CONTRIBUTING/discussions | PARTIAL  |
| DX Measurement       |  2/10  | no templates/benchmarks/badges              | INFERRED |
+--------------------------------------------------------------------+
| TTHW (measured)      | NOT ACHIEVABLE | 5 steps, blocked at step 1 and 3   | TESTED   |
| Overall DX           |  2/10  |                                            |          |
+====================================================================+
```

### Boomerang: plan vs reality

```
PLAN vs REALITY
================
| Dimension        | Plan Score | Live Score | Delta  | Alert |
|------------------|-----------|-----------|--------|-------|
| Getting Started  | 4/10      | 1/10      | -3     | ⚠     |
| API/CLI/SDK      | 7/10      | 2/10      | -5     | ⚠     |
| Error Messages   | 5/10      | 2/10      | -3     | ⚠     |  (same rubric agent-ready-v1)
| Documentation    | 4/10      | 1/10      | -3     | ⚠     |
| Upgrade Path     | 4/10      | 1/10      | -3     | ⚠     |
| Dev Environment  | 5/10      | 3/10      | -2     | ✓     |
| Community        | 3/10      | 2/10      | -1     | ✓     |
| DX Measurement   | 3/10      | 2/10      | -1     | ✓     |
| TTHW             | 15 min     | blocked    | —      | ⚠     |
```

Reading: the plan scored the *intended* post-implementation experience; the live audit measures today's tree. The deltas are expected to close as T005–T009, T023, T061, T063, and T074 land. The plan review over-estimated API/SDK by 5 points because the current public surface is smaller than the contract assumes; re-audit after the foundation phase.

### Fixes (numbered; letters are options)

1. **CAP4: `DB::open` must fail fast.** (A, recommended) Land T013/T014 so `open` validates/creates the file, reads meta pages, and returns `Error::Invalid`/`Io` with path context; until then, mark the crate `0.0.1` pre-release and state "not yet functional" in README. (B) Return `Error::Unexpected("open not implemented")` as a temporary honest failure.
2. **TTHW blockers.** (A, recommended) Keep `cargo add boltdb-rs` as the install line only after `cargo publish` succeeds; until then document `boltdb-rs = { git = "https://github.com/savechina/boltdb-rs" }`, and replace the README snippet with the contract API once T009 exports it. (B) Publish an early `0.0.2` with honest docs now.
3. **Clippy/warning baseline.** (A, recommended) Add a task before T010 to drive `cargo clippy --all-targets -- -D warnings` to zero on the existing code so new slices stay clean (the exit gate already requires it). (B) Accept debt and fix at T061 — risks a 300+-error cleanup at the end.
4. **Community/CI surfaces not in tasks.md.** Add tasks for `.github/workflows/ci.yml` (fmt, clippy -D warnings, nextest, doctests, MSRV 1.85 + stable on Linux/macOS/Windows), `CHANGELOG.md`, `CONTRIBUTING.md`, issue/PR templates, Cargo `[package]` metadata + `rust-version` (fold into T001), `#[lints]` section.
5. **Crate docs.** Rewrite `src/lib.rs` crate docs in Rust terms (T023) — remove "pure Go"/"Go to panic" text; add a compiling quick-start; keep the bbolt attribution paragraph.
6. **Hygiene.** Keep `docs/specs` local and gitignored per explicit user decision, track `.specify` so the workflow remains reviewable, and ignore `*.db`, `*.swp`, test binaries.

## bbolt Engine Feature Map and TLA+ Gap Analysis (2026-12-11)

The complete bbolt v1.4.0 engine feature → Rust port inventory is
[`contracts/engine-feature-map.md`](contracts/engine-feature-map.md). It maps
every lifecycle/option, transaction, bucket, cursor, statistics, error,
durable-format, concurrency, and recovery feature to its Rust surface, FR/SC,
executable evidence, and status (implemented / represented / excluded / gap).

Key conclusions:

- The standard engine surface is implemented and tested; the public API is a
  documented idiomatic adaptation, not a literal Go signature copy.
- Excluded surface is intentional and cited by FR-010 (admin/diagnostic/CLI/
  page-level/repair/pluggable logging, plus the `Bucket::move_bucket` duplicate).
- Open engine gaps: close-with-active-transaction (T259), deterministic
  ENOSPC/meta/fsync/resize injection (T260), true cross-process lock (T261),
  machine-readable fuzz evidence (T266), and the business-logic gap tests (T284).
- The TLA+ model covers meta selection, atomic commit/rollback, torn writes,
  freelist pinning, remap, lock order, stale handles, and abstract tree repair.
  It does **not** model batch coalescing, cross-process lock timeout,
  ENOSPC/resize/fsync failure, sequence wrap, nested-bucket hierarchy/move,
  inline↔page transitions, cursor traversal, txid wrap, or `no_sync`/
  `no_grow_sync` durability boundaries; those stay with integration/fuzz/DST/
  Kani/Verus, and T281 extends the close/failure/batch boundaries.
- `contracts/main-scope-gap-analysis.md` records the separate bbolt `main`
  non-claim: `MaxSize`, `NoStatistics`, cyclic move protection, write-after-move,
  `DeleteBucket` descendant fix, `Tx.Check` hardening, the meta-page lock, and
  Windows max-size mmap behavior are not implemented or claimed.

## Performance Approach for the Compatibility API (2026-12-11, PF-01)

Correctness and compatibility come first (FR-044). The performance plan keeps
the public API and file format unchanged and optimizes internals only:

| Bottleneck | Approach | Gate |
|---|---|---|
| Per-record read copies | Zero-copy `&'tx [u8]` views into the mapping snapshot | `tests/zero_copy_read.rs` allocation counters |
| Cursor traversal allocations | Reuse the frame stack and indices; no per-step `Vec` | Criterion scan baseline |
| Commit fsync | One meta fsync per commit; `no_sync`/`no_grow_sync` boundaries; batch group commit | `tests/batch.rs`, Criterion commit baseline |
| Freelist merge cost | Array/hashmap backends, contiguous-span cache, avoid O(n) merges | Criterion churn baseline |
| Node materialization | Touched-path only, arena-backed nodes, no per-record heap objects | `tests/btree_engine.rs` |
| Lock hold time | Writer → trees → node_arena → meta → leaf locks; short leaf holds | `tests/concurrency.rs` |
| Dirty-page writes | Ascending page order; vectored writes where available | Criterion commit baseline |
| Copy/write-to | Streaming writer, no whole-file buffering | `tests/api_parity.rs` |
| Statistics | Snapshot copies, no read-path atomics | `tests/api_parity.rs` |
| API dispatch | Concrete structs, inherent methods, no trait objects; `#[inline]` on hot accessors | Criterion point-read baseline |

No optimization lands before the correctness, recovery, compatibility, and
memory-safety gates pass; the representative Criterion suite and the 5%
regression budget remain the acceptance gate (T283 adds the profiling evidence).

## Developer Experience Review (2026-12-11)

**Product type**: Library/SDK (embedded Rust key/value store). There is no web
UI; DX evidence is the README, rustdoc, examples, error messages, migration
path, and verification ladder.

### Personas and journeys

| Persona | Journey | Primary friction |
|---|---|---|
| Rust application developer | discover → install → open → write/read → debug → upgrade | package name vs import path; durability flags |
| Go bbolt migrator | evaluate → map API → open existing file → migrate calls → verify | `Bucket::move_bucket` omission; `get` Option; `write_to` return; excluded admin API |
| Agent / CI integrator | add dependency → run gates → parse evidence → repair | short error strings; complex verification ladder |
| Contributor | read architecture → change a module → run proofs | many formal tools; module ownership |

### DX scorecard

| Dimension | Score | What a 10 looks like |
|---|---|---|
| Usable | 7 | One-line install, copy-paste examples that compile, no package/import-name stumble; a migration guide removes the Go-API surprises. |
| Credible | 9 | Pinned v1.4.0 compatibility, byte-level interop, extensive verification; close the close-wait/failure/cross-process gaps to reach 10. |
| Findable | 7 | README + getting-started + arch + rustdoc; add a published examples index and migration guide. |
| Useful | 8 | Covers the standard engine; document the excluded surface and alternatives explicitly. |
| Valuable | 8 | Pure Rust, zero-copy, bbolt-compatible; publish benchmarks and compatibility evidence. |
| Accessible | 6 | Library-only (no async/CLI); the new Linux/macOS/Windows matrix improves reach. |
| Desirable | 7 | Strong engineering story; showcase the Go-file-in-Rust zero-copy moment. |
| Agent-ready | 6 | Machine-readable verification report exists; add operation context to `Display` and structured error hints. |

**TTHW**: with the README example, hello-world is ~2–4 minutes
(competitive); a Go migration is ~5–10 minutes without a guide (needs work).
**Magical moment**: open a Go bbolt file in Rust and read it zero-copy — make
this the first interoperability example.

### DX findings and tasks

| Finding | Friction | Task |
|---|---|---|
| No Go→Rust migration guide | API differences surprise migrators | T285 (PF-02) |
| `no_sync`/`no_grow_sync` durability semantics are not in the README | Data-loss trap | T285 (PF-02) |
| Error `Display` lacks operation context | Agents cannot self-repair precisely | T285 (PF-02) |
| Verification ladder is hard to navigate | Contributors run the wrong gate | T286 (PF-02) |
| No published examples index / rustdoc landing page | Discovery friction | T286 (PF-02) |
| Package name `boltdb-rs` vs import `boltdb` | First-run stumble | T285 (PF-02; package name is fixed by crates.io) |

## Convergence (2026-12-11)

A `$speckit-converge` audit compared the codebase to `spec.md`, `plan.md`, and
`tasks.md`. Existing open tasks own the close-wait, failure-injection,
cross-process-lock, fuzz-evidence, TLA+, performance, and DX work. The audit
appended eight new tasks (T287–T294) for gaps not already covered:

| ID | Gap | Evidence | Task |
|---|---|---|---|
| CF-01 | `RawDB::meta()` panics on double-invalid metadata reachable from public `stats`/`sync` | `src/db.rs:784` | T289 |
| CF-02 | `DB::close` syncs unconditionally even under `no_sync` (bbolt does not) | `src/db.rs:1098` | T288 |
| CF-03 | MSRV scope undocumented/unenforced; Shuttle blocks Rust 1.85 test builds | `Cargo.toml`, `shuttle-engine 0.1.9` | T287 |
| CF-04 | No design-pattern parity matrix | feature map | T290 |
| CF-05 | No public API surface snapshot | `src/lib.rs` | T291 |
| CF-06 | No unsafe inventory/Miri/ASan evidence | `scripts/check-allowlist.sh` | T292 |
| CF-07 | Interop fixture coverage not audited per format feature | `tests/interop.rs` | T293 |
| CF-08 | No error-path matrix for every public variant | `src/errors.rs` | T294 |

Port-fidelity findings PF-01..PF-06 are recorded in `spec.md`; PF-03 is resolved by the
FR-010 rewording, PF-05/PF-06 are informational, and PF-01/PF-02/PF-04 map to T283/T285/T286/T276.

Summary: 94 requirements checked, 294 tasks, 78/94 traceability excluding the
T274 enumeration task, 20 open tasks, 8 new convergence tasks. No new critical
findings; the P1 close-wait and failure-injection gaps remain owned by T259/T260.

## GSTACK REVIEW REPORT

| Review | Trigger | Why | Runs | Status | Findings |
|--------|---------|-----|------|--------|----------|
| CEO Review | `/plan-ceo-review` | Scope & strategy | 1 | issues_open | mode: HOLD, 0 critical gaps |
| Outside Review | Claude Code `/plan-ceo-review` | Independent 2nd opinion | 1 | unavailable | no frontier plan-review model configured |
| Eng Review | `/plan-eng-review` | Architecture & tests (required) | 1 | issues_open | 14 issues, 0 critical gaps |
| Design Review | `/plan-design-review` | UI/UX gaps | 0 | — | not applicable |
| DX Review | `/plan-devex-review` | Developer experience gaps | 1 | issues_open | score: 4/10 → 4/10, TTHW: 15 min → 15 min |
| Live DX Audit | `/devex-review` | Measured developer experience | 1 | issues_open | score: 2/10, TTHW: blocked, 5 tested/3 inferred |

**OUTSIDE COVERAGE:** Claude Code, plan-review, unavailable, no findings; custom Anthropic endpoint lacks a frontier plan-review model.

**VERDICT:** CEO + DX ISSUES OPEN; LIVE DX AUDIT 2/10 (CAP4: `DB::open` signals success on invalid input); ENG REVIEW REQUIRED — resolve the mapped implementation tasks before declaring the plan review clean.

NO UNRESOLVED DECISIONS

---

## Complete B+tree Engine Architecture (2026-12-02, `$speckit-plan`)

**Mandate**: Constitution IV requires "a sorted B+tree … `bucket` owns tree and bucket operations, `cursor` owns traversal, `node` owns in-memory tree changes." The 2026-12-02 analyze proved the shipped engine is a format-compatible ordered-map simplification, not this architecture. This plan designs the **complete, reference-faithful engine** (etcd-io/bbolt `node.go`/`cursor.go`/`bucket.go`/`tx.go` @ `0d51685`), reusing the sound durable layers.

**Spec alignment (required follow-up)**: FR-031's 2026-12-02 "ordered map staging" revision conflicts with Constitution IV and MUST be reverted to node-tree ownership via `$speckit-clarify`/`$speckit-specify` (a clarification cannot dilute a MUST principle). This plan designs to Constitution IV; `data-model.md` is updated accordingly. The **public API (`api-contract.md`) is unchanged** — this is an internal re-architecture, SemVer-safe.

### Keep / replace boundary

| Layer | Disposition |
|---|---|
| `common/*` (Page/Inode/Meta/InBucket codecs, overflow encoding) | **KEEP** — faithful, interop-proven |
| `db.rs` (open/lock/mmap/remap/`alloc_pgid`/`write_node`/page reads/freelist load/scan) | **KEEP** — add held-read-guard option for zero-copy phase |
| `freelist.rs` (array/hashmap, pending/release/pins/restore) | **KEEP** |
| `errors.rs`, stats, options, batch, copy/write_to | **KEEP** |
| `tx.rs` staging (`BucketStage` BTreeMap, load-all, full re-spill) | **REPLACE** with node-arena tx + lazy buckets + incremental COW commit |
| `node.rs` (`NodeData` DTO + `spill_leaves`) | **REPLACE** with live `Node` + arena + split/rebalance/spill/deref |
| `cursor.rs` (map-key navigation) | **REPLACE** with page/node-stack cursor |
| `bucket.rs` internals (path→BTreeMap) | **REPLACE** internals with lazy node materialization; public methods unchanged |

### Ownership model (Rust-sound, no raw pointers — FR-031 invariants)

- **`NodeArena`** [historical name `BTreeArena`]: generational slab (`Vec<NodeSlot>`, free list) with `NodeId { index: u32, generation: u32 }`. Stale handles fail to resolve (use-after-free prevention). This is the previously-deleted arena design — now **wired** as the live tree store (its deletion was the wrong resolution of "unwired"; Constitution IV requires it). No `unsafe`.
- **Hand-written first**: keep the transaction-scoped hand-written slab for the foundation. Do not add `slab`, `slotmap`, or `generational-arena` until node handles become longer-lived/shared, allocator pressure is measured, or custom slot/generation maintenance exceeds the dependency benefit. If upgraded, choose a generation-native container rather than raw `slab`.
- **`Node`** (owns in-memory tree changes): `{ is_leaf, pgid: PgId, key: Vec<u8>, parent: Option<NodeId>, children: Vec<NodeId>, inodes: Vec<Inode>, unbalanced: bool, spilled: bool }`. Parent/child/sibling are `NodeId` links — never pointers or shared cells.
- **Per-bucket node cache**: `HashMap<PgId, NodeId>` (bbolt `b.nodes`) + `root_node: Option<NodeId>`; owned by the bucket within the tx.
- **Tx state**: owns the `NodeArena` + bucket registry; mutation serialized by the buckets mutex (arena access under the same mutex → `Sync` sound). Read and write txs both materialize nodes **lazily** (fixes load-all O(DB)).

### Live node operations (port of `node.go`)

- `put(old_key,new_key,value,pgid,flags)` / `del(key)` — in-place inode edit; `del` marks `unbalanced`.
- `split(page_size)` / `split_two` / `split_index(threshold)` — `MinKeysPerPage = 2`, `FillPercent` (default 0.5, clamp 0.1..1.0); creates a parent branch when the root splits; **works on branch and leaf** → multi-level balance.
- `spill()` — recursive children-first, dirty-tracked (`spilled`), split into page-sized nodes, free old `pgid` into pending, allocate contiguous pages, write, insert into parent inodes, propagate a new root; **inline-aware**.
- `rebalance()` — merge underfilled nodes with left/right sibling, reparent children, collapse single-child root branch, propagate upward (port of `node.go:365`).
- `dereference()` / `free()` — drop in-memory nodes at tx end; free pages.
- `size/size_less_than/min_keys/page_element_size/child_at/child_index/next_sibling/prev_sibling/remove_child` — supporting helpers.

### Bucket (lazy materialization, port of `bucket.go`)

`Bucket { tx, root: PgId, root_node: Option<NodeId>, nodes: HashMap<PgId,NodeId>, inline_page: Option<...> }`. `node(pgid, parent)` materializes from the page on first access and caches (bbolt `bucket.node`); `put/get/delete` operate on the materialized root node; `inlineable()`/`max_inline_bucket_size()` drive inline spill. Nested buckets are independent sub-trees; sequences preserved.

### Cursor (page/node-stack, port of `cursor.go`)

`Cursor { bucket, stack: Vec<ElemRef> }`, `ElemRef { node: NodeId, index: usize }` (node-based primary design). `search(key, pgid)` descends pushing frames; `search_node`/`nsearch` binary-search; `next/prev` walk the stack with sibling descent; `first/last/seek/key_value/delete`. Traversal is O(log n + steps) — replaces the O(n²) map-key rebuild. Nested-bucket entries yield `value == None`; delete rejects positioned buckets.

### Commit (incremental COW, port of `tx.go`)

`commit` → `root.rebalance()` → `root.spill()` (only dirty nodes; multi-level; inline) → free old root + old freelist page → write freelist → publish datasz → alternate meta + fsync → remap → close. Freelist pending/release/pins model (T069–T071) retained. Failure restores the pre-commit freelist snapshot.

### Zero-copy snapshot architecture (2026-12-06, supersedes held-guard P5b)

`RawDB` owns the current mapping as a cheaply cloneable `Arc<Mmap>` snapshot behind a short-lived lock. At read-transaction begin, `RawTx` clones one `MappingSnapshot(Arc<Mmap>)`; cursor/get borrows decode directly from that snapshot and never clone record bytes. A writer constructs the replacement mapping outside the lock, swaps the current `Arc` only after successful commit publication, and drops its lock before returning. Old snapshots remain alive solely through `RawTx`; reader/writer lifetimes are independent.

Read cursors avoid owned `Inode` copies by decoding mapped branch/leaf elements in place into transaction-borrowed views. Only writable transactions materialize owned `Node`/`Inode` state for the touched path. Mapping is mandatory: open-time failure is actionable; failed commit remap aborts without metadata/freelist publication and old readers retain their snapshot.

Memory-safety gates are an FR-045 allowlist audit in the library plus unsafe-free integration/example/bench targets. `memmap2` is the mature writable-file mapping boundary; pure-safe little-endian field decoders perform checked decoding. Internal unsafe in dependencies is allowed. Correctness/recovery/concurrency/compatibility gates precede benches. Benchmarks save a host-local release baseline (`zero-copy-v1`) and enforce <=5% regression for point reads, scans, writes, remap churn, and concurrency.

### Delivery phases (for `$speckit-tasks`)

- **P1** NodeArena + live Node ops (put/del/split/split_index/rebalance/deref/free) + mechanic-level unit tests (FR-026 split/merge/rebalance).
- **P2** Bucket lazy materialization + node cache; put/get/delete via nodes.
- **P3** Page/node-stack Cursor (search/nsearch/next/prev/first/last/seek/delete).
- **P4** Recursive multi-level spill + inline buckets + incremental COW commit integration.
- **P5** Remove load-all for reads and make transaction-owned `Arc<Mmap>` zero-copy snapshots the default read path.
- **P5a** Remove crate-owned `unsafe` using safe mapping/page views; add forbid-unsafe and source-audit gates.
- **P5b** Prove remap independence, old-snapshot validity, stale-handle teardown, and mapping-failure rollback.
- **P6** Performance baseline (no per-record copies, cursor O(log n + k), incremental spill write-amplification) + 5% regression gate + full gates + Go interop re-verify + docs.

Each phase: mechanic/behavior test first → implementation → fmt/clippy/test/interop gates (FR-025 order). Public API and file format unchanged throughout; interop must stay 11/11.

### Complexity tracking (Constitution I justification)

The node arena + live ops are **required by Constitution IV**, not speculative abstraction (Rule of Three satisfied: bbolt is the concrete reference use). No public traits, no async, no new backend. The generational slab is the minimal sound ownership for a mutable pointer-linked tree in Rust. New crate: none required (hand-rolled sound arena); `slab`/`typed-arena` evaluated as alternatives (research §17).

**Upgrade policy**: hand-write the generational slab now; do not introduce `slab`, `slotmap`, or `generational-arena` in the foundation. Revisit only after concrete lifecycle, performance, or maintenance pressure appears. A later migration should favor a generation-native container over raw `slab`.

---

## Industrial Equivalence & Usage Example Architecture (2026-12-06, `$speckit-plan`)

### Decision boundary

This section implements FR-057–FR-061 without redesigning the storage engine, public traits, file format, commit path, or verification toolchains. It treats bbolt v1.4.0 as the external behavioral oracle, uses the existing 282-row parity matrix as the seed inventory, and adds the machine-readable evidence needed by external users. It is not a literal Go-to-Rust source conversion except for the bounded public-example requirement in FR-061. FR-062's Kani inventory, manifest, and gate policy are specified in the separate Kani Formal Verification Architecture section below.

### Package and import identity

1. Keep `Cargo.toml [package] name = "boltdb-rs"` so dependency resolution and future crates.io publication remain possible.
2. Add `[lib] name = "boltdb"` with the existing `path = "src/lib.rs"`, making the public Rust path `boltdb::DB`, `boltdb::Options`, `boltdb::Result`, etc.
3. Rename every supported-surface occurrence of `boltdb_rs` to `boltdb` in README, docs, rustdoc, tests, examples, and benches. Internal module references continue to use `crate::`.
4. Keep the repository directory `boltdb-rs`; do not rename source files or module paths solely for branding.
5. Add a contract test that parses `cargo metadata`, asserts `package.name == "boltdb-rs"`, `library.name == "boltdb"`, and scans supported public examples/docs for prohibited `boltdb_rs`.

### Conversion-equivalence ledger

The authoritative ledger is `verify/evidence/conversion-ledger.json`, generated/reviewed from `parity-matrix.md` rather than kept as prose-only evidence. Schema version 1 rows are:

```json
{
  "id": "bbolt-ExampleBucket_Put",
  "kind": "example|test|benchmark|workflow|module-boundary",
  "reference": {"repository": "etcd-io/bbolt", "revision": "0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb", "path": "bucket_test.go", "entry": "ExampleBucket_Put"},
  "contracts": ["FR-009", "api-contract#bucket"],
  "inputs": {"fixture": "bucket-put", "generator": "scripts/make-verification-datasets.py", "dataset": "datasets/bucket-put.json"},
  "rust_artifacts": ["examples/bucket_put.rs", "tests/transaction.rs:update_put_commit_reopen_view_get"],
  "coverage": "direct|represented|benchmark-derived|excluded",
  "comparator": {"mode": "semantic-event|file-bytes|error-kind", "schema": "schemas/example-result-v1.json"},
  "verification": {"dynamic": "cargo run --example bucket_put", "formal": null, "dst": null, "latest": "pending"},
  "provenance": {"origin": "human|llm-assisted", "reviewer": "pending", "prompt_digest": null}
}
```

Rules:

- Every current parity-matrix row becomes one or more ledger rows; multiple Go rows may share a broader Rust artifact only when the row lists all covered contracts.
- Functional module boundaries not represented by an entry point receive explicit rows with a source anchor and Rust artifact/test boundary.
- `coverage = excluded` must cite FR-010 and name the excluded capability; it cannot claim runtime parity.
- CI validates schema, uniqueness, reference revision, artifact existence, comparator existence, provenance completeness, and `latest != pending` for every in-scope row.
- The ledger is data, not test logic. Failures link back to ordinary Rust tests, example runs, interop commands, proofs, or DST scenarios; no custom correctness logic hides in JSON.

### External verification bundle

The bundle lives under `verify/evidence/` and is intentionally boring:

| Artifact | Purpose |
|---|---|
| `verify/evidence/manifest.json` | Pins bbolt v1.4.0/commit, boltdb-rs revision, schema version, tool versions, dataset list, comparator set, expected report schema. |
| `verify/evidence/datasets/*.json` | Deterministic operations, keys/values, buckets, options, expected errors/invariants, and benchmark-derived workload shapes. Timing values are labels/baselines, not cross-language correctness assertions. |
| `verify/evidence/schemas/*.json` | Result-event, error-kind, file-inventory, example-output, ledger, provenance, and final report schemas. |
| `scripts/make-verification-datasets.py` | Regenerates deterministic fixtures and dataset hashes. |
| `scripts/run-verification.sh` | Runs pinned Go and Rust validation paths, invokes comparators, and writes `verification-report.json`. |
| `verify/evidence/README.md` | External-user quickstart and interpretation rules; no private implementation detail. |

`run-verification.sh` accepts `--bbolt-dir`, `--output-dir`, and `--profile smoke|release` (optional extension later). The smoke profile is the release gate. It runs:

1. fixture generation from committed deterministic seeds;
2. pinned Go tests/examples/workload harnesses through the existing Go reference driver;
3. Rust model/interop/integration tests plus all FR-061 example targets;
4. comparator classification: exact bytes for file-format outputs, semantic event equality for API workflows, and pinned error-kind equality for failures;
5. report emission with SHA-256 hashes for inputs/outputs, row status, diffs, logs, and reproduction commands.

A missing Go source/revision, altered dataset hash, failed comparator, unclassified row, pending proof mapping, or invalid report blocks release. The bundle does not transfer benchmark timing; wall-clock comparisons remain FR-044's host-local Criterion gate.

### Direct and grouped usage examples

The ten direct examples are consumer-facing and separate from the broader test suite:

| Go example | Rust target | Observable scenario |
|---|---|---|
| `ExampleBucket_Put` | `examples/bucket_put.rs` | create bucket, put/replace, reopen/read |
| `ExampleBucket_Delete` | `examples/bucket_delete.rs` | put, delete, absent lookup |
| `ExampleBucket_ForEach` | `examples/bucket_for_each.rs` | ordered callback iteration |
| `ExampleCursor` | `examples/cursor.rs` | first/next ordered traversal |
| `ExampleCursor_reverse` | `examples/cursor_reverse.rs` | last/prev reverse traversal |
| `ExampleDB_Update` | `examples/db_update.rs` | managed write + commit |
| `ExampleDB_View` | `examples/db_view.rs` | managed read snapshot |
| `ExampleDB_Begin` | `examples/db_begin.rs` | explicit transaction commit/reopen |
| `ExampleTx_Rollback` | `examples/tx_rollback.rs` | explicit rollback discards state |
| `ExampleTx_CopyFile` | `examples/tx_copy_file.rs` | hot/cold safe copy workflow |

Existing `foundation.rs` remains a general onboarding sample but does not count toward the ten direct mappings. Four grouped companion examples cover every related cluster:

| Group | Rust target | Combined Go contracts |
|---|---|---|
| Bucket lifecycle | `examples/grouped_bucket_workflow.rs` | Put + Delete + ForEach |
| Cursor traversal | `examples/grouped_cursor_workflow.rs` | Cursor + Cursor reverse |
| DB transaction forms | `examples/grouped_db_transaction_workflow.rs` | DB Update + View + Begin |
| Transaction durability | `examples/grouped_tx_durability_workflow.rs` | Tx Rollback + CopyFile |

Each direct/grouped example:

- starts with a rustdoc header naming its bbolt revision, source entry/cluster, ledger id, and FR coverage;
- uses only `boltdb` public imports and no crate-private API;
- creates data under `tempfile::TempDir`, cleans up deterministically, and needs no environment variables, arguments, network, or pre-existing database;
- prints stable observable output and/or asserts committed state;
- is formatted/clippy-clean and free of `unsafe`;
- is executed by `scripts/run-examples.sh` and independently exercised by the verification bundle.

`tests/examples_contract.rs` validates the exact direct target set, grouped cluster coverage, ledger links, absence of `boltdb_rs`, and Cargo example inventory. CI runs `cargo run --example` for every direct/grouped target before release; failures block the same way as tests.

### LLM-assisted industrial verification

Provenance is a ledger field, not a substitute for evidence. Every materially LLM-assisted artifact records origin, model/tool identity and version, prompt/task digest or durable task reference, reviewer, review date, and evidence links. Its acceptance ladder is:

1. map to a contract/FR and Go reference behavior;
2. execute the owned Rust test/example/interop artifact;
3. compare against the ordered model, std `BTreeMap`, pinned Go oracle, or file-format fixture as applicable;
4. run invariant-specific proof/bounded/DST/recovery/unsafe-allowlist gates;
5. pass human review and signed/recorded ledger update;
6. regenerate or remove the artifact if provenance, source contract, or evidence becomes stale.

The formal stack remains complementary: TLA+/PlusCal for hidden-state action systems, Verus for supported deductive properties, Kani for bounded panic/UB/bounds checks, Shuttle/ffs for deterministic concurrency, proptest/fuzz for real-path sampled evidence, and Go fixtures for compatibility. No layer alone is called “Go-equivalent.”

### Delivery phases (for `$speckit-tasks`)

- **P21a — Identity migration**: add `[lib] name`, migrate supported surface, add Cargo identity/name audit.
- **P21b — Ledger schema/data**: create JSON schemas and ledger from parity rows; validate artifacts/comparators/provenance.
- **P21c — Verification datasets**: create deterministic datasets, fixture generator, comparator/report schemas, external runner.
- **P21d — Direct examples**: add ten public examples with one-to-one ledger metadata and example-contract test.
- **P21e — Grouped examples**: add four cluster workflows and run/trace them without replacing direct mappings.
- **P21f — Evidence closure**: run Go/Rust bundle smoke profile, attach latest passes, complete LLM provenance/human review, update docs and release gates.

Each phase passes format/lint/tests/docs first; release acceptance additionally requires the external bundle, direct/grouped example gates, formal/DST/property owners, the canonical Kani harness set (release fails when Kani is unavailable or mismatched), and performance budget in FR-044 order.

### Constitution post-design check

- **Simplicity**: one JSON ledger/manifest family, shell/Python runners, and examples add no engine abstraction or public trait.
- **API compatibility**: Cargo package remains `boltdb-rs`; library target naming is the planned public import surface and is tested before docs/examples migration.
- **File compatibility**: the bundle explicitly separates byte-level fixtures from semantic workflow comparisons and never changes the pinned format.
- **Architecture**: examples and verification data stay outside `src/`; no implementation logic moves into JSON.
- **Test-first**: schema/contract tests and example inventory precede artifact population; every acceptance criterion has an executable owner.
- **Rust quality**: no new runtime dependency is required for the ledger/bundle; examples remain unsafe-free and deterministic.
- **Documentation**: external bundle README and examples are user-visible; internal invariant detail stays in plan/data-model/contracts.

## Kani Formal Verification Architecture (2026-12-06, `$speckit-plan`)

### Decision boundary

FR-062 expands Kani from the single page-header sample to every Kani-eligible feature behavior. Kani remains a bounded local-property tool, not a replacement for Verus, TLA+, fuzz, Shuttle/ffs, or the pinned Go oracle. The normative rules are in [contracts/kani-coverage.md](contracts/kani-coverage.md); this section fixes the implementation plan.

### Kani feature inventory

| Feature | Harness path | Bounded obligation | Non-Kani ownership |
|---|---|---|---|
| `page_format` | `verify/formal/kani/page_format.rs` | header round-trip, flag/truncation rejection, leaf/branch element span bounds | I/O owned by integration tests |
| `meta_format` | `verify/formal/kani/meta_format.rs` | field encoding, checksum, truncation, dual-slot selection bounds | recovery also owned by TLA+ and recovery tests |
| `inode_format` | `verify/formal/kani/inode_format.rs` | inode payloads through `NodeData` encode/decode, offset/span arithmetic | durable I/O owned by file-format tests |
| `bucket_header` | `verify/formal/kani/bucket_header.rs` | `InBucket` 16-byte round-trip and short-buffer rejection | nested bucket behavior owned by integration/fuzz |
| `freelist_format` | `verify/formal/kani/freelist_format.rs` | Array/HashMap page codec bounds plus array-backend alloc/free/rollback assertions | full accounting state machine owned by unit, fuzz, and TLA+ |
| `node_arena` | `verify/formal/kani/node_arena.rs` | generation/ownership, stale-handle rejection, split-index arithmetic | structural repair owned by TLA+ and model/engine tests |
| `tx_state` | `verify/formal/kani/tx_state.rs` | mapped-page span arithmetic and signed `TxStats` difference | commit/rollback I/O, locks, and schedules owned by TLA+/DST/fuzz |

The manifest MAY add a Kani-eligible pure invariant only when the contract and FR-047 mapping are updated in the same slice. DB lifecycle, mapping/remap, file locking, cross-process behavior, commit I/O, cursor traversal, B+tree structural repair, and thread interleavings are explicitly non-Kani.

### Canonical layout and manifest

- Harnesses live only at `verify/formal/kani/<feature>.rs`; `verify/formal/src/` remains Verus-only and contains no `#[kani::proof]`.
- Each harness is mounted from `src/lib.rs` with `#[cfg(kani)] #[path = "../verify/formal/kani/<feature>.rs"]`.
- Each feature harness is the canonical sample; no `verify/formal/kani/samples/` tree is created.
- `verify/formal/kani/harnesses.json` records `feature`, `path`, `module`, `proofs`, `requirements`, `bounds`, and `owner` for every harness.
- `verify/formal/kani/kani.json` pins `kani = 0.68.0`, `cbmc = 6.11.0`, and `rust_toolchain = 1.95.0`.
- `tests/verification_contract.rs` parses the manifest, discovers `#[kani::proof]` names, rejects unregistered/duplicate/retired harnesses, and removes the hardcoded `count == 2` assertion.
- `verify/README.md`, `docs/project-layout.md`, and `docs/arch.md` are updated to describe the same layout and gate; `docs/arch.md` no longer presents Kani as a future optional replacement.

### Release gate

`scripts/verify.sh kani` MUST verify the pinned `cargo kani --version`, compare `cargo kani list --format json` bidirectionally with `harnesses.json`, and run the registered harnesses (all at once or with `--harness <name> --exact`). `scripts/run-integrated-verification.sh` MUST invoke this gate and fail when Kani is absent, mismatched, or the discovered/registered sets differ. A local developer may skip Kani with an explicit reason; the skip is not release evidence and MUST NOT appear as a passing ledger/report row.

### Delivery phases (for `$speckit-tasks`)

- **K1 — Contract and manifest**: write `contracts/kani-coverage.md`, `harnesses.json`, `kani.json`, and the contract-test discovery logic before adding harnesses.
- **K2 — Existing sample migration**: keep `page_format.rs`, add its manifest row, and update the `src/lib.rs` mount to the canonical module path.
- **K3 — Decoder and codec coverage**: extend `page_format` with element-span proofs; add `meta_format`, `inode_format`, and `bucket_header` harnesses with bounded proofs and FR mappings.
- **K4 — Freelist, arena, and transaction coverage**: add `freelist_format`, `node_arena`, and `tx_state` harnesses; record every non-Kani feature mapping.
- **K5 — Gate and documentation closure**: pin/check the toolchain, compare `cargo kani list --format json` bidirectionally with the manifest, make release Kani fail closed, wire the gate into the integrated runner, update `verify/README.md`/`docs/project-layout.md`/`docs/arch.md`, and run the full verification contract plus `cargo kani`.

### Constitution post-design check

- **Simplicity**: one manifest, one pin file, and one harness directory; no new runtime dependency and no second formal workspace.
- **Compatibility**: Kani changes test only; no public API or file-format behavior changes.
- **Architecture**: all harnesses are outside production source and mounted only under `cfg(kani)`; `verify/formal/src/` remains the Verus mirror tree.
- **Test-first**: manifest/contract tests land before coverage; each harness names its bounded property and FR.
- **Test integrity**: proof count is never used as coverage evidence; unregistered, duplicate, retired, or missing harnesses fail the contract.
- **Release evidence**: Kani fails closed in release/integrated verification; a local skip is explicitly non-release.
- **Documentation**: the contract, layout doc, architecture note, and verification contract all name the same canonical paths and gate.

## Engineering Review (2026-12-11)

**Target**: `spec.md`, `plan.md`, `tasks.md`, the conversion ledger, public API,
tests, CI, and verification evidence at HEAD `697761e`.
**Oracle**: etcd-io/bbolt v1.4.0 @ `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`.
**Method**: read-only trace of the public API, transaction/close paths, failure
paths, evidence pipeline, and CI against the pinned Go corpus and the
2026-12-11 specification analysis (AF-001..AF-021).

### Scope Challenge

Scope accepted as-is. The review narrowed the **claim**, not the engine: the
282-row corpus, file format, transaction model, and public API contracts are
unchanged. Eight normative decisions (D1–D8) were resolved and recorded in
`spec.md`; no feature was cut and no approved contract was weakened.

### Architecture review

1. [CRITICAL] (confidence: 9/10) `spec.md:198` — AF-001: the artifacts prove
   v1.4.0 standard-engine behavior but could be read as a 100% bbolt-main
   claim. Disposition: accepted; D1 records v1.4.0-only and adds
   `contracts/main-scope-gap-analysis.md`.
2. [CRITICAL] (confidence: 9/10) `src/db.rs:1094` — AF-003: `DB::close`
   releases the mapping/file without waiting for active transactions, while
   bbolt's `TestDB_Close_PendingTx_RW/RO` requires close to block. Disposition:
   accepted; FR-039 amended, parity rows 122–123 marked partial, T259 adds
   synchronization and read/write pending-close tests.
3. [INFORMATIONAL] (confidence: 9/10) `verify/evidence/manifest.json` — AF-004:
   package revision `e8221b1` is stale relative to HEAD `697761e`, and
   validation never compares revisions. Disposition: accepted; evidence
   regenerated at the checked-out revision and T267 adds fail-closed guards.
4. [INFORMATIONAL] (confidence: 8/10) `.github/workflows/ci.yml` — AF-005 and
   AF-014: Linux-only tests and no rustdoc warning gate despite the documented
   Linux/macOS/Windows target. Disposition: accepted; doc job and platform
   matrix added (T262, T269).
5. [INFORMATIONAL] (confidence: 8/10) `src/tx.rs:1671` — AF-011: rebalance
   counters are always zero. Disposition: accepted as a documented exclusion
   (D6), not a silent behavior difference; SC-015 amended and T273 pins it.

### Code quality review

1. [CRITICAL] (confidence: 9/10) `src/tx.rs:851` — AF-018: `tree.sequence += 1`
   panics in debug builds at `u64::MAX`; bbolt wraps. Disposition: accepted;
   `wrapping_add(1)` plus `next_sequence_wraps_at_u64_max_like_the_reference`.
2. [INFORMATIONAL] (confidence: 9/10) `src/bucket.rs:168` — AF-014: the
   "Current sequence value" doc comment is misplaced on `Bucket::tx`.
   Disposition: accepted; removed.
3. [INFORMATIONAL] (confidence: 8/10) `src/errors.rs` — AF-019:
   `ResizeFail`/`FreePagesNotLoaded` are never constructed. Disposition:
   deferred to T275 (dead public error surface).
4. [INFORMATIONAL] (confidence: 8/10) `src/tx.rs:1485` — AF-002: v1.4.0 also
   exposes `Bucket::move_bucket`, but FR-035 intentionally keeps one move
   surface. Disposition: accepted as an intentional omission (D2), recorded in
   FR-010/FR-035 and the API contract.
5. [INFORMATIONAL] (confidence: 8/10) `src/db.rs:403` — AF-015: `no_grow_sync`
   is exposed but untested, and commit-time meta-write/fsync failure has no
   injection seam. Disposition: partial; T263 adds the growth-path test, T260
   adds injection.

### Test review

```
CODE PATHS                                            USER FLOWS
[+] src/db.rs                                         [+] Open/update/view/close
  ├── [★★★ TESTED] open/validate/recover               ├── [★★★ TESTED] managed + manual tx
  ├── [★★★ TESTED] commit/rollback/drop                ├── [★★  TESTED] close idempotence
  └── [GAP]           close waits for active tx (T259) └── [GAP]        close with pending tx
[+] src/tx.rs                                         [+] Buckets/cursors
  ├── [★★★ TESTED] move_bucket identity/order          ├── [★★★ TESTED] nested + cursor
  ├── [★★★ TESTED] sequence wrap (new)                 ├── [★★  TESTED] no_grow_sync growth path (new)
  └── [GAP]           meta-write/fsync/ENOSPC inject    └── [GAP]        cross-process lock (T261)
[+] verify/evidence                                   [+] Release evidence
  ├── [★★★ TESTED] manifest/ledger/report hashes       ├── [GAP]        fuzz evidence JSON (T266)
  └── [★★★ TESTED] revision freshness (new)            └── [GAP]        platform matrix (T262)

COVERAGE: 11/17 paths tested (65%) | Code paths: 7/10 (70%) | User flows: 4/7 (57%)
QUALITY: ★★★:8 ★★:2 ★:0 | GAPS: 6
```

Findings: AF-003 (close), AF-005 (platform), AF-007 (failure injection),
AF-008 (capacity row), AF-012 (fuzz evidence), AF-015 (no_grow_sync), AF-016
(cross-process lock), AF-018 (sequence overflow), AF-021 (test robustness).
Dispositions: AF-008/AF-018 closed in this slice; AF-003/AF-007/AF-015/AF-016/
AF-012/AF-021 mapped to T259–T266/T276; AF-005 mapped to T262.

### Performance review

No new performance claims and no benchmark-driven change. The release baseline
(T249) is unchanged; fuzz/DST budgets are verification, not performance. The
review found no N+1, unbounded cache, or blocking-I/O regression in the changed
paths.

### Outside voice

Unavailable in this host: no external reviewer process was started. This is
missing outside coverage, not a clean review. The native record is the
2026-12-11 specification analysis plus this section.

### Decision ledger

| ID | Choice | Answer | Task |
|---|---|---|---|
| D1 | Compatibility target | v1.4.0 standard-engine only; no `main` claim | T270 |
| D2 | Bucket move surface | Keep `Tx::move_bucket` only; record the omission | T271 |
| D3 | Close contract | `DB::close` waits for active transactions | T259 |
| D4 | Deterministic frontier | Shuttle required; ffs deferred, not retained | T272 |
| D5 | Failure injection | Add ENOSPC/resize/meta/fsync injection | T260 |
| D6 | Statistics parity | Exclude rebalance counters from the 100% claim | T273 |
| D7 | Platform support | Add Linux/macOS/Windows CI matrix | T262 |
| D8 | Evidence and fuzz acceptance | Current-revision evidence + machine-readable fuzz gate | T266/T267 |

### Implementation Tasks

- [x] **T262** — CI platform matrix and rustdoc gate (`.github/workflows/ci.yml`).
- [x] **T263** — `no_grow_sync` growth-path durability test (`tests/options.rs`).
- [x] **T264** — sequence-overflow wrap and regression test (`src/tx.rs`, `tests/transaction.rs`).
- [x] **T265** — capacity/type-system evidence (`tests/api_contract.rs`).
- [x] **T267** — stale-revision guards (`tests/verification_contract.rs`, `scripts/validate-verification.py`).
- [x] **T268** — parity-matrix accounting, FR-010 citations, and reclassification (`docs/specs/001-bolt-foundation/parity-matrix.md`).
- [x] **T269** — rustdoc CI gate and Kani documentation sync.
- [x] **T270** — compatibility claim boundary and `main` gap analysis.
- [x] **T271** — formal `Bucket::move_bucket` omission.
- [x] **T272** — ffs frontier amendment.
- [x] **T273** — rebalance statistics exclusion and regression test.
- [ ] **T259** — pending-transaction close synchronization and tests.
- [ ] **T260** — ENOSPC/meta-write/fsync/resize failure injection.
- [ ] **T261** — true cross-process lock test.
- [ ] **T266** — machine-readable fuzz evidence emitter and release-gate dependency.
- [ ] **T274** — FR/SC traceability appendix.
- [ ] **T275** — dead public error surface cleanup.
- [ ] **T276** — test robustness (missing Go/fixtures, flag-effect, timing).

### Completion summary

- Scope Challenge: scope accepted as-is (claim narrowed, no feature cut).
- Reality rows: premise/already-done/surface/binding/numbers/deferred/pr-count
  checked against HEAD `697761e` and the pinned corpus.
- Architecture review: 5 issues found.
- Code quality review: 5 issues found.
- Test review: diagram produced, 6 gaps identified.
- Performance review: 0 issues found.
- Failure modes: 2 critical gaps flagged (close with pending transaction,
  commit-time I/O failure); both have executable tasks.
- Outside voice: unavailable (no external process started).
- Parallelization: 2 lanes (CI/evidence lane; engine-failure lane) sharing
  `src/db.rs`, so T259 and T260 are sequenced.
- Lake Score: N/A — decisions were directive-driven, not completeness-scored
  multiple-choice prompts.

## GSTACK REVIEW REPORT

| Review | Trigger | Why | Runs | Status | Findings |
|--------|---------|-----|------|--------|----------|
| CEO Review | `/plan-ceo-review` | Scope & strategy | 0 | — | — |
| Outside Review | none | Independent 2nd opinion | 0 | unavailable | no external process started |
| Eng Review | `/plan-eng-review` | Architecture & tests (required) | 3 | ISSUES OPEN | 16 issues + engine-map/TLA+/convergence gaps, 2 critical gaps |
| Design Review | `/plan-design-review` | UI/UX gaps | 0 | — | — |
| DX Review | `/plan-devex-review` | Developer experience gaps | 1 | ISSUES OPEN | average 7.1/10; 6 friction findings |

**OUTSIDE COVERAGE:** unavailable — no external reviewer process was started;
native review only, recorded as missing coverage rather than clean.

**VERDICT:** eng + DX reviews required — all findings are mapped to executable
tasks (T259–T294); the slice closes the claim/accounting/documentation/evidence
gaps and leaves the engine-failure, cross-process, TLA+, performance, DX, and
convergence work explicit.

NO UNRESOLVED DECISIONS
