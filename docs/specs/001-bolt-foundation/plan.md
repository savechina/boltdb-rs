# Implementation Plan: Bolt Foundation

**Branch**: `001-bolt-foundation` | **Date**: 2026-12-06 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `docs/specs/001-bolt-foundation/spec.md`

## Phase 52 recovery plan (2026-12-26)

Use pinned bbolt v1.4.0 transaction semantics. Keep the wire format, synchronized single writer and mapping snapshots. Bind views to handles, keep pins for borrowed data, and separate public termination from manager authority. Restore the existing spill snapshot before undoing staged frees. Avoid an extra full freelist copy on begin. Resolve nested deletion through cached child trees before falling back to disk. No second ownership ledger.

D18 snapshots the cap for a new group and takes ownership of a full group before unlocking. Avoid a second lock acquisition that can race with replacement. Exercise cap changes and concurrent senders.

D17 uses the existing inline codec at all named levels. Preserving a dedicated page for a small top-level leaf changes CopyFile bytes. Check the exact threshold, transitions back to pages and both readers before accepting this correction.

Red regressions precede code. Then extend BoltCommit and BoltBtree and check focused BoltRecovery, BoltNamespace and BoltBatch models sharing BoltCommon. Verify deliberately broken variants. Compare same-input observations via the Go oracle and Rust replay. Test release recovery offline. Profile only after correctness and safety checks. Refresh evidence separately on a clean committed tree per FR-069. Do not publish during verification.

## Summary

Complete the Bolt-compatible embedded key/value foundation by stabilizing a Rust-idiomatic public workflow contract, preserving the pinned etcd-io/bbolt file format and transaction behavior, proving ordered-tree correctness before implementation acceptance, and retaining the simplest architecture that satisfies persistence, recovery, concurrency, bucket, cursor, statistics, and copy workflows.

The implementation will expose an inherent public facade (`DB`, `Tx`, `Bucket`, `Cursor`, `Entry`, options, errors, and statistics), keep page/node/freelist internals private, use one private `SpillSink` spill boundary for future storage evolution, preserve the pinned v1.4.0 file layout, and gate every slice on behavior tests before correctness, recovery, compatibility, and documentation gates. Zero-copy reads are the default snapshot model; after correctness/safety gates, a release benchmark baseline and 5% regression budget are mandatory.

The 2026-12-06 completion design adds an industrial conversion-equivalence program: keep the Cargo package `boltdb-rs` while exposing the importable library target `boltdb`; provide a machine-readable Go/Rust conversion ledger and external verification bundle; require provenance and the same evidence ladder for LLM-assisted artifacts; and publish ten direct plus grouped runnable Rust workflows for every in-scope bbolt example.

The 2026-12-06 Kani design expands bounded formal coverage from the page-header sample to every Kani-eligible feature behavior. Harnesses live only at `verify/formal/kani/<feature>.rs`, are mounted into the production crate under `#[cfg(kani)]`, and are inventoried by `verify/formal/kani/harnesses.json`. `verify/formal/src/` remains Verus-only; there is no separate samples tree. The release/integrated gate pins Kani 0.68.0 with CBMC 6.11.0 and fails rather than skips when the toolchain is absent or mismatched; non-Kani I/O, mapping, locking, and concurrency behaviors remain owned by Verus, TLA+, fuzz, Shuttle, and integration tests (ffs is deferred per FR-055).

The 2026-12-14 remediation design answers the engineering review and cross-artifact audit findings ERF-001 to ERF-023 (section "Remediation Architecture" at the end of this file). It is decision-parametric: the common trunk (regression tests, one reference cursor, live-state bucket freeing, binary search, parity-free meta recovery, release-hook gating) is designed in full, and decisions ED2–ED10 are confirmed by the owner on 2026-12-14 (ED2–ED8 defaults; ED9 keep and actively wire `bytes`/`fnv`/non-derive `bytemuck` with zero `cargo-machete` ignores; ED10 Shape A common constants in `src/common/types.rs`). Phase 38 (`tasks.md` `T302`–`T337`) implements the remediation.

The 2026-12-15 documentation coverage design implements FR-063/SC-033 (section "Documentation-Comment Coverage Architecture" at the end of this file): every exported public API item and every production struct/field under `src/`, including `pub(crate)`/private structs and fields, receives rustdoc, enforced by a zero-dependency source audit script and fixture contract tests in CI alongside the existing independent rustdoc warning gate.

**2026-12-01 planning direction (user)**: reuse the sound parts of the current implementation rather than rewrite from zero; learn from established Rust port exemplars (redb, sled, heed) instead of transliterating Go; provide the external API exactly per `api-contract.md`; design internals Rust-natively (owned arenas, slice-based zero-copy views, iterators, RAII) rather than as a literal Go translation; achieve performance through design (locality, fewer allocations, small critical sections) within the correctness-first gate; and reuse open-source crates to eliminate hand-written `unsafe`. The concrete keep/repair/replace inventory is `api-contract.md §13`; the crate and design strategy is the "Reuse & Crate Strategy" section below.

## Technical Context

**Language/Version**: Rust 2024; MSRV 1.85 (library, verified by `cargo +1.85 check --lib --all-features`); current development toolchain Rust 1.95.0. The full test suite requires Rust >= 1.87 because the Shuttle dev-dependency uses `unsigned_is_multiple_of`; CI enforces the library MSRV separately.

**Primary Dependencies (updated 2026-12-14; ED9)**: retain `memmap2 0.9` as the sole mature writable-file mapping boundary under FR-045; keep safe little-endian field decoders for all durable wire codecs; retain `fs4` for locking, `parking_lot` for poison-free synchronization, `thiserror` for errors, `page_size`, `bitflags`, `bumpalo` for transaction byte-arena allocation, and `log` for internal diagnostics. Actively wire the three owner-retained verified crates: `fnv` (`fnv::FnvHasher` in `src/common/meta.rs::fnv1a64`), `bytes` (`common::types::{PageBuf, SharedBytes}` backing `OwnedPage` via `BytesMut::zeroed` and immutable `RawBucket::inline_page` via `Bytes`; committed reads remain zero-copy `&'tx [u8]`), and non-derive `bytemuck` (`bytemuck::fill_zeroes` for page/slot zeroing; drop `features = ["derive"]`; `Pod`/`Zeroable` derives and wire typed-casts remain prohibited by `scripts/check-allowlist.sh`). All declared production dependencies are actively used with zero `cargo-machete` ignores. `Arc<Mmap>` snapshot ownership requires no new dependency. `tempfile` + `cargo-nextest` remain test/dev tools.

**Storage**: Local, single-file, page-structured database using the pinned bbolt on-disk layout, memory-mapped reads, ordered writes, and atomic metadata commits.

**Testing**: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`, `scripts/check-doc-comments.sh` and `tests/documentation_contract.rs` for FR-063/SC-033, an FR-045 unsafe-allowlist audit, fixture/model/recovery/concurrency integration tests, allocation-counting no-copy tests, remap-independence/failure tests, all direct and grouped `cargo run --example` targets, conversion-ledger/external-bundle checks, provenance audits, the `verification_contract` manifest test and pinned Kani release gate (`scripts/verify.sh kani`), and Criterion release-baseline gates after correctness. Go 1.25.5 is available locally for generating fixtures from the pinned reference.

**Target Platform**: 64-bit little-endian Linux, macOS, and Windows hosts in this foundation. Big-endian and 32-bit targets are not compatibility-claimed.

**Project Type**: Rust library

**Performance Goals**: Correctness, recovery, compatibility, and memory-safety gates come first. Then record a host-local release baseline for point reads, range scans, writes, remap churn, and concurrent readers/writers; prove no per-record mapping-byte copies and no old-reader remap blocking; enforce a 5% regression budget on the representative suite.

**Constraints**: bbolt v1.4.0 compatibility; atomic/durable commits according to selected options; one writable transaction at a time; panic-free expected failures; transaction-bounded byte views; no network/distributed access. The complete pinned v1.4.0 library surface includes inspection, consistency check, strict mode, compaction, logging, `Tx::write_flag`, and `Options::open_file` (FR-066–FR-067); the reference CLI is an example binary and raw-page surgery is behind the opt-in `surgery` feature, with no shipped CLI or repair product and no claim for bbolt `main`-only APIs (FR-068). Kani covers only bounded local invariants; every Kani-eligible feature behavior has a manifest-registered harness, every non-Kani feature names another executable verification owner, Kani is required for release evidence but optional for ordinary consumers and local test loops.

**Scale/Scope**: Complete pinned bbolt v1.4.0 library surface including inspection, diagnostics, compaction, logging, write flag, and open hook, plus the 282-entry-point parity ports (reference CLI example, opt-in surgery feature, failpoint and power-loss tests); representative reference tests, cross-implementation fixtures, at least 10,000 randomized ordered-tree operations, 32 concurrent readers with one writer, and failure/recovery scenarios.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Initial check | Post-design check | Evidence |
|---|---|---|---|
| I. First-Principles Simplicity | PASS | PASS WITH JUSTIFIED INTERNAL SEAM | The design reuses the existing page/node/transaction architecture, uses concrete public structs except the two reference-mandated public `dyn` extension points (`Logger` and `OpenFileHook`; FR-034/CD-13 exception), adds no async or distributed mode, and defers tuning until measured. One private `SpillSink` seam is retained for the user-selected future-storage evolution boundary. |
| II. Library API Compatibility | PASS | PASS | `api-contract.md` is the normative v0 baseline and must be completed before functional slices; later changes require SemVer review. |
| III. bbolt File Format Compatibility | PASS | PASS | Compatibility is pinned to etcd-io/bbolt v1.4.0 commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`; `contracts/file-format.md` defines layout and fixtures. |
| IV. Architecture Quality | **FAIL (2026-12-02 audit)** | **PASS (this design)** | The shipped foundation used an ordered-map staging engine: `node` did not own in-memory tree changes and `cursor` did not traverse the tree (audit K1/K2). This plan restores the mandated architecture — a live page-oriented B+tree: `node` owns put/del/split/rebalance/deref, `cursor` owns page/node-stack traversal, `bucket` owns lazy materialization, with multi-level recursive spill. Locking/mapping/recovery/freelist/atomic-commit layers are retained. |
| V. Test-First and Compatibility Verification | PASS | PASS | Interface/sample, model, format, recovery, and concurrency tests precede implementation acceptance; no test may be weakened to match current behavior. FR-062 adds a manifest-first Kani contract: harness inventory and release gate are defined before coverage expands, and proof count is never used as coverage evidence. |
| VI. Rust Engineering Quality | PASS WITH MIGRATION | PASS WITH MIGRATION | Expected failures return errors; safe little-endian field decoding, `memmap2`, `fs4`, and `parking_lot` eliminate hand-written casting. The final gate is an unsafe allowlist audit with only documented mapping/arena findings; temporary unsafe boundaries remain private, documented, and tested. The only public panic/process-exit exception is the direct-call bbolt-parity `DefaultLogger::panic`/`panicf` (and `fatal`/`fatalf` exit), documented with `# Panics`/`# Process exit`, audited by `scripts/check-panic-allowlist.sh`, and permitted by the narrow Constitution VI v1.3.0 amendment; engine paths never call them. Performance follows correctness and uses a fixed baseline budget. |
| VII. Documentation and Interface Examples | PASS | PASS | `api-contract.md` and `quickstart.md` require runnable examples for major workflows; public items require rustdoc before merge. FR-063/SC-033 extend this to every production struct and field under `src/`, enforced by `scripts/check-doc-comments.sh` and fixture contract tests alongside the independent rustdoc warning gate. |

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
├── logger.rs               # Logger/DefaultLogger and log-facade dispatch
├── check.rs                # Consistency checker backing Tx::check
├── surgery.rs              # Opt-in raw-page repair/xray surface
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
├── bbolt.rs                           # Reference CLI example (library-only product)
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
│   ├── BoltCommon.tla      # Shared TLA+ definitions and state helpers
│   ├── BoltCommit.tla      # Commit-protocol TLA+ model
│   ├── BoltCommit.cfg      # Commit-model TLC configuration
│   ├── BoltBtree.tla       # Coupled B+tree TLA+ model
│   ├── BoltBtree.cfg       # B+tree-model TLC configuration
│   ├── outcomes.json       # Expected TLC outcomes for clean and defect runs
│   └── tla2tools.json      # Pinned TLC toolchain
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

Dependency status (ED9/T299, updated 2026-12-14): `once_cell` → `std::sync::OnceLock`; `memoffset` → `core::mem::offset_of!`; `fnv` backs the metadata checksum (`fnv::FnvHasher`), `bytes` backs `PageBuf`/`SharedBytes` page and inline storage, and non-derive `bytemuck` zeroes page/slot buffers; all are actively wired with zero `cargo-machete` ignores. `log` remains the default diagnostic facade. Final gates: unsafe allowlist audit, pinned `cargo machete`, and panic-source allowlist. Net: safe codecs and crate-owned unsafe confined to mapping/arena boundaries, same format output.

### Rust-native internal design (not Go transliteration)

- **Ownership**: transaction-scoped owned staging (ordered bucket-path map + append-only `byte_arena`, stable `PgId` identifiers); parent/child are map keys, never raw pointers or shared cells (FR-031, mechanism revised 2026-12-02). Public handles are `Arc` over lock-protected state → `Send + Sync` by construction, no `unsafe impl` (FR-032).
- **Zero-copy reads**: keys/values are `&'tx [u8]` slices into an immutable `Arc<Mmap>` mapping snapshot owned by the read transaction; writes materialize only touched paths and stage owned `Vec<u8>` pages for copy-on-write commit.
- **Traversal**: cursor stack is a `Vec` of borrowed page/node frames with owned indices; iteration uses checked `count()` guards (no `u32` underflow), single mutable borrow per step.
- **Value types**: stats are plain `i64` snapshot structs (`Clone+Copy`), not live atomics; options are a private-field builder; errors are one `thiserror` enum.
- **One private seam**: a single private `SpillSink` spill boundary for future storage evolution (FR-034); no public traits except the two reference-mandated `Logger` and `OpenFileHook` extension points (FR-034/CD-13 exception).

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
| Public extension / test substitution | public traits | **Drop** — no consumer; concrete suffices except the FR-034/CD-13 `Logger` and `OpenFileHook` extension points |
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
- **Deps**: std little-endian codec, memmap2/fs4/parking_lot/thiserror/page_size/bitflags, `fnv` metadata checksum, `bumpalo` byte arena, `bytes` page/inline storage, non-derive `bytemuck` zeroing, and `log` as the default diagnostics facade (ED9); `Pod`/`Zeroable` derives and typed wire casts remain prohibited.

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
Accepted scope: `Tx::move_bucket(child, source, destination)` is the only public move operation; remove `Bucket::move_bucket`. `None` source selects the transaction root, `None` destination promotes the child to the root, and both `None` addresses the same root and returns `SameBuckets`. Preserve reference error order: closed DB, read-only transaction, different DB, missing source bucket, incompatible source value, same destination namespace, existing destination bucket, incompatible destination value. (Historical 2026-12-01 decision; superseded 2026-12-17 by CD-10/T363: both `Tx::move_bucket` and `Bucket::move_bucket` are provided and share one implementation.)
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

*Historical snapshot; later phases added CI, docs, CHANGELOG/SECURITY, and tracked `docs/specs`, so the current-state claims below are superseded.*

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
- Historical review (2026-12-10, T248): 12 direct dependencies at audit time; `once_cell` and `bytes` were candidates to drop. Then-current state: 11 direct dependencies; `bytemuck`, `bytes`, and `fnv` were retained for manual code/future use, not active codec paths. Superseded by ED9 (2026-12-14): those crates are now actively wired with zero `cargo-machete` ignores (FR-045).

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

> **Historical gap snapshot (superseded by Phases 39–44):** The open gaps and exclusions listed below were closed by Phases 39–44; current status is 241 provided / 0 excluded (FR-065–FR-067) and 282 mapped / 0 excluded (FR-068).

The complete bbolt v1.4.0 engine feature → Rust port inventory is
[`contracts/engine-feature-map.md`](contracts/engine-feature-map.md). It maps
every lifecycle/option, transaction, bucket, cursor, statistics, error,
durable-format, concurrency, and recovery feature to its Rust surface, FR/SC,
executable evidence, and status (implemented / represented / excluded / gap).

Key conclusions:

- The standard engine surface is implemented and tested; the public API is a
  documented idiomatic adaptation, not a literal Go signature copy.
- Historical exclusion list at this checkpoint was cited by FR-010 (admin/diagnostic/CLI/page-level/repair/pluggable logging, plus the `Bucket::move_bucket` duplicate); Phases 42–44 closed these exclusions (241 provided / 0 excluded; 282 mapped / 0 excluded).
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
| Go bbolt migrator | evaluate → map API → open existing file → migrate calls → verify | both move forms provided (legacy `Bucket::move_bucket` omission superseded); `get` Option; `write_to` return; CLI example and opt-in surgery feature |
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

The formal stack remains complementary: TLA+/PlusCal for hidden-state action systems, Verus for supported deductive properties, Kani for bounded panic/UB/bounds checks, Shuttle for deterministic concurrency (ffs deferred per FR-055), proptest/fuzz for real-path sampled evidence, and Go fixtures for compatibility. No layer alone is called “Go-equivalent.”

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

FR-062 expands Kani from the single page-header sample to every Kani-eligible feature behavior. Kani remains a bounded local-property tool, not a replacement for Verus, TLA+, fuzz, Shuttle (ffs deferred per FR-055), or the pinned Go oracle. The normative rules are in [contracts/kani-coverage.md](contracts/kani-coverage.md); this section fixes the implementation plan.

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
   FR-010/FR-035 and the API contract. (Superseded 2026-12-17 by CD-10/T363:
   `Bucket::move_bucket` is provided and shares one implementation with
   `Tx::move_bucket`.)
5. [INFORMATIONAL] (confidence: 8/10) `src/db.rs:403` — AF-015: `no_grow_sync`
   is exposed but untested, and commit-time meta-write/fsync failure has no
   injection seam. Disposition: partial; T263 adds the growth-path test, T260
   adds injection.

### Test review

*Historical 2026-12-14 snapshot: the `[GAP]` items below were subsequently closed by their mapped tasks.*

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
| D2 | Bucket move surface | Historical: keep `Tx::move_bucket` only; superseded 2026-12-17 by CD-10/T363 (both `Tx::move_bucket` and `Bucket::move_bucket` provided) | T271 |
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
- [x] **T271** — formal `Bucket::move_bucket` omission (superseded 2026-12-17 by CD-10/T363: both move forms provided).
- [x] **T272** — ffs frontier amendment.
- [x] **T273** — rebalance statistics exclusion and regression test.
- [x] **T259** — pending-transaction close synchronization and tests.
- [x] **T260** — ENOSPC/meta-write/fsync/resize failure injection.
- [x] **T261** — true cross-process lock test.
- [x] **T266** — machine-readable fuzz evidence emitter and release-gate dependency.
- [x] **T274** — FR/SC traceability appendix.
- [x] **T275** — dead public error surface cleanup.
- [x] **T276** — test robustness (missing Go/fixtures, flag-effect, timing).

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

## Remediation Architecture: 2026-12-14 Engineering Review Findings (ERF-001–ERF-023) (2026-12-14, `$speckit-plan`)

**Status: confirmed design (ED2–ED10 recorded 2026-12-14).** The source is `spec.md §Engineering Review Findings (2026-12-14)`. The owner confirmed ED2–ED8 ("confirm defaults") and ED9–ED10 (Shape A for `src/common/types.rs`; keep and wire verified `bytes`, `fnv`, and non-derive `bytemuck`) on 2026-12-14 ("Decision record" below), so Closure Gate 7 of the spec is met. This section designs the common trunk plus each confirmed decision ED2–ED10; alternatives stay recorded for traceability and are not implemented.

**Oracle**: etcd-io/bbolt v1.4.0 @ `0d51685` (`node.go`, `cursor.go`, `bucket.go`, `tx.go`, `tx_check.go`). **Baseline**: commit `99b33dc`, default gate 379 of 380 (the failure is ERF-010). Every probe in the next table is red at that commit.

### Measured baseline (inputs of the regression tests)

| Probe | Workload | Result at `99b33dc` | Findings |
|---|---|---|---|
| R1 | `page_size(1024)`, 47-byte values. tx1: `k0000..k0059`. tx2: `get(k0059)`, delete `k0016..=k0020`. Reopen. | 53 of 55 records remain; `k0014` and `k0015` are unreachable. | ERF-001, ERF-004 |
| R2 | Same seed. tx2: `get(k0003)`, delete `k0016..=k0028`. | 45 of 47 after reopen (`k0014`, `k0015` lost); a new cursor in the same transaction sees 16 of 47. | ERF-002, ERF-004, ERF-006 |
| R3 | Same seed. tx2: `get(k0000)`, delete `k0012..=k0024`. | A cursor in the same transaction sees 12 of 47; 47 after reopen. | ERF-006 |
| R4 | 100 records. `seek(key + "9")` for 99 keys, read-only and writable. | 13 of 99 report "not found" (the reference reports only the one past the last key). | ERF-005 |
| R5 | tx1: 200 records of 70 bytes. tx2: prepend `a0000..a0499`. Reopen. | Root branch entry `a0465` points to page 0; the reference rejects the file; the bucket cannot be opened. | ERF-003 |
| R6 | Parent `p` with 60 records and child `p/c` with 30, committed. One transaction: delete `c`, then delete `p`. | `Error::Invalid` (the same pages are freed twice). | ERF-007 |
| R7 | Same seed. Move `p/c` to the root, then delete `p`. | `tx.bucket("c")` returns `None` inside the transaction; `Error::BucketNotFound`. | ERF-007 |
| R8 | Same seed. Move the persisted `p/c` to the root. | `tx.bucket("c")` returns `None`; commit fails with `Error::BucketNotFound`. | ERF-007 |
| R9 | Bucket `a` with 20 records and child `a/d`. Move `a` into `a/d`. | The move succeeds; after reopen `a` is gone; the reference check reports `page 4: unreachable unfreed`. | ERF-007 |
| R10 | Single-record edit in a file with N top-level buckets of 5,000 records. | `tx_stats.page_count = N + 3`; 4.0 ms at N = 5, 15.9 ms at N = 20. | ERF-017 |

### Root cause

Seven deviations from the reference model produce the release-blocking findings. Each maps to state, transition, boundary, and verification before any structure is added.

| # | Deviation | Where | Findings |
|---|---|---|---|
| V1 | Sibling position is read from `Node::children`, which is in first-access order and searched by identity. | `src/tx.rs:836-840`, `src/node.rs:316-321` | ERF-001 |
| V2 | `spilled` doubles as the dirty flag and only `put`, `del`, and `split` set it, so a leaf that was only read is never rewritten after another leaf is merged into it. | `src/node.rs:588-591`, gate at `675-677` | ERF-002 |
| V3 | A split publishes a separator with page id 0 before the page exists, then relies on a later overwrite and a de-duplication pass. | `src/node.rs:418, 452` | ERF-003 |
| V4 | Nodes removed by a merge, a removal, or a root collapse are released without returning their pages; the split minimum and the rebalance threshold differ from the reference. | `src/node.rs:188, 529, 598, 371, 509` | ERF-004, ERF-011 |
| V5 | Bucket delete and move free pages by walking the transaction-start snapshot instead of the transaction's live state, and a promoted bucket is not resolvable. | `src/tx.rs:491-509, 996-1122` | ERF-007 |
| V6 | The cursor has two implementations (node-backed and mapped); neither applies the reference boundary rules for seek at leaf end, an emptied leaf, or an exhausted boundary. | `src/cursor.rs:201-203, 296-297, 375-379, 586-614` | ERF-005, ERF-006, ERF-018 |
| V7 | Commit publishes metadata without a preceding data sync when the file does not grow; a reader pins its snapshot in a second, unsynchronized step. | `src/tx.rs:201-212, 1426`, `src/db.rs:813-834` | ERF-008, ERF-009 |

The gates stayed green because no randomized gate reaches a second leaf (ERF-014), checklist items were ticked without evidence (ERF-013), and the TLA+ model does not represent these transitions (ERF-012). The remediation closes all three verification gaps in the same phase; fixing only the engine would leave the next defect equally invisible.

### Common trunk (independent of ED2–ED8)

The trunk is serial: `src/node.rs`, `src/cursor.rs`, `src/tx.rs`, `src/bucket.rs`, and `src/db.rs` have one owner (`AGENTS.md` parallel-work rule).

**CT-1 — Regression tests first.** `tests/btree_rebalance.rs` (R1, R2, R5), `tests/bucket_namespace.rs` (R6–R9), and additions to `tests/cursor_contract.rs` (R3, R4). Each test asserts three outcomes: the view inside the transaction, the view after reopen, and — through the existing `go_check` helper — that the reference consistency check accepts the file. Every test is written and verified red locally against the unfixed code, then landed together with its fix in one green commit (matching `tasks.md` Phase 38 and `AGENTS.md`: no red test is committed alone) and must remain green after every later slice. The tests use only the public API.

**CT-2 — One cursor, ported from `cursor.go`.** Replace the two implementations with one algorithm over the existing `ElemRef` enum (`Node` for a writable transaction, `Mapped` for a read-only one) with four frame operations: `is_leaf`, `count`, `child(index)`, and `leaf(index)`. Port the reference rules exactly:

- `search` pushes one frame per level; a branch frame takes the first separator ≥ key, or the previous one when no separator equals the key; `nsearch` sets the leaf index to the lower bound.
- `Seek`: when the leaf index equals the count, continue with `next` (ERF-005).
- `First`: when the leaf is empty, continue with `next`. `Last`: while the leaf is empty and the stack has more than one frame, continue with `prev` (ERF-006, reference issues #450 and #733).
- `next` and `prev` skip emptied leaves by looping; an exhausted boundary keeps the cursor at the last or first record so the opposite direction resumes there.
- `delete` keeps the stack on the deleted slot; the following `next` returns the record that now occupies that slot (existing contract, `cursor_delete_preserves_position_for_next_and_prev`).
- No per-step allocation on the mapped path beyond the existing scratch stack.

**CT-3 — Binary search on committed pages (ERF-018, ERF-023).** `RawTx::mapped_find` and the mapped `seek` replace the linear scan with a lower-bound binary search over page elements (`leaf_element(i)` and `branch_element(i)` by index). Unit tests comparing binary search against a linear scan over synthetic ordered `MappedPage`s (empty, single element, key before first, between keys, past end) live inside `src/common/page.rs` (or `src/cursor.rs`) where `pub(crate)` `MappedPage` is accessible and runnable under Miri `--lib`; `tests/page_test.rs` holds public-API page-boundary regressions (replacing the legacy scratch stub).

**CT-4 — Bucket namespace from live state (ERF-007).** Replace the snapshot walk (`deleted_roots`, `free_old_tree` for deleted buckets) with one operation, "free this bucket's tree", modeled on the reference `forEachPageNode`: a materialized node contributes its old page once (page id ≠ 0); a page that is not materialized contributes itself, its overflow span, and its on-disk children; a nested-bucket leaf entry contributes its subtree (an inline nested bucket has no pages). Pages go to `pending[txid]` when the delete happens, which rollback already discards. Consequences: deleting a child then its parent frees each page once; moving a bucket then deleting its source frees only the source's live pages. Bucket existence and header resolution for the root level read the live top-level tree, so a persisted nested bucket promoted to the root is found in the same transaction and after commit. Moving a bucket into itself or one of its descendants is rejected before any change with the existing `Error::SameBuckets` (the reference accepts the move and loses the bucket; recorded as a deliberate safety deviation in `api-contract.md §13`). The alternative variant is `Error::IncompatibleValue`; the slice review confirms the choice, which adds no public surface either way.

**CT-5 — Parity notes measured against the reference (2026-12-14).** Cursor delete followed by `next`: with a page-backed leaf frame the reference visits the successor (`TestCursor_Delete` deletes 500 of 1,000 keys through `First`, `Delete`, `Next`); with a node-backed leaf frame it skips the successor (`Seek("b")`, `Delete`, `Next` returns `"d"` in a bucket created in the same transaction). The Rust rule in CT-2 is kept and recorded as a documented deviation in `contracts/engine-feature-map.md`; the differential protocol never compares that step.

### ED3 — engine fix shape (recommended: port the reference mechanics)

Applies to ERF-001 to ERF-004 and ERF-011. The cursor (CT-2) and bucket-namespace (CT-4) fixes are in the trunk and are required under either shape.

**Recommended — port.** The arena keeps its generational slot design (`NodeId`, stale-handle invalidation, no `unsafe`); its mechanics become the reference mechanics:

| Reference mechanic (`node.go`) | Arena today | Port |
|---|---|---|
| `node.key` is the parent's separator: the first inode key as read from the page, replaced by the first inode key after the page is written. | `key` and `parent_key` carry two conventions; rebalance picks one. | One `key` field with the reference invariant; `parent_key` is removed. A child materialized through a parent inode takes that inode's key as its `key`. |
| `childIndex(child)` is the first parent inode with key ≥ `child.key`; siblings come from parent inode order through `childAt`. | `children` is in first-access order and searched by identity. | Siblings come from parent `inodes` order. `children` is kept only for spill tracking and is sorted by key before spill, as the reference does. |
| `rebalance`: threshold `page_size × fill / 2` and more than `minKeys` entries; empty node: `parent.del(key)`, remove child, free, rebalance parent; merge with the key-adjacent sibling (`useNextSibling = childIndex == 0`), reparent materialized children, `left.inodes += right.inodes`, `parent.del(right.key)`, free right, rebalance parent; a root with one child collapses. | Threshold uses the default fill; the survivor is never marked for rewrite; removed nodes are released without their pages; the collapsed child's page leaks. | The reference rebalance, expressed as four arena operations: `merge_into(left, right)`, `remove_node(node)`, `collapse_root(root, source)` (materializing an untouched lone child via `NodeSource`), `split_node(node)`. Each marks its survivors for rewrite, calls `NodeSource::evict(pgid)` for removed/collapsed nodes so `RawBucket.nodes` never returns stale `NodeId`s (ERF-023), and returns the pages of removed nodes. |
| `spill`: children first, then `split` (no split at `MinKeysPerPage × 2` entries or below one page; threshold `page_size × fill`); each split node frees its old page, allocates, writes, and only then inserts its parent separator; a new root is spilled last. | Split inserts a page-0 placeholder separator; spill overwrites it and de-duplicates equal keys. | The reference order; no placeholder exists, so the de-duplication pass is deleted. |
| `free()` returns the node's old page when it is not zero. | `release()` drops the node. | Every removal path returns `Vec<PgId>`; the transaction passes them to `SpillSink::free`. |
| Split minimum `MinKeysPerPage × 2` for leaves and branches; at this 2026-12-14 snapshot `fill_percent` used `DEFAULT_FILL_PERCENT` because `Bucket.FillPercent` was excluded by `api-contract.md §10`. Since CD-10/FR-066a (Phase 42), the public per-bucket `Bucket::fill_percent`/`set_fill_percent` surface supplies this parameter. | Leaf minimum is 1 (a leaf splits above two entries); rebalance ignores `fill_percent`. | Reference constants from `src/common/types.rs` (ED10); one internal `fill_percent` parameter threads split and rebalance. |

Sibling and child resolution goes through one small seam, a `NodeSource` (`materialize(parent, pgid)` checking `arena.contains(id)` + `evict(pgid)`) implemented by the transaction (node cache, then mapping snapshot), so rebalance never sees an unmaterialized sibling or a stale cached `NodeId` and the arena stays independent of transaction state. `T310`–`T311` also update `verify/formal/kani/node_arena.rs` (`adopt_fields` → `collapse_root`) and `src/formal_pin.rs` so Kani and congruence pins stay green (ERF-023).

**Rewrite rule under the port.** The port keeps "a node is rewritten when it is dirty" instead of the reference rule "every node materialized in a writable transaction is rewritten". Reason: the commit driver materializes every page (ERF-017); the reference rule would rewrite the whole file on every commit until the ED8 slice lands. The deviation is safe only if structural changes mark their survivors inside the arena — the four operations above are the only code that may do so, and a mechanic test asserts after each operation that every surviving node is dirty. When ED8 replaces the driver, switching to the reference rule is optional, not required.

**Mechanic tests (arena only, no file):** out-of-order materialization (last leaf first) then an underflow merges the key-adjacent pair; a read-only survivor is rewritten and contains the union; a removed node's page id is returned once; a root collapse returns the child's page; after any split every parent inode has a non-zero page id and equals its child's first key; a leaf with four entries does not split and one with five can; the rebalance threshold follows the fill percent.

**Acceptance:** R1, R2, R5 pass with the reference consistency check; the page-graph checker (ED6) reports no page 0 reference, no leaked page, and no double reference on every file produced by the small-page regimes.

**Alternative — minimal arena patch.** Keep the placeholder scheme and the dual key convention; sort `children` by key after every mutation, set a dirty flag on the merge survivor, collect page ids in `release`, and drop page-0 entries when a parent is written. It is smaller (one slice, no seam), but: the write-time filter turns any future unreplaced placeholder into a silently lost subtree; `children` order must be maintained at each of its mutation sites instead of being derived from `inodes`; the separator convention that caused ERF-001 and ERF-003 stays; ERF-011 stays open; and the result cannot be compared mechanic by mechanic with the reference. Not recommended.

### ED4 — durability and reader pin (recommended: full parity)

**ERF-008, ERF-019, ERF-020 (trunk + ED4).** Reference order (`tx.Commit`): data pages, including the freelist page, are written; `fdatasync`; the file may grow (growth sync routed through `sync_file()` with `Ordering::Acquire`); the metadata page is written; `fdatasync`; `datasz` advances and the mapping swaps only after `write_meta` succeeds (never before, closing `src/db.rs:805,819`). The port adds one data sync after the last data or freelist page write and before `publish_meta_with_mapping`, skipped only when `no_sync` is set (`NoGrowSync` affects the grow sync only, as in the reference). At open (`ERF-020`), `RawDB` decodes and caches both physical disk meta slots plus `active_meta_slot`, and `write_meta` always targets the non-active physical slot so a parity-free recovered file (e.g., odd `txid` in slot 0) never overwrites or zeroes the sole valid meta copy on commit or failure. `BOLTDB_TEST_MAPPING_FAILURE` (`ERF-019`, `src/db.rs:375-378,505-506`) is gated under `#[cfg(any(test, debug_assertions))]` alongside `BOLTDB_TEST_IO_FAILURE` and pinned in `tests/verification_contract.rs`. Tests: a test-only event trace in `src/db.rs` records `(write offset, sync)` in order (`tests/commit_order.rs`), `failed_meta_write_leaves_datasz_unchanged` in `src/db.rs`, and `parity_free_meta_recovery_does_not_overwrite_sole_valid_slot` in `tests/recovery.rs`. `docs/arch.md §4` and `contracts/btree-engine.md` state the same order.

**ERF-009 (default only).** A read transaction takes its snapshot and registers its pin as one step: `RawDB` exposes a begin-read boundary that holds the mapping read lock across "clone snapshot, read meta, `add_readonly_txid`", and unpins under the same discipline on failure. No new lock is needed for the writer's `release_pending_pages`: metadata publication precedes the writer-lock handoff, so a reader that starts after publication sees the new generation and a reader that started before it is already pinned. This argument is written as an invariant comment and proven by a Shuttle schedule in `tests/deterministic_simulation.rs` (reader begin interleaved with writer commit and the next writer's pending release, thousands of schedules, every reader view intact).

**Alternative — data sync only.** ERF-009 is recorded as a known issue in `contracts/main-scope-gap-analysis.md`. Not recommended: it is a snapshot-isolation violation (FR-007) with torn reads on reallocated pages.

### ED2 — harness structure (recommended: extend the existing harness)

One oracle (`tests/go/interop`), one replay driver, one entry script (`scripts/run-integrated-verification.sh`). New files live inside the existing tree; nothing is duplicated. This closes ERF-015: the differential run today compares end-state snapshots of single-operation transactions, skips cursor stops, rollback, multi-operation transactions, and bucket moves, and never runs the reference consistency check on the Rust file.

**Replay protocol v2** (`tests/common/replay.rs`, shared by the differential test, the model-driven randomized tests, and the fuzz target):

- Header: `{ page_size, value_size, seed }`. Operations, one JSON object per line: `begin_write`, `commit`, `rollback`, `create_bucket`, `create_bucket_if_not_exists`, `delete_bucket`, `move_bucket`, `put`, `delete`, `get`, `seek`, `first`, `last`, `next`, `prev`, `cursor_delete`, `for_each`, `next_sequence`. Existing single-op kinds (`tests/interop.rs` `DiffOp`) are the subset without transaction boundaries.
- Step record: `{ step, kind, outcome }` where `outcome` is `ok` with `key`/`value`/`view` (hex) or `error` with the Rust variant name. Errors are compared by class through the inverse of `api-contract.md §8` (`classify_go_error`).
- After each commit: a full logical snapshot (existing `snapshotRoot` shape). The reference consistency check runs after every commit in the extended run and once at the end in the default run.
- Excluded from step comparison, by name: cursor `delete` followed by `next` (CT-5) and move-into-descendant (CT-4).

**Reference side.** `tests/go/interop/main.go` gains a `replay` mode that reads the operation log, opens with the header's page size, and prints one step or snapshot record per line. Existing modes stay. The test helper rebuilds the binary as today.

**Reduction and corpus.** On the first mismatch the Rust driver minimizes the operation list (delta debugging over operation boundaries while the mismatch persists) and writes `tests/corpus/differential/<id>.json`. `tests/differential_corpus.rs` replays every corpus file against the model and, when Go is available, against the reference. A corpus file is permanent.

**Alternative — a new `tests-compat/` workspace.** Rejected by default: it would carry a second oracle program, a second replay driver, and a second entry script (Constitution I: one source of truth).

### ED5 — TLA+ rework (recommended: two coupled models sharing one include)

`Bolt.tla`/`Bolt.cfg` are replaced by three modules and two models:

- `verify/specs/BoltCommon.tla` — shared definitions: key order, the generation record, the page set, `pending`/`free` rules, and `Release`.
- `verify/specs/BoltCommit.tla` + `BoltCommit.cfg` — the commit protocol: the metadata slot alternates (`txid % 2` / non-active physical slot); at least three transactions and two readers; retains all `FR-049`/`B5` actions (`BeginRead`, `EndRead`, `CommitSuccess`, `CommitFailure` before/after metadata sync, `CommitResizeFailure`, `DataSyncLost` when data sync did not precede meta write, `Rollback`, `Remap`, `BatchQueue`, `BatchCommit`, `BatchRetry`, `ReleasePending`, `UseHandle`, `CloseDB`, `ReopenDB`) and invariants (`MetaNeverAheadOfData`, `PinWithSnapshot`, `SelectionHighestValid`, `NoReuseOfPinned`, `FixedLockOrder`, `CloseRequiresIdle`, `HandlePinned`, `ClosedHandlesDisabled`). `RepairTree` and the one-key redistribution are removed (ERF-012, ERF-023).
- `verify/specs/BoltBtree.tla` + `BoltBtree.cfg` — `EXTENDS BoltCommon` and the commit state: nodes with level, ordered keys, parent, page, and dirty flag; actions `PutKey`, `DeleteKey`, `SplitNode`, `MergeNodes` (the key-adjacent pair; survivor is the union; the removed page goes to `pending`), `RemoveEmptyNode`, `CollapseRoot`, `SpillNode` (a dirty node gets a new page, its old page goes to `pending`), `PublishTree` (root page set becomes the generation's root; pages unreachable from it are exactly the freed ones). Removing `Bolt.tla`/`Bolt.cfg` in `T324` updates `tests/verification_contract.rs`, `verify/evidence/formal-coverage-ledger.json`, and `tests/hidden_state_inventory.rs` in the same slice (ERF-023).

Invariants are named one per hidden-state row, for example `OrderedLeaves`, `SeparatorIsFirstChild`, `ReachableEqualsStaged`, `NoPageZeroReference`, `LiveFreeDisjoint`, `FreedExactlyOnce`, `MergedPairAdjacent`, `MetaNeverAheadOfData`, `PinWithSnapshot`.

**Non-vacuity by construction.** Each model takes a `CONSTANT Defects` (a subset of `{SiblingByAccessOrder, SurvivorNotRewritten, PlaceholderSeparator, PagesDroppedOnRemove, FreeFromStaleSnapshot, NoDataSync, PinAfterSnapshot}`). A defective action variant is enabled only when its defect is selected. The gate runs every model twice per defect: with the defect enabled TLC must report a violation of the named invariant, and with no defect it must find none. The outcome matrix is declared in `verify/specs/outcomes.json` and asserted by `scripts/verify.sh tla`; `tests/formal_coverage_contract.rs` asserts that ERF-001 to ERF-009 each have a row. Bounds: at most 6 keys, 12 pages, two levels, `MaxTxid = 3`, two readers, and a stated budget of 10 minutes and 50 million states per run on the CI runner; keys drop to 5 if the budget is exceeded.

**Alternative — one model extended in place.** Rejected by default: the commit model already has about twenty variables; adding node state makes the state space and the module unreadable, and the tree model needs different bounds.

### ED6 — AI-code gates (recommended: all four)

1. **Small-page regimes (ERF-014).** `tests/common/regime.rs` defines three shapes with fixed parameters: *merge* (1 KiB pages, 48-byte values, 60–240 keys, range deletes and re-inserts), *deep* (1 KiB pages, 200-byte values, 120–600 keys, depth ≥ 3 and branch splits), *prepend* (R5 shape). Every regime ends with reopen and asserts that it was effective: durable `BucketStats.depth ≥ 2` and `leaf_page_n ≥ 3` at the checkpoint, so the gate cannot silently fall back to one leaf. Consumers: `tests/btree_model.rs` (10,000 operations at the merge regime), `tests/property_verification.rs` (64–256 operations per case, transactions grouped by the protocol, default `PROPERTY_CASES = 48`, integrated `1024`), and the fuzz targets (structured corpus per regime). A revert of any ERF-001 to ERF-007 fix must fail at least one of them (checked once by the slice, then by mutation testing).
2. **Page-graph invariant checker.** `tests/common/page_graph.rs` decodes the file image independently from `contracts/file-format.md` (little-endian layout, no engine code) and checks, from the selected metadata: no page-0 or out-of-range reference; no page referenced twice; reachable pages and free pages are disjoint; every unreachable page below the high-water mark is free (skipped for the no-freelist-sync sentinel); keys strictly increase within a node; each separator equals its child's first key; child ranges are ordered and disjoint. Its core is a pure function over a byte image with its own corrupt-image tests, so it runs under Miri.
3. **Miri scope & CI/Kani guard hardening (ERF-016, ERF-021).** The nightly `miri` job drops global `-Zmiri-disable-isolation` for pure `--lib` tests, adds `node::engine_tests`, `freelist::tests`, `common::page::tests` (including `T305` mapped binary-search unit tests), and filters `tests/page_graph.rs` to pure unit tests (`pure_`) separate from its file-I/O fixture sweep. I/O-backed cursor and transaction tests stay outside Miri and are named as such in the job. In the same CI lane (`T337`), `.github/workflows/ci.yml` updates `push: branches: [master]`, adds `scripts/check-allowlist.sh` to the `lint` job, reorders `release-gate` so integrated/fuzz verification runs before finalizing report hashes with `--require-fuzz`, and raises `verify/formal/kani/node_arena.rs::split_index_is_bounded` from `count <= 4` to `count <= 5` so Kani verifies the split threshold branch.
4. **Mutation testing.** `cargo-mutants` runs on a schedule (weekly, and on demand) over `src/node.rs`, `src/cursor.rs`, and `src/freelist.rs` with `cargo nextest run`. Budget, recorded in the workflow and in the job summary: at least 90 % of mutants caught in the rebalance, split, spill, seek, next, and prev functions and at least 85 % overall; a timeout counts as caught; the first run establishes the baseline and the budget is enforced from the second run on. `cargo-mutants` is a CI tool, not a crate dependency.

**Alternative — regimes and checker only.** Cheaper per week; leaves ERF-016 open and keeps no measure of assertion strength.

### ED7 — checklist remediation (recommended: correct and enforce)

1. Un-tick the 17 contradicted items (`checklists/btree-engine.md` CHK013, CHK016, CHK020–CHK022, CHK026–CHK028, CHK034, CHK036; `checklists/foundation-quality.md` CHK014, CHK017, CHK018, CHK027; `checklists/api.md` CHK027, CHK029, CHK032) with the note `→ ERF-nnn; evidence required: <named test>`. Each is ticked again only when the named test exists and passes.
2. Rewrite the two copied evidence rows in `checklists/api.md` (lines 99–100) with the evidence that actually exists.
3. Make citations resolvable. `tests/hidden_state_inventory.rs` parses every "owning verification artifact" cell and rejects an identifier that does not exist: a TLA+ conjunct must match a definition in a `verify/specs/*.tla` module, a test must match a `fn` in `tests/` or `src/`, a Kani harness must appear in `verify/formal/kani/harnesses.json`. The three stale citations (`MetaParity`, `CurIsMax`, `NodeArena::adopt`) are replaced by real names.

**Alternative — copied rows and stale citations only.** Leaves 17 ticked claims that the implementation contradicts.

### ED8 — commit cost (recommended: defer one slice)

**Now (with ED6):** R10 becomes `tests/commit_cost.rs`, which records the baseline in `verify/evidence/perf-baseline/commit-touch.json` (page writes and materialized nodes for a single-record edit at N = 5 and N = 20) without asserting a limit, and asserts only the correctness bound that holds today.

**Fix (this slice, or inside the ED3 follow-up when the alternative is chosen):** the commit driver becomes the reference bucket recursion — `rebalance` visits the bucket's materialized nodes and its opened child buckets; `spill` spills opened children first (inline conversion, then the child's root), writes the header through a cursor seek on the parent's live tree, then spills the bucket's own root; `commit` is `root.rebalance()` then `root.spill()`. `bucket_snapshot` and the per-bucket full walk are deleted. Acceptance: for a single-record edit, `tx_stats.page_count` is independent of N (at most the edited path, the top-level path, and the freelist page), the page ids of untouched bucket roots are unchanged in the page graph, and R10's wall time at N = 20 no longer exceeds N = 5 by more than 20 % on the same host. Runs after the correctness gates.

**Alternative — with ED3.** Lands the driver in the same slice as the node mechanics; larger blast radius, and the reference rewrite rule becomes available at the same time.

### ERF-010 and closure

### ED9 & ED10 — Verified-crate dependencies, Shape A common constants, and Rust hygiene (ERF-022)

1. **Shape A common constants (`ED10`, `T335`)**: Define all cross-module format and engine constants once in `src/common/types.rs` (`MAGIC`, `VERSION`, `MAX_KEY_SIZE`, `MAX_VALUE_SIZE`, `MIN_KEYS_PER_PAGE`, `DEFAULT_FILL_PERCENT`, `MIN_FILL_PERCENT`, `MAX_FILL_PERCENT`, `REBALANCE_THRESHOLD_DIVISOR`, `PAGE_HEADER_SIZE`, `BRANCH_PAGE_ELEMENT_SIZE`, `LEAF_PAGE_ELEMENT_SIZE`, `BUCKET_HEADER_SIZE`, `META_PAGE_SIZE`, `META_SLOT_COUNT`, `PGID_SIZE`, `PAGE_COUNT_SENTINEL`, `BUCKET_LEAF_FLAG`, `PGID_NO_FREELIST`, `FIRST_DATA_PGID`, `INITIAL_*`, `INLINE_BUCKET_THRESHOLD_DIVISOR`, `MAX_MMAP_STEP`, `DEFAULT_MAX_BATCH_*`, `DEFAULT_ALLOC_SIZE`, `FLOCK_RETRY_INTERVAL`, `LINUX_MAP_POPULATE`), re-exporting public `MAX_KEY_SIZE`/`MAX_VALUE_SIZE` via `src/bucket.rs` and `src/lib.rs`. Codec-private wire field offsets (`*_OFFSET`) stay encapsulated in `src/common/{page,meta,bucket}.rs` and compile-time pinned to `types.rs`. Remove the 7 residual layout magic literals, share `meta_error_rank` (`src/common/meta.rs`) and `checked_page_offset` (`src/common/page.rs`), and replace brittle `include_str!` checks in `tests/format_constants.rs` with compiled value/layout assertions.
2. **Verified-crate wiring & Rust hygiene (`ED9`, `T336`)**: Keep `bytes`, `fnv`, and non-derive `bytemuck` (drop `features = ["derive"]` in `Cargo.toml`) and wire them actively: `common::types::{PageBuf = bytes::BytesMut, SharedBytes = bytes::Bytes}` backing `OwnedPage` (`BytesMut::zeroed`) and `RawBucket::inline_page` (`Option<SharedBytes>`); `fnv::FnvHasher` backing `common::meta::fnv1a64` (zero-alloc, eliminates the manual `bytes[index]` loop); and `bytemuck::fill_zeroes` for page/slot zeroing, yielding zero `[package.metadata.cargo-machete]` ignores. Committed reads remain zero-copy `&'tx [u8]`; durable wire codecs stay safe little-endian; `scripts/check-allowlist.sh` continues prohibiting `Pod`/`Zeroable` derives, `zerocopy::`, and wire casts (`bytemuck::cast*`/`from_bytes*`/`pod_read_unaligned`). Simultaneously remove crate-wide `#![allow(clippy::mut_from_ref, ...)]` and legacy `extern crate` in `src/lib.rs`, move `#![cfg_attr(not(test), deny(...))]` out of the crate doc example fence, remove blanket `#![allow(dead_code)]` in `src/node.rs`, drop non-FFI `#[repr(C)]` from `Inode` and `BucketStats`, narrow `src/os.rs::MAX_MAP_SIZE` to `pub(crate)`, and replace unchecked `index as u32` / `pgid * ps` casts.

### ERF-010 and closure

The evidence bundle is regenerated at the checked-out revision only after ERF-001 to ERF-009 and ERF-019 to ERF-023 are fixed and the ED6 regimes are in place. Until then the default gate stays red on `verification_evidence_is_not_stale_for_the_checked_out_revision`, by decision. The closure slice updates `parity-matrix.md`, `contracts/engine-feature-map.md`, `hidden-state-inventory.md`, the deviation lists, and the spec's "Remediation status".

### Delivery phases (for `$speckit-tasks`)

Decision-dependent slices are marked with the decision they wait for. `$speckit-tasks` emits a marked slice only as a gated task: its first step is to obtain and record the owner's answer, and no design-dependent work starts while the decision is pending (`tasks.md` Phase 38 "Decision gates").

| Slice | Lane | Depends on | Scope |
|---|---|---|---|
| 38.0 | Harness | — | Page-graph checker and its corrupt-image tests (ED6 item 2); `go_check` after every commit in the new suites |
| 38.0b | Engine | — | Release-hook gating & parity-free meta recovery (`T334`), Shape A common constants (`T335`), verified-crate wiring & Rust hygiene (`T336`) |
| 38.1 | Engine | 38.0, ED3 | Node mechanics port (ERF-001–004, ERF-011, ERF-023) with mechanic tests, `NodeSource::evict`, Kani/`formal_pin` sync, and R1, R2, R5 |
| 38.2 | Engine | 38.1 | Cursor port (ERF-005, ERF-006, ERF-018) with R3, R4, unit binary-search tests in `src/common/page.rs`, and the boundary matrix |
| 38.3 | Engine | 38.2 | Bucket namespace from live state (ERF-007) with R6–R9 |
| 38.4 | Engine | 38.3, ED4 | Data sync before metadata (ERF-008), post-meta `datasz` & growth sync (ERF-020), snapshot+pin atomic (ERF-009); ordering trace and Shuttle schedule; `arch.md` |
| 38.5 | Harness | 38.0, ED2 | Replay protocol v2, reference `replay` mode, differential v2, reduction, corpus (ERF-015) |
| 38.6 | Harness | 38.0, ED6 | Small-page regimes in the model, property, and fuzz gates |
| 38.7 | Formal | ED5 | `BoltCommon`, `BoltCommit` (retaining `FR-049`/`B5`), `BoltBtree`, `outcomes.json`, gate script, contract/ledger sync |
| 38.8 | Formal | ED7, 38.1–38.4 names | Checklist un-tick and re-tick rules, copied rows, citation enforcement |
| 38.9 | Gates | 38.6, ED6 | Miri isolation split & scope (`T328`), scheduled mutation run (`T329`), CI & Kani guard hardening (`T337`) |
| 38.10 | Engine | ED8 | Commit cost baseline (with 38.6) and driver fix (after the correctness gates, or inside 38.1's follow-up) |
| 38.11 | Closure | 38.1–38.10 | Evidence regeneration (ERF-010), parity and feature-map updates, spec and plan closure |

Write sets: Engine = `src/node.rs`, `src/cursor.rs`, `src/tx.rs`, `src/bucket.rs`, `src/db.rs`, `src/testing.rs`, and the engine test files. Harness = `tests/common/*`, `tests/interop.rs`, new `tests/*_replay*.rs` and `tests/corpus/`, `tests/go/`, `fuzz/`, `scripts/`. Formal = `verify/specs/*`, `checklists/*`, `hidden-state-inventory.md`, `tests/hidden_state_inventory.rs`, `tests/verification_contract.rs`, `tests/formal_coverage_contract.rs`. The three lanes run in parallel; 38.0 precedes 38.1; 38.9 and 38.11 run last. Every slice closes with `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo nextest run`, the Go interop subset, and rustdoc where public text changes.

### Structure additions (ED2 default)

| Path | Purpose | Slice |
|---|---|---|
| `tests/common/replay.rs` | Replay protocol v2 types, generator, reducer, error classes | 38.5 |
| `tests/common/regime.rs` | Small-page regime parameters and effectiveness assertions | 38.6 |
| `tests/common/page_graph.rs` | Independent page-graph invariant checker | 38.0 |
| `tests/btree_rebalance.rs`, `tests/bucket_namespace.rs`, `tests/commit_cost.rs`, `tests/differential_replay.rs`, `tests/differential_corpus.rs`, `tests/commit_order.rs` | Regression and gate suites named above | 38.1–38.6, 38.10 |
| `tests/corpus/differential/*.json` | Minimized failing sequences | 38.5 |
| `tests/go/interop/main.go` (`replay` mode) | Reference replay | 38.5 |
| `verify/specs/BoltCommon.tla`, `BoltCommit.tla`/`.cfg`, `BoltBtree.tla`/`.cfg`, `outcomes.json` | Replaces `Bolt.tla`/`Bolt.cfg` | 38.7 |
| `.github/workflows/ci.yml` (Miri and mutation jobs) | Gate wiring | 38.9 |
| `verify/evidence/perf-baseline/commit-touch.json` | ERF-017 baseline | 38.10 |

No new crate dependency, no new public type, function, or error variant.

### Constitution post-design check

| Principle | Result | Evidence |
|---|---|---|
| I. First-Principles Simplicity | PASS | Every new file is a verification artifact (checker, protocol, model); the port deletes `parent_key`, `deleted_roots`, the snapshot free walk, the placeholder de-duplication pass, and one of the two cursor implementations. |
| II. Library API Compatibility | PASS | No public change. `Error::SameBuckets` is reused for the move rejection. |
| III. bbolt File Format Compatibility | PASS | No layout change. Every engine slice proves the written file with the reference consistency check and the independent page-graph checker. |
| IV. Architecture Quality | PASS | Restores the reference split, merge, rebalance, spill, cursor, bucket-free, and commit order inside the existing module ownership. |
| V. Test-First and Compatibility Verification | PASS | CT-1 precedes every fix; each regression is red before and green after; the reference is the oracle. |
| VI. Rust Engineering Quality | PASS | No new `unsafe`; no new panic path; the arena seam replaces caller-side flag discipline. |
| VII. Documentation and Interface Examples | PASS | `arch.md §4`, `contracts/btree-engine.md`, `contracts/engine-feature-map.md`, and `verify/specs/README.md` change in the same slices. |

### Decision record

The owner answered "confirm defaults" on 2026-12-14. Each row records the confirmed default; the alternative remains in this section for traceability and is not implemented.

| Decision | Status | Owner answer | Date |
|---|---|---|---|
| ED2 — harness structure | confirmed | Extend the existing harness (`tests/go/interop`, `tests/interop.rs`, `fuzz/`, `scripts/run-integrated-verification.sh`); no `tests-compat/` tree | 2026-12-14 |
| ED3 — engine fix shape | confirmed | Port the reference mechanics into the arena (sibling by parent key order, merge survivor rewritten, page ids returned on release, separators only after the page exists, reference thresholds); cursor and bucket-namespace fixes included | 2026-12-14 |
| ED4 — durability and reader pin | confirmed | Full parity: data sync before the metadata page, pin registered with the snapshot under one lock, ordering test and deterministic schedule, corrected architecture documentation | 2026-12-14 |
| ED5 — TLA+ rework | confirmed | Two coupled models (`BoltCommit`, `BoltBtree`) sharing `BoltCommon.tla` | 2026-12-14 |
| ED6 — AI-code gates | confirmed | All four: small-page regimes, page-graph checker, wider Miri scope, scheduled mutation testing with a stated budget | 2026-12-14 |
| ED7 — checklist remediation | confirmed | Un-tick the contradicted items with a note per finding, rewrite copied rows, make cited invariant and test names checked | 2026-12-14 |
| ED8 — commit cost | confirmed | Defer one slice: record the baseline now and fix after the correctness gates are green | 2026-12-14 |
| ED9 — verified-crate dependencies | confirmed | Keep `bytes`, `fnv`, and non-derive `bytemuck`; actively wire `PageBuf`/`SharedBytes`, `FnvHasher`, and `bytemuck::fill_zeroes` with zero `cargo-machete` ignores; keep `Pod`/`Zeroable` derives and wire casts prohibited | 2026-12-14 |
| ED10 — common constants layout | confirmed | Shape A: centralize cross-module constants in `src/common/types.rs` (`MAX_KEY_SIZE`/`MAX_VALUE_SIZE` re-exported via `bucket`/`lib`), keep codec-private wire byte offsets in `common/{page,meta,bucket}.rs` compile-time pinned to `types.rs` | 2026-12-14 |

Phase 38 closure (`T333`): all ERF-001–ERF-023 tasks are complete, the spec
closure gates are ticked with evidence, the regenerated evidence bundle names
the checked-out revision, and the default/integrated gates are green.

## Engineering Review (2026-12-15) — post-Phase-38 convergence audit (`$plan-eng-review`)

Target: the Phase 38 implementation as it exists in the working tree at HEAD
`99b33dc` (69 modified + ~30 untracked files, all of `T302`–`T337` ticked)
against the north-star baseline — `spec.md`, `contracts/*`, and bbolt v1.4.0
at `0d51685` — with the question "is this a full port or a partial one, and
what remains before a pre-beta release?". Every gate was re-run fresh on the
audited tree rather than trusted from the evidence bundle.

### Measured gate results (2026-12-15, audited tree)

| Gate | Result | Note |
---|---|---|
| `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` | PASS | — |
| `cargo nextest run` | 422/422 PASS | includes `verification_evidence_is_not_stale_for_the_checked_out_revision` (ERF-010 closed) |
| `cargo test --doc`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`, `cargo +1.85 check --lib --all-features` | PASS | MSRV holds |
| `scripts/check-allowlist.sh`, `scripts/check-panic-allowlist.sh`, `cargo machete` | PASS | 4 unsafe sites, 2 audited asserts, 0 unused deps |
| `scripts/verify.sh verus` (forced fresh: sources touched, content changed) | 92 verified, 0 errors | the untouched run is a 0.3 s cargo replay, not evidence |
| `scripts/verify.sh tla` | 16/16 declared outcomes | `BoltCommit` 8 + `BoltBtree` 8 runs, 2 min |
| `scripts/verify.sh kani` | 162 checks, 0 failed | 6.6 min |
| differential interop (16 seeds), replay (16 seeds), corpus, fuzz (256 runs), `validate-verification.py --strict --require-fuzz`, `verification_contract` (20/20), property (1024 cases), DST (4096 schedules) | PASS | — |

### Scope Challenge

The implementation is a full port of the standard engine surface (FR-010) and
the durable format (FR-016): the Go oracle reads a Rust-written file as
byte-for-byte equivalent in layout to its own (`Bucket.Stats` on both files
report identical page counts, in-use bytes, and depth for the probe
workloads), the ERF-001–ERF-007 regressions are deterministic and red-first,
and the TLA+ defect matrix proves the model catches each ERF class. The
partial parts are at the edges of two closures and in release engineering,
not in the engine core.

| Premise | Claim | Receipt | Verdict |
|---|---|---|---|
| P1 | ERF-009 is closed (pin registered with the snapshot under one lock) | `src/db.rs` `begin_read` holds `current_mapping.read()`; `src/tx.rs:1777-1781` releases pending under the writer lock only | **FALSE** — the two critical sections share no lock (CER-001) |
| P2 | `Bucket::stats` is reference-equivalent | probe: same file, Go LeafPageN=20 vs Rust 9 | **FALSE** (CER-002) |
| P3 | Evidence names the implementation revision | `manifest.json` → `99b33dc`; `git status` shows the implementation uncommitted | **FALSE** (CER-005) |
| P4 | Default suite green at the audited tree | nextest 422/422 | verified |
| P5 | Verus/TLA+/Kani green | 92/0, 16/16, 162/0 | verified (fresh runs) |
| P6 | Engine layout parity with Go on insert/delete workloads | Go `Stats` identical on Go- and Rust-written files | verified |
| P7 | ED6 mutation budget enforced | `ci.yml` `mutation` job writes a summary only | **FALSE** (CER-007) |

`unverified=0`. Already-done: `git log origin/master --since=2026-12-14 -- src tests`
shows nothing beyond `99b33dc`; no Phase 38 work has landed. Binding decisions:
ED2–ED10 and D11 are honored by this review (no default is reintroduced;
CER-004 asks only that the *rationale* match the post-T330 engine, not that the
D6 exclusion be lifted). Deferred asks: none beyond Phase 39. `pr_count`: one
wave, split into the lane commits of T346 (no extra PRs). Numbers below are
`[measured: probe 2026-12-15]` unless marked estimated.

REALITY: premise-table pass 7 premises, unverified=0 `plan.md §Scope Challenge`
REALITY: already-done pass `git log origin/master --since=2026-12-14` → nothing landed
REALITY: surface-check pass `cargo package --list`, `scripts/verify.sh {verus,tla,kani}` run
REALITY: binding-decisions pass ED2–ED10/D11 honored `spec.md §Decision record`
REALITY: numbers pass all counts re-measured `plan.md §Measured gate results`
REALITY: deferred-asks pass no linked issue leaves a request out
REALITY: pr-count pass one wave, lane commits only

Complexity gate: 8+ files changed, so the structure question was asked.
Auto-decided (recommended): **Original arrangement** — keep the arena
engine and existing modules; every finding is a point fix inside them. A
smaller arrangement (a separate `stats` module or a freelist/Meta split) would
add moving parts without changing any approved contract. Scope accepted as-is.

### 1. Architecture review

Design-twice: the plan introduces no new module, service, or boundary — the
Shape A constants (`src/common/types.rs`) and the `NodeSource`/`SpillSink`
seams already exist — so no second shape is required.

```text
Critical path (write tx) after T330
begin_writable ─ rwlock ─► release_pending_pages ─┬─(no shared lock with readers)─► ◄── CER-001
                                                    ▼
             RawTx::load ─ begin_mapping_meta(read) ─► inc txid ─► edits (arena) ─► commit
                                                                                     │
      rebalance_all(bucket) ─► spill children ─► inline or header ─► root ─► freelist page
                                                                                     │
                                            grow? ─► sync_file ─► publish_meta_with_mapping(write lock)
read tx: begin_read ─ mapping.read() ─ snapshot ─ meta ─ pin ─ (mapping.read() held)
```

[CRITICAL] (confidence: 8/10) `src/tx.rs:1777-1781` — `release_pending_pages()`
runs under `rwlock` only; `src/db.rs` `begin_read` holds `current_mapping.read()`
across snapshot→pin. Motivating lines: `let guard = db.rwlock.clone().lock_arc();`
then `fl.lock().release_pending_pages();`, versus `let guard = self.current_mapping.read();`
… `fl.lock().add_readonly_txid(tid);`. bbolt closes this with one `metalock`
held by `beginTx` across `init` + `AddReadonlyTXID` and by `beginRWTx` across
`ReleasePendingPages` (`db.go:772-805`, `:828-847`). A reader preempted between
`meta()` and `add_readonly_txid` across a full writer transaction can lose
pages of its snapshot when the next `begin_writable` releases `pending[txid-1]`.
The Shuttle test `reader_pin_is_atomic_with_snapshot_under_writer_release`
completes `begin()` before the writer starts, so it cannot observe the window;
`BoltCommit.tla` `BeginRead` is the atomic step the Rust code does not
implement. → CER-001 / T338.

[HIGH] (confidence: 9/10) `src/tx.rs:915-1016` — `bucket_stats` derives page
statistics from `NodeData::leaf_groups` + `branch_capacity` (a fresh-spill
model), not from the file. Motivating line: `let leaves = NodeData::leaf_groups(inodes, ps);`
inside `local_bucket_stats`. Go (`bucket.go:614-693`) walks `forEachPage` and
measures `used`/`overflow`/depth per real page. Measured on the same file:
`b` LeafPageN 20→9, LeafAlloc 327680→147456, BranchInuse 483→232; `big`
LeafPageN 5→3; `TestBucket_Stats` workload LeafPageN 3→2. `arch.md:156`
claims it "reads the durable subtree". Information leakage (red flag 2): the
page-packing policy now lives in both `spill` and `stats`. → CER-002/CER-003 /
T339.

[INFORMATIONAL] (confidence: 9/10) `src/tx.rs:1868-1893`, `arch.md:152-153` —
`TxStats::split`/`rebalance`/`rebalance_time_ns` are never incremented; the
"folded into spill" rationale contradicts `arch.md:85` (`rebalance → spill`)
after T330. Split ownership of a counter between two docs. → CER-004 / T340.

[INFORMATIONAL] (confidence: 9/10) `verify/evidence/manifest.json` pins
`99b33dc` while the implementation is uncommitted; `tests/verification_contract.rs:362-422`
compares `recorded` with `HEAD` and never inspects the dirty tree, so the
bundle asserts a revision whose code still has ERF-001–ERF-009. Distribution
check fails for the release artifact. → CER-005 / T341.

### 2. Code quality review

[MEDIUM] (confidence: 9/10) `scripts/run-fuzz.sh:21-25,160` — a run without
`FUZZ_SEED` writes `seed: null` into `verify/evidence/fuzz/last-run.json`
(current state), contradicting FR-052's deterministic-seed requirement.
[MEDIUM] (confidence: 9/10) `.github/workflows/ci.yml` `mutation` job —
no budget enforcement, no baseline artifact (ED6 "scheduled ≥90 %/≥85 %" is a
comment, not a gate). [LOW] (confidence: 9/10) 29 `const _: () = assert!(…)`
sites flagged by nightly rustc as a future incompatibility; vestigial
`NodeArena::free`/`dereference` (`src/node.rs:694-733`). Shared-code rubric:
the only extraction candidate (`page_walk` for stats) has one caller today, so
it stays inside `RawTx` until a second caller exists. No error-handling gaps
found: the error surface matches `internal/berrors` one-to-one plus the three
documented additions.

### 3. Test review

```
CODE PATHS                                                       VALUE
[+] src/tx.rs write_committed (data sync → meta; non-active slot)  ★★★ commit_order.rs, recovery.rs, interop
[+] src/node.rs split/rebalance/merge/remove/collapse_root        ★★★ btree_rebalance.rs, btree_regime.rs (small pages), TLA+ defects
[+] src/cursor.rs seek/next/prev/delete                           ★★★ cursor_contract.rs boundary matrix
[+] src/tx.rs free_bucket_tree/move_bucket                        ★★★ bucket_namespace.rs R6–R9
[+] src/tx.rs load_writable: release_pending_pages ‖ begin_read   [GAP] ◄── window never scheduled (CER-001)
[+] src/tx.rs bucket_stats on committed pages                    [GAP] ◄── only model-derived asserts (CER-002)
[+] TxStats split/rebalance counters                             [GAP] ◄── no assert on values (CER-004)
[+] manifest revision guard against a dirty tree                 [GAP] ◄── test passes on a false premise (CER-005)
[+] mutation budget job                                          [GAP] ◄── no failing path (CER-007)
LLM integration: none (no prompt/LLM surface)
COVERAGE: 5/10 paths proven  |  GAPS: 5 (0 E2E)
```

Value cards — `scenario_pending_release_cannot_pass_an_unpinned_snapshot`:
protects=snapshot pages are never recycled before the reader's pin is
registered; fails_when=the `meta_lock` around `release_pending_pages` is
removed; why_new=the existing DST scenario starts the writer after `begin()`
returns; seam=none (Shuttle schedules `meta()`/`fl.lock()` yields);
no_claim=proves the schedule class, not every timing on every OS.
`bucket_stats_match_go_on_both_implementations_files`: protects=page
statistics equal bbolt on the same bytes; fails_when=`stats` reverts to the
re-packing model; why_new=no test compares statistics with the oracle today;
seam=none; no_claim=writable-tx staged statistics remain a documented deviation.
`tx_stats_count_rebalance_and_split_like_the_reference`: protects=split and
rebalance counters are nonzero and ordered like `node.spill`/`node.rebalance`;
fails_when=the increments are dropped; why_new=only field types are asserted
today; seam=none. Regression rule: the stats rewrite (T339) changes a public
observable — `writable_bucket_stats_include_staged_edits` and
`bucket_stats_subtree` keep protecting the writable-tx behavior while the
read-tx numbers move to the page walk; those tests are updated, not deleted.

### 4. Performance review

No new hot-path work. T330's commit driver now touches only dirty buckets
(`dirty_bucket_paths`), so the ERF-017 write-amplification finding is closed;
`tests/commit_cost.rs` pins `page_count` independence. The T339 page walk
adds O(pages) work to `Bucket::stats`, the same order as Go's `forEachPage`.

### Outside voice

Outside voice unavailable on this host (custom provider without a frontier
model; native fallback tool absent — prior learning
`gstack-outside-voice-custom-provider`). Recorded as missing coverage, not
clean. gstack upgrade `1.105.6.0 → 1.111.7.0` remains deferred by the owner.

### Decision procedure

The host exposes no question tool (`SESSION_KIND: interactive`, no
`AskUserQuestion`); the owner's standing instruction is "confirm defaults"
(2026-12-14). Every choice below was therefore auto-decided to the recommended
option and is reversible by editing Phase 39. Comparison grid (current →
chosen): reader pin lock: mapping read lock only → dedicated `meta_lock`
(A: dedicated lock, recommended; B: reuse `current_mapping.write()`, rejected
because readers would then block on the commit fsync); stats: re-pack model →
real page walk (A: page walk for unmaterialized subtrees, recommended; B:
document the deviation, rejected because SC-015 claims parity); counters:
zero → counted like Go (A: count all three, recommended; B: keep D6 exclusion
and fix wording only); evidence: stamp HEAD → dirty-tree guard + regenerate
after landing (A, recommended; B: accept the stamp, rejected); mutation:
summary → enforced budget (A, recommended); checklist: 17 open → re-certify
(A, recommended; B: leave open and say so, rejected because Closure Gate 5 is
ticked); packaging: none → metadata + include + CHANGELOG/SECURITY (A,
recommended); commits: one mass → lane commits (A, recommended; B: land as
one commit, rejected by AGENTS.md/Constitution V). Pending remedies: none.

### NOT in scope

- Lifting the D6 exclusion is not proposed; T340 only makes the counters real.
- `Bucket::stats` for *writable* transactions keeps the documented staged-edit
  deviation (Go reports the on-disk state there).
- gstack upgrade, mdBook authoring, and any `main`-branch API parity.

### What already exists

- The page-graph checker (`tests/common/page_graph.rs`) and small-page regimes
  are reused unchanged by T338/T339's tests.
- `tests/go/interop` gains a `stats` mode (one file) instead of a new oracle.
- The `tests/verification_contract.rs` staleness test is extended, not replaced.

### Failure modes

| Path | Production failure | Coverage | User sees |
|---|---|---|---|
| Reader begin between snapshot and pin | stale snapshot page overwritten after a writer's pending release | **none today** (CER-001) | silent wrong read — **critical gap 1** |
| `Bucket::stats` on a Go-written file | monitoring/space planning reads wrong page counts | none against the oracle (CER-002) | wrong numbers — **critical gap 2** |
| Release evidence stamped on a dirty tree | release bundle certifies code it never ran | none (CER-005) | false assurance |
| Mutation job under budget | surviving mutants ship | none (CER-007) | silent |

### Worktree parallelization strategy

| Step | Modules touched | Depends on |
|---|---|---|
| T338 reader pin | `src/db.rs`, `src/tx.rs`, `tests/deterministic_simulation.rs`, `docs/arch.md` | — |
| T339/T340 stats | `src/tx.rs`, `tests/go/interop`, `tests/interop.rs`, `tests/transaction.rs` | after T338 (same `src/tx.rs` owner) |
| T342/T345 CI + packaging | `.github/workflows/ci.yml`, `Cargo.toml`, `CHANGELOG.md`, `SECURITY.md` | — |
| T343/T344 artifacts | `checklists/*`, `spec.md`, `api-contract.md` | — |
| T346 commits, T341 regeneration | git history, `verify/evidence/*` | after every lane |

Lane A: T338 → T339 → T340 → T347. Lane B: T342, T345. Lane C: T343, T344.
Then T346 → T341. Conflict flag: `tests/verification_contract.rs` is edited by
T341, T342, and T345 — sequence those three edits inside lane B/C.

### Implementation Tasks

Synthesized into `tasks.md` **Phase 39: Convergence** (`T338`–`T347`) by
`$speckit-converge` in the same session — one source of truth, no duplicate
list here. Unresolved decisions: none (all auto-decided to the recommended
option; see Decision procedure).

### Completion summary

- Step 0: Scope Challenge — scope accepted as-is
- Reality rows: 7/7 applicable rows emitted, 0 unverified premises
- Architecture Review: 4 issues found (1 critical)
- Code Quality Review: 3 issues found
- Test Review: diagram produced, 5 gaps identified
- Performance Review: 0 issues found
- NOT in scope: written
- What already exists: written
- TODOS.md updates: 0 items proposed (no `TODOS.md` in repo; work lives in `tasks.md`)
- Failure modes: 2 critical gaps flagged
- Unresolved decisions: 0 in this review
- Outside voice: unavailable (custom provider; no native fallback) — recorded as missing coverage
- Parallelization: 3 lanes, 2 parallel / 1 sequential landing
- Lake Score: N/A (auto-decided; no completeness-scored answers)

## Documentation-Comment Coverage Architecture: FR-063/SC-033 (2026-12-15, `$speckit-plan`)

**Status: design complete; no unresolved clarifications.** The source is
`spec.md` Session 2026-12-15, `FR-063`, and `SC-033`. The normative acceptance
rules are in `contracts/documentation-coverage.md`; research decisions are
`research.md §23`; the audit model is `data-model.md` "Documentation-comment
model"; validation is `quickstart.md` scenario 30. This feature is
documentation-only: no public signature, behavior, file format, or dependency
changes.

**Planning baseline.** `src/` contains 17 `.rs` files; excluding the test-only
`testing.rs` and `formal_pin.rs` modules leaves 15 production files subject to
audit. A planning declaration scan found 37 production struct declarations
across 10 files (including the `PageFlags` declaration inside `bitflags!`) after
excluding `TestDb`, `TestNodeSource`, and `RecordingSink`. Existing exported
methods/types largely carry `///` docs, but `Options` fields use ordinary `//`
comments, `DB`'s tuple field is undocumented, and many private/internal struct
fields lack rustdoc. The audit derives its own baseline and never pins an item
count.

### Scope and required-item classification

| Item class | Required comment coverage | Exclusions / handling |
|---|---|---|
| Exported public API item | Exported types, enum variants, public inherent methods, free functions, constants/statics, type aliases, and exported traits/trait methods carry purpose plus observable behavior, errors, and transaction/lifetime/ownership/thread constraints where applicable. | Exports are derived from `src/lib.rs` `pub use` definitions (matching `tests/api_surface.rs`) plus public inherent methods/variants on exported types. `pub use` declarations themselves inherit the definition's docs. Standard-trait impl methods (`Clone`, `Display`, `Default`, etc.) inherit trait docs. |
| Struct (all visibilities) | Every production struct under `src/`, including `pub(crate)` and private structs, has role, invariants, ownership/lifetime, and module/lock-order notes where applicable. | `src/testing.rs`, `src/formal_pin.rs`, and `#[cfg(test)]` helper structs are excluded. A source-visible `bitflags!` struct (`PageFlags`) requires a type-level comment. |
| Struct field (all visibilities) | Every named and tuple field, including `pub(crate)`/private fields and test-free `#[cfg(...)]` fields, explains role, units/range, invariants, and ownership/lifetime/locking where applicable. | Fields generated entirely by macros (including `bitflags!` `bits` and flag constants) are not source struct fields. `Options.mapping_failure` and other `#[cfg(test)]` items are excluded with their test-only block. |
| Non-exported non-struct items | Not required by FR-063. | Crate-private functions, constants, statics, type aliases, and enums are out of scope unless they are exported public API items. |

The scope is the library crate's production source under `src/` only. Tests,
examples, benches, fuzz targets, and formal-helper crates are excluded from the
requirement and the audit.

### Accepted documentation and content enforcement

- Accepted outer rustdoc forms: `/// ...`, `/** ... */`, and non-empty
  `#[doc = "..."]`, directly attached to the item (other attributes may be in
  the same block). Ordinary `//`/`/* */` comments, empty `///`,
  `#[doc = ""]`, and `#[doc(hidden)]` do not count.
- Exported item content covers purpose, observable behavior, errors, and
  transaction/lifetime/ownership/thread constraints where applicable; struct
  and field content covers role, invariants, units, and ownership/lifetime
  where applicable (FR-063).
- The automated gate enforces presence and non-empty accepted doc form; semantic
  completeness is reviewed against `contracts/documentation-coverage.md`.
- Existing `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` and
  `cargo test --doc` remain independent, unchanged gates; the source audit is
  not a substitute for them and they are not a substitute for the audit.

### Audit and CI design

- Add `scripts/check-doc-comments.sh` (bash wrapper with embedded Python,
  modeled on `scripts/check-panic-allowlist.sh`) with `--root <path>` for
  fixture tests. It scans sorted `src/**/*.rs`, skips the contract exclusions
  and `#[cfg(test)]` blocks, tokenizes comments/strings/attributes/braces,
  derives export names from `src/lib.rs` `pub use` statements, classifies
  required items, and exits nonzero with
  `src/path.rs:<line>: missing documentation for <kind> <name>` on any gap.
  There is no allowlist, suppression marker, hardcoded item count, or count
  baseline.
- Add `tests/documentation_contract.rs`: runs the script against the repository
  and synthetic temporary roots covering documented exported items, missing
  public methods/enum variants, missing private and `pub(crate)` struct fields,
  ordinary-comment and empty-doc rejection, `#[doc = "..."]` acceptance,
  `#[cfg(test)]` and excluded-file skipping, and `bitflags!` handling.
- Wire the script into the CI `lint` job. Extend
  `tests/verification_contract.rs::ci_workflow_is_single_per_step_pipeline` (or
  its sibling source-audit pin) to require the script in `lint` while keeping
  the existing `doc` job (`cargo doc --no-deps` with
  `RUSTDOCFLAGS: "-D warnings"`) and `needs: [format, lint, msrv, test, doc, examples]`
  pinned. No new CI job is added; `release-gate` already depends on `lint` and
  `doc`.
- No new crate dependency: no `syn`/`regex`/`tree-sitter` dev-dependency is
  added. `missing_docs` is rejected as the sole mechanism because it cannot
  cover private structs/fields.

### Backfill and delivery phases (for `$speckit-tasks`)

| Slice | Lane | Depends on | Scope |
|---|---|---|---|
| DOC-0 | Audit harness | — | Add `contracts/documentation-coverage.md` (already designed here), `scripts/check-doc-comments.sh`, and `tests/documentation_contract.rs` synthetic fixture tests. Capture the current missing-item baseline by running the script; do not enable a red CI gate yet. |
| DOC-1 | Public facade docs | DOC-0 | Backfill rustdoc in `src/db.rs`, `src/tx.rs`, `src/bucket.rs`, `src/cursor.rs`, and `src/errors.rs`: exported items/methods/variants, public/private struct fields, `Options` field docs converted from `//` to `///`, `DB` tuple field, and internal structs/fields in those files. |
| DOC-2 | Internal codec/tree docs | DOC-0 | Backfill rustdoc in `src/common/*.rs`, `src/node.rs`, `src/freelist.rs`, and `src/os.rs`: internal structs/fields, `PageFlags` type-level docs, invariants/units/lock-order/lifetime notes, and any exported constants in `common/types.rs`. |
| DOC-3 | Gate closure | DOC-1, DOC-2 | Enable the repository audit test, wire `scripts/check-doc-comments.sh` into the CI `lint` job, extend `tests/verification_contract.rs` pins, add the `docs/verification.md` gate row, and record FR-063/SC-033 in the requirements traceability evidence if applicable. Run the full gate. |

Write sets are disjoint across DOC-1 and DOC-2; DOC-0 creates only new
audit/test/contract files, and DOC-3 owns CI/contract/verification closure.
Every slice keeps `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
`cargo nextest run`, `cargo test --doc`, the rustdoc warning gate, and existing
source audits green. Documentation-only slices do not change public API
snapshots or runtime behavior.

### Verification gates

- `scripts/check-doc-comments.sh` exits 0 with zero missing required items and
  reports a positive audited-item summary.
- `cargo nextest run --test documentation_contract --test verification_contract`
  passes; fixture cases prove missing required comments fail and exclusions do
  not hide required production items.
- `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` and `cargo test --doc` remain
  green and independently pinned.
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo nextest run`, existing allowlist/panic audits, and `cargo machete`
  pass; no new dependency is introduced.

### Structure additions

| Path | Purpose | Slice |
|---|---|---|
| `contracts/documentation-coverage.md` | Normative FR-063/SC-033 scope, required-item classes, accepted doc forms, audit behavior, and CI contract | Design / DOC-0 |
| `scripts/check-doc-comments.sh` | Zero-dependency production-source documentation audit | DOC-0 |
| `tests/documentation_contract.rs` | Repository audit invocation and synthetic fixture proofs for the scanner | DOC-0 / DOC-3 |
| `.github/workflows/ci.yml` | Adds the audit script to the `lint` job; keeps `doc` job independent | DOC-3 |
| `tests/verification_contract.rs` | Pins the new lint script and existing rustdoc/doc job | DOC-3 |
| `src/**/*.rs` | Rustdoc backfill for exported items and all production structs/fields | DOC-1, DOC-2 |

No new crate dependency, public type, function, or error variant.

### Constitution post-design check

| Principle | Result | Evidence |
|---|---|---|
| I. First-Principles Simplicity | PASS | Reuses the existing bash/Python source-audit pattern and existing `lint` CI job; adds no dependency, public type, or parallel system. |
| II. Library API Compatibility | PASS | Documentation-only change; exported inventory and signatures are unchanged and remain pinned by `tests/api_surface.rs`. |
| III. bbolt File Format Compatibility | PASS | No on-disk layout, codec, or commit-order change. |
| IV. Architecture Quality | PASS | Internal struct/field docs record module ownership, lock order, units, and invariants without altering module boundaries. |
| V. Test-First and Compatibility Verification | PASS | Scanner fixture tests are written before the backfill gate; repository audit/test and independent rustdoc gate fail closed. |
| VI. Rust Engineering Quality | PASS | No new `unsafe`, panic path, or dependency; rustdoc warnings remain denied. |
| VII. Documentation and Interface Examples | PASS | Directly satisfies FR-063/SC-033 and retains all existing workflow examples and doctests. |

## Remediation Architecture: 2026-12-15 Convergence and Release-Readiness Findings (CER-001–CER-013) (2026-12-15, `$speckit-plan`)

Scope: `spec.md` "Convergence and Release-Readiness Findings (2026-12-15)"
(CER-001–CER-013) and decisions CD-1 to CD-6 (confirmed 2026-12-15). Tasks
already exist as Phase 39 of `tasks.md` (`T338`–`T347`, generated by
`$speckit-converge`); this section is their design contract and a later
`$speckit-tasks` refines wording only. Research: `research.md` §24. Model:
`data-model.md` "Convergence and release-readiness model". Validation:
`quickstart.md` scenarios 31–40.

### Measured baseline (inputs of the regression tests)

| Finding | Current behavior (audited tree, HEAD `99b33dc` + Phase 38 working tree) | Required behavior |
|---|---|---|
| CER-001 | `load_writable` (`src/tx.rs:1777-1781`) releases pending pages under the writer lock only; `begin_read` holds `current_mapping.read()` across snapshot→pin; the two share no lock. The Shuttle scenario cannot reach the window. | A reader between snapshot and pin blocks the writer's pending release; a deterministic child-process schedule proves it (quickstart §31). |
| CER-002 | Same file, bucket `b` (1840 keys after range deletes): Go LeafPageN=20/LeafInuse=129332/LeafAlloc=327680/BranchInuse=483, Rust 9/129156/147456/232; `TestBucket_Stats` workload: Go 3/73/81920, Rust 2/67/65536. | Field-for-field equality with `Bucket.Stats()` on identical bytes, proven against the oracle on both implementations' files (quickstart §32). |
| CER-003 | `DB::stats().freelist_inuse` = 16 on an empty freelist; reference 0. | 0 on empty sets; otherwise the implementation's estimate, recorded as a deviation. |
| CER-004 | `TxStats::split`/`rebalance`/`rebalance_time_ns` stay 0 after splitting and deleting transactions. | Counted like `splitTwo`/`node.rebalance()`/`Commit` (quickstart §33). |
| CER-005 | `manifest.json` pins `99b33dc` while the implementation is uncommitted; the staleness test passes on the dirty tree. | Evidence names a committed revision containing the verified sources; the test rejects a dirty tree at `HEAD` (quickstart §34). |
| CER-006 | `last-run.json` records `seed: null` for all targets. | `seed: 20261208` (or the run's explicit seed) for all ten targets. |
| CER-007 | The `mutation` job writes a summary only; no evidence file; nothing fails below budget. | `verify/evidence/mutation/last-run.json`, enforced ≥90 %/≥85 % (quickstart §35). |
| CER-010 | `cargo package --list` = 463 files; no `description`/`license`/`repository`/`include`; no `CHANGELOG.md`/`SECURITY.md`. | Include-listed package only; complete metadata; dry run green (quickstart §38). |
| CER-011 | 69 modified + ~30 untracked files in one uncommitted mass. | Lane-scoped green commits, evidence last (quickstart §39). |
| CER-013 | Contract says 8 fuzz targets, SC-024 says 9, tree has 10. | One inventory pinned by the contract test. |

### Root cause

1. ERF-009 was closed on the reader side only: the snapshot and pin became
   atomic under the mapping lock, but the writer's pending-page release never
   received the same exclusion. bbolt uses one `metalock` for both
   (`db.go:772-805`, `:828-847`).
2. `Bucket::stats` was built on the arena's inode model, the right structure
   for staged (writable-transaction) statistics, and then reused for
   committed pages where the file is the only source of truth.
3. Evidence was regenerated before the implementation was committed, and the
   staleness guard compares revisions only.
4. Release engineering (metadata, packaging, commit slicing, mutation
   enforcement) was never a task.

### Common trunk

- Tests red first; one commit intent per slice; `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`,
  `cargo test --doc`, rustdoc, allowlist, and machete gates green per slice.
- No public API, error variant, or file-format change in any slice; the
  public observable changes are the statistics values (CER-002–CER-004) and
  the release package contents (CER-010).

### CD-1 — reader-pin exclusion lock (slice 39.1, T338)

```text
reader begin : Idle ─meta_lock.read─► ─current_mapping.read─► snapshot ─meta()─► ─fl.lock(add_readonly_txid)─► Pinned ─drop─► Active
writer begin : Idle ─rwlock─► ─meta_lock.write─► release_pending_pages ─RawTx::load─► Loaded ─drop meta_lock─► Active
publish/close: current_mapping.write / meta0|meta1 locks only — never meta_lock
```

- Add `RawDB { meta_lock: RwLock<()> }` (parking_lot). `begin_read` takes the
  read guard first (bbolt order: `metalock` → `mmaplock.RLock`), then the
  mapping read guard, snapshot, `meta()`, and the pin; the guard drops when
  `begin_read` returns. `load_writable` takes the write guard after `rwlock`
  and holds it across `release_pending_pages()` and `RawTx::load(db, true)`
  (bbolt `beginRWTx` holds `metalock` across `init`), dropping it before the
  caller receives the transaction. `end_read`, `publish_meta_with_mapping`,
  and `close` are unchanged.
- Lock order (`docs/arch.md` §7a):
  `rwlock → meta_lock → current_mapping → meta0/meta1 → freelist`. No path
  takes `meta_lock` while holding a later lock, so no cycle: a reader holding
  `meta_lock.read` waits only for `current_mapping.read`, whose writers are
  `publish_meta_with_mapping` (same thread later) and `close` (which never
  takes `meta_lock`); the writer holding `meta_lock.write` waits only for the
  freelist lock, which readers take after `meta_lock`.
- Test seam (CD-1a, `cfg(any(test, debug_assertions))`, the
  `BOLTDB_TEST_IO_FAILURE` class): `BOLTDB_TEST_PARK_BEGIN_READ=before_pin`
  parks `begin_read` after the snapshot and metadata read until the file
  named by `BOLTDB_TEST_PARK_BEGIN_READ_RELEASE` exists (1 ms poll, 30 s
  bound). `tests/deterministic_simulation.rs::pending_release_waits_for_an_in_flight_reader_begin`
  re-executes itself through the `tests/commit_order.rs` `spawn_child`
  pattern: the child parks a reader, calls `begin_writable()` under a 2 s
  watchdog (must not complete), creates the release file, lets the reader
  finish, and exits 0; before the fix the writer completes inside the
  watchdog and the child exits with the "release passed an unpinned
  snapshot" code. `scenario_pending_release_cannot_pass_an_unpinned_snapshot`
  (Shuttle, registered under `reader_pin_is_atomic_with_snapshot_under_writer_release`)
  seeds two generations so that `pending[txid-1]` holds pages reachable from
  the reader's snapshot, frees and reallocates them from a writer begin, and
  asserts the reader's records.
- Artifacts in the same slice: `docs/arch.md` §4/§5/§7a, the pin row of
  `hidden-state-inventory.md` with `tests/hidden_state_inventory.rs`, and the
  `RawDB.meta_lock` row of `contracts/engine-feature-map.md`. The TLA+ model
  is unchanged: `BoltCommit.tla` `BeginRead` is already the atomic step.

### CD-2 — statistics source of truth (slice 39.2, T339)

```text
bucket_stats(path)
  ├─ root == 0 → inline page: key_n, inline_bucket_n, inline_bucket_inuse (unchanged)
  ├─ for each page reached from root:
  │    pgid ∈ tree.nodes → Materialized: NodeData {page_count, serialized_size} (staged deviation)
  │    else            → Committed: MappedPage walk
  │         leaf   : key_n += count; used = HDR + ELEM×(count−1) + last.pos + k + v; leaf_page_n/overflow/inuse
  │         branch : used = HDR + ELEM×(count−1) + last.pos + k;       branch_page_n/overflow/inuse
  │         BUCKET_LEAF_FLAG element → subStats = bucket_stats(child path); depth = max(depth, d+1)
  └─ depth += subStats.depth; alloc = (pages + overflow) × page_size
```

- Committed pages are measured from the transaction's `MappingSnapshot` with
  the reference formulas (`bucket.go:614-693`); materialized pages substitute
  the node's numbers so `writable_bucket_stats_include_staged_edits` and
  `bucket_stats_subtree` keep protecting the documented deviation; read
  transactions have an empty cache and therefore match the reference exactly.
- Oracle: `tests/go/interop` mode `stats <db>` prints one JSON `BucketStats`
  per bucket path (`a/b` joined with `/`) from `Bucket.Stats()` over
  `tx.ForEach` + `Bucket.ForEachBucket`; `tests/interop.rs::bucket_stats_match_go_on_both_implementations_files`
  compares it with `Bucket::stats()` on every Go-written fixture and on the
  Rust-written merge/deep/prepend regime files (plus the CER-002 probe
  workload). `tests/transaction.rs::bucket_stats_match_reference_table`
  ports `TestBucket_Stats` at 4096 and 16384 byte pages.
- CER-003: `freelist_inuse` is 0 when the free and pending sets are empty;
  otherwise it stays the implementation's estimate, recorded in the parity
  matrix as a deviation (Go reports Go heap accounting of its id sets).
- Artifacts in the same slice: `contracts/engine-feature-map.md` rows
  `DB.Stats`/`Bucket.Stats` (◐ → ✅ with the new tests), `parity-matrix.md`
  rows 40–46, `docs/arch.md` §7b, `contracts/industrial-verification.md` §5
  (`stats` mode).

### CD-3 — statistics counters (slice 39.3, T340)

| Counter | Reference site | Rust site |
|---|---|---|
| `split` | `IncSplit` in `splitTwo` (`node.go:263`) | `NodeArena::split_node_id` when it returns a right node → `SpillSink::split()` |
| `rebalance` | `IncRebalance` for every unbalanced node before the threshold check (`node.go:372`) | `NodeArena::rebalance` when `unbalanced` was set → `SpillSink::rebalanced()` |
| `rebalance_time_ns` | `IncRebalanceTime` in `Commit` when `rebalance > 0` (`tx.go:197`) | around `rebalance_all` in `rebalance_bucket_live` |

- `SpillSink` gains the two default no-op methods so `RecordingSink` and the
  test sinks are untouched; `TxSpillSink` forwards to `TxCounters`.
  `tests/transaction.rs::tx_stats_count_rebalance_and_split_like_the_reference`
  pins the three counters; `rebalance_statistics_remain_zero_as_documented`
  is deleted. D6 is retired in `spec.md`, `api-contract.md`
  (header, §8, §11), `arch.md` §7b, the `TxStats` rustdoc, and the
  `engine-feature-map.md` rows.

### CD-4 — evidence binding (slices 39.4 and 39.9, T341/T346)

- `verification_evidence_is_not_stale_for_the_checked_out_revision`: when
  `recorded == head`, fail if `git status --porcelain -- src tests examples
  benches fuzz scripts verify Cargo.toml Cargo.lock` prints anything (the
  `CARGO_GAMMA` skip stays).
- `scripts/run-fuzz.sh`: `seed="${FUZZ_SEED:-20261208}"`; the evidence writer
  exits 2 on an empty seed; `docs/verification.md` records the default.
- Order: T346 lands the implementation → `FUZZ_SEED=20261208
  scripts/run-integrated-verification.sh` → `scripts/build-verification-report.py`
  → commit `verify/evidence/*` → `recorded` is an ancestor of `HEAD` with no
  source diff → the integrated gate is the release evidence.

### CD-5 — mutation gate and evidence inventory (slice 39.5, T342)

```text
cargo mutants 27.1.0 --file src/node.rs --file src/cursor.rs --file src/freelist.rs --timeout 120 --output target/mutants --test-tool nextest
  → mutants.out/{outcomes.json, mutants.json, caught.txt, missed.txt, timeout.txt, unviable.txt}
  → scripts/mutation-budget.py → verify/evidence/mutation/last-run.json
       named   : functions matching rebalance|merge|split|spill|seek|next|prev → caught+timeout ≥ 0.90
       overall : (caught+timeout) / (total − unviable) ≥ 0.85
       mode    : baseline (first run, exit 0) | enforced (fail below budget)
```

- CI pins `cargo install cargo-mutants --version 27.1.0 --locked` (today it
  floats); `scripts/run-mutation-budget.sh` wraps the run. Schema
  `verify/evidence/schemas/mutation-evidence.schema.json`;
  `tests/verification_contract.rs::mutation_budget_evidence_is_recorded_and_enforced`
  pins the script, the schema, the CI step, and both constants.
- CER-013 rides in this slice: the same contract test fails when
  `fuzz/fuzz_targets/`, the `contracts/industrial-verification.md` §5 table
  (now ten rows), and SC-024 disagree.

### CD-6 — release engineering (slices 39.8 and 39.9, T345/T346)

| Slice | Change | Proof |
|---|---|---|
| T345 | `Cargo.toml`: `description`, `license = "Apache-2.0"`, `repository = "https://github.com/savechina/boltdb-rs"`, `documentation = "https://docs.rs/boltdb-rs"`, `readme = "README.md"`, `keywords = ["boltdb", "bbolt", "embedded-database", "key-value", "btree"]`, `categories = ["database-implementations"]`, `include = ["src/**", "examples/**", "LICENSE", "README.md", "Cargo.toml"]`; `CHANGELOG.md` (Keep a Changelog, `## [Unreleased]` section: v1.4.0 boundary, documented deviations; no heading names a version other than the `0.0.1` in `Cargo.toml`); `SECURITY.md` | `cargo package --allow-dirty --list` shows only include-listed files; `crate_manifest_metadata_and_package_include_are_complete` |
| T346 | Lane commits in the order of `tasks.md` T346, evidence last; the version stays `0.0.1` — Phase 39 never bumps `Cargo.toml`'s `version` or README's `boltdb-rs = "0.0.1"`; any later release bump is a separate owner decision outside this phase | green gate per commit; `git log` shows one capability per subject |

### Contract deltas (applied by the slices; the exclusion list and the feature-map status were updated by this plan run)

| Contract | Delta | Slice |
|---|---|---|
| `api-contract.md` §10 | At Phase 39, `DB.StrictMode`, `DB.String`, `DB.GoString` were excluded; Phase 42 later provided them (FR-066b/g; §10 now names no library symbol) | T344 verifies reachability |
| `api-contract.md` header/§8/§11 | counters counted; D6 wording retired | T340 |
| `contracts/engine-feature-map.md` | `Bucket.Stats`/`DB.Stats`/`Tx.Stats`/`TxStats` rows re-marked ◐ with the CER references (applied); ✅ with the new proofs; `RawDB.meta_lock` row | T338, T339, T340 |
| `contracts/industrial-verification.md` §5 | ten fuzz targets, seed rule, interop `stats` mode, mutation evidence (applied) | T339, T341, T342 |
| `parity-matrix.md` rows 40–46 | re-certified with the oracle differential and the ported table | T339, T343 |
| `hidden-state-inventory.md` | pin row names `meta_lock` | T338 |
| `contracts/file-format.md`, `contracts/btree-engine.md` | unchanged (no layout or tree-mechanics change) | — |

### Delivery phases (for `$speckit-tasks`; Phase 39 already holds them)

| Slice | Tasks | Depends on |
|---|---|---|
| 39.1 reader pin | T338 | — |
| 39.2 statistics | T339 | 39.1 (same `src/tx.rs` owner) |
| 39.3 counters | T340 | 39.2 |
| 39.4 evidence binding | T341 | 39.9 |
| 39.5 mutation gate | T342 | — |
| 39.6 checklists | T343 | — |
| 39.7 exclusions | T344 | — |
| 39.8 packaging | T345 | — |
| 39.9 lane commits | T346 | every engine/harness slice |
| 39.10 hygiene | T347 | 39.3 |

### Structure additions

No new module or tree. Added: `RawDB.meta_lock` field, two `cfg(any(test,
debug_assertions))` park hooks, `tests/go/interop` `stats` mode,
`scripts/mutation-budget.py`, `scripts/run-mutation-budget.sh`,
`verify/evidence/schemas/mutation-evidence.schema.json`,
`verify/evidence/mutation/last-run.json`, `CHANGELOG.md`, `SECURITY.md`.

### Constitution post-design check

| Principle | Result | Evidence |
|---|---|---|
| I. First-Principles Simplicity | PASS | One lock with one meaning (bbolt `metalock` parity); the page walk is the reference algorithm; no new dependency |
| II. Library API Compatibility | PASS | No public signature change; statistics become reference-correct |
| III. bbolt File Format Compatibility | PASS | No layout or codec change; statistics only read pages |
| IV. Architecture Quality | PASS | Lock order extended consistently; the file is the single source of truth for committed statistics |
| V. Test-First and Compatibility Verification | PASS | Red-first per slice; oracle differential for statistics; deterministic schedule plus Shuttle for the pin; dirty-tree and inventory guards |
| VI. Rust Engineering Quality | PASS | No `unsafe`; test-only hooks; `::core::assert!`; dead code removed; packageable crate |
| VII. Documentation and Interface Examples | PASS | `arch.md`, `api-contract.md`, feature map, parity matrix, inventory, and quickstart change in the same slices |

### Decision record

CD-1 to CD-6 are recorded and confirmed in `spec.md` "Decision record
(2026-12-15)"; this section implements the confirmed defaults. Phase 39
closure (`T347` and the T341 regeneration commit) ticks the ten closure gates
of the 2026-12-15 findings.

## Public-Surface Compatibility Repair and Reference Feature Architecture: PCA-001–PCA-007 (2026-12-17, `$plan-ceo-review` + `$plan-eng-review`)

> **Historical review snapshot (Phase 41/42 baseline):** Where this section says pluggable logging, `Tx.WriteFlag`, `OpenFile`, surgery, repair, CLI, or fault-injection surfaces remain excluded or are follow-up `002-bolt-admin` candidates, those statements are superseded by CD-12 (Phase 43) and CD-15 (Phase 44). Current scope is recorded in `spec.md` and `tasks.md`.

### CEO review (HOLD SCOPE)

**Premise.** The owner asked whether every bbolt database feature is compatible with the Rust port and whether the spec is repaired where it is not. The real problem is not the engine (every traced behavior matches the oracle) but the *boundary*: the declared compatibility claim had no proof of completeness and two parity rows passed on adjacent tests. Doing nothing leaves a claim ("complete standard surface") that cannot be audited and will be falsified by the next symbol a user looks for.

```
CURRENT STATE                       THIS PLAN                         12-MONTH IDEAL
hand-maintained §10 list       -->  generated ledger + contract   -->  every bbolt symbol classified,
two false parity rows               test, Open mode, 2 direct tests      Go-port tests per feature, a
no creation-mode option             (Phase 41); 30 missing features      pre-beta crate whose parity claim
                                                                       is machine-checked (Phase 42)
```

**What already exists.** The parity matrix and generator (`scripts/build-conversion-ledger.py`), `tests/api_surface.rs` export/method/exclusion inventories with compile-failure probes, the Go oracle harness (`tests/go/bin/interop` with `check`/`stats`), per-bucket tree state in `RawTx`, and `fill_percent` already parameterized in `NodeArena::split`/`rebalance`. The repair reuses all of it; the ledger generator is the only new script.

**Scope decisions (CEO).** Mode HOLD SCOPE: the audit found gaps inside the declared scope (Phase 41) and the owner then asked which unimplemented features to add (Phase 42, a bounded expansion confined to the pinned library surface). Rejected additions: pluggable logging (needs a public trait or callback design that FR-034 reserves), `Tx.WriteFlag` (a custom-flags re-open path for one method), `OpenFile` (test hook) — follow-up spec `002-bolt-admin`. No deferrals inside Phase 41/42. (Historical decision: CD-12 later moved all 32 symbols into this foundation as Phase 43, and CD-15 added the Phase 44 CLI/surgery/fault ports.)

**10x check.** The 10x is not more features; it is a parity claim a user can verify with one command (`scripts/build-reference-symbol-ledger.py --check` + `cargo nextest run --test reference_surface`), plus `Tx::check`/`compact`, which let a Rust user verify and maintain a database without the Go toolchain.

### Engineering review

**Scope challenge.** Phase 41 touches 8 files (no new types except the ledger artifact and test file); Phase 42 touches 10 source/test files and adds four public types and one private module (`src/check.rs`). Structure question resolved to the original arrangement: one crate, features added to their owning modules (`db.rs`, `tx.rs`, `bucket.rs`) with a single private checker module; no new crates, no new dependencies.

**Reality rows.** `REALITY: premise-table pass` — premise "engine complete, boundary unproven" verified by reading `src/tx.rs:657-690`, `:1609-1613`, `:1773-1785`, `src/db.rs:429-500` against `bucket.go:433-449`, `tx.go:170-262`, `db.go:178-322` (0 unverified). `REALITY: already-done pass` — `Options::mode` absent (`src/db.rs:452-455`), ledger absent (`tests/api_surface.rs:94-108`), both new. `REALITY: surface-check pass` — `go doc -all` cross-check: 122 exported funcs/types all present in the ledger. `REALITY: binding-decisions pass` — CD-6 version `0.0.1` kept; D2 (`Bucket::move_bucket` omission) explicitly superseded by CD-10. `REALITY: numbers pass` — 241 symbols = 179+62 (before) = 209+32 (after Phase 42); 282 parity rows unchanged; 238/44 after flipping eight rows. `REALITY: deferred-asks pass` — owner asks (compat audit, repair spec, feature analysis) each mapped to PCA-001–007. `REALITY: pr-count pass` — two phases, lane-scoped commits.

**Architecture.** Two shapes were considered for the surface gate: (A) a hand-maintained §10 plus tokens in the test (status quo) and (B) a generated ledger with the classification owned by the generator and a bidirectional contract test. B is deeper: it hides the oracle parsing and the classification rule behind one artifact, and makes "add a symbol" a generator failure instead of a review hope. Shape A remains as the human-readable summary (§9/§10) derived from B. Red flags screened: no shallow module (the ledger test exposes one function), no split ownership (classification lives only in the generator), no hand-synced list (`tests/api_surface.rs`'s token loop is replaced by the ledger-driven check in T358). For Phase 42 the checker gets its own private module so `tx.rs` keeps one responsibility per method; `Tx::check`/`Tx::inspect`/`Tx::page` are thin facade methods over it and the existing page view.

```
Phase 42 data flow
  Tx::check ──► check::run(tx_page_view, CheckOptions) ──► Vec<CheckError>
                  │  freelist scan (double free)           page_id + Go-equal message
                  │  reachability: meta0, meta1, freelist span, bucket roots
                  │  key order per page (arena-rendered or mapped)
  DB::set_strict_mode ──► commit_write: write pages ──► check ──► CheckFailed? rollback : write meta
  compact(dst, src, n) ──► src.view(for_each walk) ──► dst.update(create/put, fill 1.0) ──► commit per n bytes
```

**Code quality.** Shared code: `Tx::move_bucket` and `Bucket::move_bucket` share one internal path (`RawTx::move_bucket`) — no second implementation; `Tx::copy` delegates to `write_to`; `inspect` reuses the cursor; `check` reuses the page-graph reachability logic already present in `tests/page_graph.rs` by promoting its invariants into `src/check.rs` (the test keeps calling the public `Tx::check`, removing the duplicated checker in tests — net negative test code). Error paths: every new `Result` maps to an existing or newly specified `Error` variant; `CheckFailed` carries the joined messages; no `unwrap`/`expect`/`panic` in production code (clippy deny already on).

**Test review.**

```
CODE PATHS                                                     EVIDENCE
[+] Options::mode (T356)                                       [GAP→T356] explicit/default/existing/read-only/copy-file modes
[+] Bucket::get on nested-bucket key (PCA-003)                 [GAP→T357] writable inline+spilled, read tx, reopen
[+] read-only commit (PCA-004)                                 [GAP→T357] ErrTxNotWritable + DB usable
[+] reference ledger gate (T358)                               [GAP→T358] both directions + negative fixture + live --check
[+] fill_percent thresholds (T361)                             [GAP→T361] clamp, Go twin page counts, no inheritance
[+] Info / Display / copy alias (T362)                         [GAP→T362] 3 tests
[+] root / Bucket::move_bucket precedence (T363)               [GAP→T363] 2 Go-port tests
[+] inspect (T364)                                             [GAP→T364] TestBucket_Inspect port
[+] page / FreePagesNotLoaded (T365)                           [GAP→T365] 4 Go-port tests
[+] check (T366)                                               [GAP→T366] 4 tests incl. Go-equal messages on corrupted files
[+] strict mode (T367)                                         [GAP→T367] 3 tests incl. rollback preserves prior state
[+] compact (T368)                                             [GAP→T368] 5 tests incl. Go check + logical equality
COVERAGE (pre-implementation snapshot, 2026-12-17): 0/12 new paths tested; all 12 are now covered by Phase 41/42 tests
```

Regression rule: no existing behavior changes except the split threshold type (`f32` → `f64`) which is value-identical for the default `0.5`; the differential, fuzz, DST, and Kani suites plus the Go interop `check`/`stats` on every produced file remain the regression proof.

**Performance.** `check` and `compact` are diagnostic/maintenance commands; `fill_percent` only changes a threshold computation. No hot-path change; `check` must not allocate per key beyond the message list (bounded by errors). The existing performance budget gate (`scripts/check-performance-budget.sh`) stays.

**Failure modes.** (1) `compact` fails mid-way → the open `dst` transaction rolls back, `dst` keeps the committed prefix (documented, like Go); user sees `Error`. (2) `check` on a writable transaction with staged pages → reads arena-rendered pages; covered by T366/T367 tests. (3) Strict-mode failure → `CheckFailed`, prior state intact; covered. (4) Ledger oracle unavailable in CI → live `--check` step fails the lint job (fail-closed), local runs skip; documented. No silent failures.

### Implementation Tasks

Synthesized from this review's findings; see `tasks.md` Phase 41 (T356–T360) and Phase 42 (T361–T370). Effort (human / CC+gstack): T356 ~4h/~20min; T357 ~3h/~15min; T358 ~6h/~30min; T359 ~2h/~10min; T360 ~1h/~5min; T361 ~8h/~40min; T362 ~2h/~10min; T363 ~4h/~20min; T364 ~3h/~15min; T365 ~4h/~20min; T366 ~16h/~90min; T367 ~6h/~30min; T368 ~8h/~45min; T369 ~6h/~30min; T370 ~1h/~5min.

### NOT in scope

- Pluggable logging (`Logger`, `DefaultLogger`, `Options::logger`, `DB::logger`): needs a public trait or callback design decision (FR-034) — follow-up spec `002-bolt-admin`. (Superseded 2026-12-18 by CD-12: in scope of this foundation, Phase 43.)
- `Tx.WriteFlag` custom-flags re-open path for `write_to` — follow-up spec `002-bolt-admin`. (Superseded 2026-12-18 by CD-12.)
- `Options::open_file` custom file opener — test hook, stays excluded. (Superseded 2026-12-18 by CD-12.)
- `cmd/bbolt`, `internal/surgeon`, device-mapper/fault-injection harnesses — non-library packages (FR-010).
- Crate version bump — stays `0.0.1` (CD-6).

### What already exists

- Parity matrix + generator (`scripts/build-conversion-ledger.py`), reuse unchanged except row re-citations.
- `tests/api_surface.rs` inventories and compile-failure probes (`assert_external_compile_fails`), reused by `tests/reference_surface.rs`.
- `RawBucket` per-path transaction state (`src/tx.rs:43`) hosts `fill_percent`; `NodeArena::split`/`rebalance` already take a fill parameter.
- Go oracle harness `tests/go/bin/interop` (`check`, `stats`, dump modes) for differential evidence.
- `tests/page_graph.rs` reachability checker, promoted into `src/check.rs` in T366.

### Completion summary

- Step 0: Scope Challenge — scope accepted as-is (HOLD SCOPE; Phase 42 is the owner-requested bounded expansion)
- Reality rows: 7/7 applicable rows emitted, 0 unverified premises
- Architecture Review: 0 issues found (ledger shape chosen; checker module added)
- Code Quality Review: 2 issues found (duplicate move path risk → shared; duplicated checker in tests → promote)
- Test Review: diagram produced, 12 gaps identified (all mapped to tasks)
- Performance Review: 0 issues found
- NOT in scope: written; What already exists: written
- TODOS.md updates: 0 items proposed (follow-ups recorded as spec `002-bolt-admin` candidates in spec.md at this historical checkpoint; all were subsequently delivered by Phases 43–44)
- Failure modes: 0 critical gaps flagged
- Unresolved decisions: 0 in this review (CD-7–CD-11 auto-decided to the recommended defaults; owner standing instruction "confirm defaults")
- Outside voice: unavailable — Claude Code reported `custom_provider_requires_model` (no call made); native fallback produced no complete report within five minutes; recorded as missing coverage
- Parallelization: 3 lanes (Engine, Tx, DB), evidence and closure sequential
- Lake Score: N/A (no completeness-scored questions asked)

## Remaining Reference Surface Architecture: Logger, WriteFlag, OpenFile — PCA-008 (2026-12-18, `$plan-ceo-review` + `$plan-eng-review`)

**Trigger.** After Phase 41/42 closed (`759d535`), the ledger stands at 209 provided / 32 excluded: `Logger` (12 methods), `DefaultLogger` (14 methods), `Options.Logger`, `DB.Logger`, `Tx.WriteFlag`, and `Options.OpenFile`. The owner instructed (and confirmed on 2026-12-18c: CD-12 supersedes the CD-10 deferral — nothing is deferred, all 32 live in this spec): "bbolt all feature had implemented by boltdb-rs rust ports v1.4.0 all and not in database engine feature, need for database feature" — the non-engine symbols are database features (observability of engine failures, page-cache-friendly copies, hermetic opening) and belong in this foundation. At the Phase 42 checkpoint, `$speckit-analyze` confirmed 66 FRs / 36 SCs / 367 tasks with zero open tasks and zero uncited requirements; the only gap was the 32-symbol deferral, now recorded as **PCA-008** (Phase 43 later brings the final totals to 68 FRs / 38 SCs / 384 tasks).

### CEO review (HOLD SCOPE + owner-directed addition)

- Premise: "100% v1.4.0" is false while 32 exported symbols are excluded; leaving them to a follow-up spec would hold the claim at 86.7%.
- Existing leverage: `log = "0.4"` is already a dependency (one facade call), `memmap2` exposes `lock`/`unlock` errors, `OpenOptionsExt::custom_flags` exists on Unix, `src/testing.rs` already hosts recording helpers, and `tests/go/interop/main.go` already runs reference scripts.
- Dream state: a Rust port whose public surface is the complete v1.4.0 library, with Go-equal diagnostics, so an operator migrating from bbolt keeps their logging and copy behavior.
- Mode handoff: `Mode: HOLD SCOPE; approved decisions: CD-12 (owner instruction 2026-12-18).` The owner's instruction is the scope approval; no expansion beyond the 32 symbols is proposed (surgery, repair, CLI stay out). No new approach decision was needed.
- Alternatives (CD-12): keep the 32 out of this spec (rejected — contradicts the instruction) vs implement all 32 in this foundation (chosen).

### Engineering review

**Scope challenge** — 8+ files and 2+ new types (Logger trait, DefaultLogger, OpenFileHook, open_flags module), so the complexity gate was applied with the recommended defaults (AskUserQuestion is unavailable in this session; "confirm defaults" is the owner's standing instruction):

- D1 arrangement: Original arrangement (one `src/logger.rs` module owning the trait and `DefaultLogger`; `open_flags` beside `OpenFileHook` in `src/db.rs`) vs a smaller one (fold `DefaultLogger` into `db.rs`). Original chosen: `db` keeps lifecycle and mapping ownership (Constitution IV), `logger.rs` owns the sink policy, and no second module ever formats messages.
- D2 no feature cut: all four features are owner-mandated; deferring any one re-opens the 100% claim.

**Finding PCA-008 [CRITICAL for the compatibility claim, confidence 9/10]** — `contracts/reference-symbols.md` lines for `Logger.*`, `DefaultLogger.*`, `Options.Logger`, `DB.Logger`, `Tx.WriteFlag`, `Options.OpenFile` are `Excluded`; `src/db.rs:1328` is the only diagnostic (`log::debug!`) while the oracle logs ~60 sites (`db.go:206-1213`, `tx.go:172-571`, `bucket.go:150-506`); `src/tx.rs:2165 write_to` ignores any re-open flag; `src/db.rs:463-471` always builds `OpenOptions` itself.

### Architecture (two shapes before one)

```
 caller                                   engine
 ┌─────────────── Options::logger(Arc<dyn Logger>) ─────────────┐   │
 │                                            RawDB.logger ────▼──┤
 │  Arc<dyn Logger> ──┐                       DB::logger() ───────►│ (discard by default)
 │                    ▼                                             │
 │  DefaultLogger { writer: Mutex<Box<dyn Write+Send>>,           │
 │                  timestamps: AtomicBool, debug: AtomicBool }   │
 │  DiscardLogger (crate-private, is_discard() == true)           │
 │                                                                  │
 │  sites: db.rs (open/mmap/grow/sync/mlock)  tx.rs (begin/commit/ │
 │  allocate/write/writeMeta)  bucket.rs (create/delete/move/put/  │
 │  delete) ── go_quote_bytes, go_os, go_arch ──► dispatch ────── │
 │                                                    │           │
 │   dispatch(logger, level, args): installed logger ◄─┘           │
 │     !is_discard() → logger.<level>(args); else                  │
 │     log::log!(target: "boltdb", level, "{args}")  (silent until   │
 │     the application installs env_logger / tracing-log / log4rs) │
 └──────────────────────────────────────────────────────────────────┘
 Options::open_file(OpenFileHook) ──► RawDB::new (O_RDWR|O_CREAT / O_RDONLY, mode)
 Tx::set_write_flag(i32) ──► Tx::write_to (0: pinned snapshot; ≠0: re-open O_RDONLY|flag)
```

- Shape A (chosen): `pub trait Logger: Send + Sync` with six required `fmt::Arguments<'_>` methods and six defaulted `*f` aliases; `is_discard()` is the `lg != discardLogger` guard. Shape B: twelve required `&str` methods — forces a `format!` allocation at every site even when discarding. Shape C: route everything through the global `log` facade — cannot carry per-database state (`Options.Logger` is per `DB`) and provides no `DefaultLogger`. Depth argument: Shape A hides formatting policy behind one trait; callers pass `format_args!`, nothing is formatted until a sink writes.
- FR-034 (`no public traits, no dyn`) conflicts with A; the owner's directive wins with the narrow CD-13 exception: `Logger` and `OpenFileHook` are the only public `dyn` surfaces because Go models exactly these two as an interface and a func value.
- Red flags screened: information leakage — message text lives only at the engine sites (no second copy in docs; the oracle is the test) · split ownership — one logger owner (`RawDB`), one dispatch helper in `src/logger.rs` · two ways to do one task — diagnostics have one rule (installed logger, else `log` facade; the Session 2026-12-18c adapter was dropped as a second way), and `write_to` keeps exactly one snapshot path (flag 0) and one re-open path (flag ≠ 0) · hand-synced list — `EXPECTED_PROVIDED/EXCLUDED` in `tests/reference_surface.rs` are an intentional tripwire against the ledger header and are updated only in T376.
- Recorded deviations (CD-13): UTC timestamps (`DefaultLogger`), unobservable munmap failure (`memmap2` infallible drop), `fatal` exits 1 / `panic` panics only on user invocation (never on engine paths), non-Unix hosts ignore unknown open-flag bits.

### Code quality

- `go_quote_bytes` lives in `src/common/types.rs` beside the other format helpers (single source of truth for `%q`); `go_os`/`go_arch` in `src/os.rs` beside `MAX_MAP_SIZE`.
- `Options` keeps `Debug`/`Clone`; `Debug` becomes manual (prints the logger as set/unset, like the reference `%p`). `RawDB.logger: Option<Arc<dyn Logger>>` so `Default` stays derivable.
- No new dependency; the existing `log` dependency remains the Rust-native default diagnostic channel (CD-14), and the ad-hoc facade call is replaced by the shared dispatch helper.
- Edge cases: a logger that panics inside `fatal`/`panic` (documented, user-invoked); a closed stderr (`let _ = writeln!`, reference parity); `set_write_flag` after `write_to` (applies to the next copy); `open_file` returning a file that is not lockable (the existing `lock_with_timeout` error path applies).

### Test review

```
CODE PATHS                                                      VALUE CARDS
[+] src/logger.rs
  ├── Logger trait (12 methods, is_discard)  [GAP→T371]          protects=send+sync sink contract; fails_when=a method is removed or not Sync;
  │                                                                 why_new=no logger exists; seam=none; no_claim=none beyond protects
  ├── DefaultLogger header/timestamp/debug    [GAP→T371]          protects=`LEVEL: msg`, UTC stamp shape, debug gating; fails_when=header or gate flips;
  │                                                                 why_new=new type; seam=none; no_claim=local-time parity (UTC by CD-13)
  ├── DefaultLogger fatal → exit(1)           [GAP→T371]          protects=exit status 1 after writing; fails_when=return instead of exit;
  │                                                                 why_new=needs subprocess probe; seam=existing env-guarded probe pattern
  └── DefaultLogger panic → panic!(msg)       [GAP→T371]          protects=payload equals message; fails_when=payload gains a prefix
[+] src/db.rs / src/tx.rs / src/bucket.rs
  ├── ~60 reference log sites                 [GAP→T372/T375]     protects=Go-equal level+text for standard script and 2 failure sites;
  │                                                                 fails_when=text drifts or a site is dropped; why_new=oracle `log` mode is the independent
  │                                                                 reference; seam=RecordingLogger (test-only); no_claim=munmap failure (unobservable)
  ├── dispatch → installed logger / log facade [GAP→T371]          protects=target `boltdb` + levels + text reach a capturing backend;
  │                                                                 silent without one; installed logger suppresses the facade;
  │                                                                 fails_when=records carry another target or both channels fire
  ├── discard guard (no formatting)           [GAP→T372]          protects=zero output by default; fails_when=debug formats when discarding
  └── go_quote_bytes / go_os / go_arch        [GAP→T372]          protects=Go %q and GOOS/GOARCH names; fails_when=escaping differs
[+] src/tx.rs write_to
  ├── flag 0 → pinned snapshot (unchanged)    [★★★ EXISTING snapshot tests + T373 byte-equality]
  ├── flag ≠ 0 → re-open with custom_flags    [GAP→T373]          protects=hook sees O_RDONLY|flag, mode 0; output Go-checkable;
  │                                                                 fails_when=snapshot path used or flag ignored
  └── non-Unix ignore                         [GAP→T373]          protects=no error on unknown bits
[+] src/db.rs RawDB::new
  ├── hook set → O_RDWR|O_CREAT / O_RDONLY    [GAP→T374]          protects=reference flags+mode reach the hook; lock still applied
  └── hook unset → OpenOptions (unchanged)    [★★★ EXISTING open tests + T374 byte-identity]

USER FLOWS
[+] Migrate a bbolt user's logging            [GAP→T371/T375]     same lines they saw with DefaultLogger (minus timestamps' zone)
[+] Copy a 100 GB database with O_DIRECT      [GAP→T373]           flag path exercised; alignment by the staging buffer
[+] Hermetic test with an injected opener     [GAP→T374]           failure injection without filesystem

COVERAGE: 3/17 paths tested today (18%)  |  GAPS: 14 (0 E2E, 0 eval)  |  all gaps owned by T371–T375
```

- Regression rule: `write_to` flag 0 and the unset `open_file` path are the existing behaviors at risk; T373/T374 carry byte-identity tests as required proof.
- Performance: debug sites on `put`/`delete` sit on the hot path; the `is_discard()` guard keeps the default path allocation-free, and T376 adds a put-path budget row for the discard logger.
- Oracle: `tests/go/interop/main.go` gains a `log` mode (T375); the Rust `RecordingLogger` output is compared line by line after path normalization.

### Failure modes

| Path | Production failure | Handling | User sees |
|---|---|---|---|
| Open with a logger | lock failure | logged `failed to lock db file…` + `Error::DatabaseLocked` | explicit error and log line |
| Commit with a logger | write error | logged per step + `Error` | explicit error and log line |
| `write_to` flag ≠ 0 | `O_DIRECT` with wrong alignment | `Error::Io(EINVAL)` from the read | explicit error (documented) |
| `open_file` hook | hook returns a non-lockable file | existing lock error path | explicit error |
| DefaultLogger sink | closed stderr | write ignored (reference parity) | silent by design (documented) |

No path is silent without both a test and an error: the only silent case (sink write) is the reference's own behavior and is tested as such.

### NOT in scope

- Surgery, repair, CLI (`cmd/bbolt`, `internal/surgeon`) — non-library packages.
- Local-time timestamps and observable munmap failure — CD-13 deviations.
- Native `tracing` spans (`txid`/`writable`/bucket fields) and a `tracing` dependency — `tracing-log` already routes the facade records as text events; spans need a design across transaction lifetimes and are a documented non-goal of this spec (owner confirmation 2026-12-18e: nothing moves to a follow-up spec). No `env_logger`/`tracing`/`tracing-log` dependency: backends are application-side.

### What already exists

- `src/db.rs:1328` single `log::debug!` (replaced, not duplicated), `src/testing.rs` helpers, `tests/go/interop/main.go` script runner, `tests/options.rs`/`tests/transaction.rs` byte-identity tests, `scripts/check-performance-budget.sh`.

### Worktree parallelization strategy

| Step | Modules touched | Depends on |
|---|---|---|
| T371 Logger surface | `src/logger.rs`, `src/db.rs` (Options/RawDB fields), `src/lib.rs`, `src/testing.rs` | — |
| T372 Diagnostics | `src/db.rs`, `src/tx.rs`, `src/bucket.rs`, `src/common/types.rs`, `src/os.rs`, `Cargo.toml` | T371 |
| T373 Write flag | `src/tx.rs` | T372 (shares `tx.rs`) |
| T374 Open hook | `src/db.rs`, `src/lib.rs` | T371 (shares `db.rs` with T372) |
| T375 Oracle evidence | `tests/go/interop/main.go`, `tests/logger.rs` | T371–T374 |
| T376 Surface/evidence | ledger script, `tests/reference_surface.rs`, `tests/api_surface.rs`, docs, evidence | T371–T375 |
| T377 Closure | `spec.md`, `quickstart.md`, `CHANGELOG.md` | T376 |

Sequential after T371: `Lane Engine: T372 → T373 → T374`, then `T375 → T376 → T377`.

### Implementation Tasks

Synthesized from this review's findings; the authoritative list is `tasks.md` Phase 43 (T371–T377).

- [x] **T371 (P1, human: ~1d / CC: ~20min)** — `src/logger.rs` — Logger trait, DefaultLogger, `Options::logger`, `DB::logger`, `RecordingLogger`
- [x] **T372 (P1, human: ~2d / CC: ~40min)** — engine — reference log sites, `%q`/GOOS/GOARCH helpers, discard guard, facade removal
- [x] **T373 (P1, human: ~1d / CC: ~20min)** — `src/tx.rs` — `Tx::write_flag`/`set_write_flag`, re-open copy path
- [x] **T374 (P1, human: ~4h / CC: ~15min)** — `src/db.rs` — `OpenFileHook`, `Options::open_file`, `open_flags`
- [x] **T375 (P1, human: ~4h / CC: ~15min)** — oracle — `log` mode and line-equality tests
- [x] **T376 (P1, human: ~4h / CC: ~15min)** — surface/evidence — ledger 241/0, contract tests, docs, evidence
- [x] **T377 (P1, human: ~1h / CC: ~10min)** — closure — gate 8, status, full gate

### Decision ledger

| ID | Choice | State | Answer / scope |
|---|---|---|---|
| D1 | Module arrangement | approved | Original arrangement (own `src/logger.rs`) — recommended default, owner's "confirm defaults" |
| D2 | Feature cut | declined | No cut; all 32 symbols are owner-mandated (CD-12) |
| D3 | Logger shape | approved | Shape A: `fmt::Arguments` trait, 6 required + 6 aliases (CD-13 FR-034 exception) |
| D4 | WriteFlag semantics | approved | 0 = snapshot (unchanged); ≠0 = re-open with raw flags through the hook |
| D5 | OpenFile shape | approved | Go-shaped `(path, flags i32, mode u32)` hook + `open_flags` constants |
| D6 | Diagnostics channel | approved | One dispatch rule: installed logger receives everything, otherwise the `log` facade (target `boltdb`); the ad-hoc `log::debug!` is replaced by the shared helper; the `log` dependency is the default channel (CD-14) |
| D7 | Timestamps | approved | UTC, recorded as CD-13 deviation |
| D8 | Evidence | approved | Oracle `log` mode; SC-016 counts unchanged |
| D9 | Rust logger crates | approved | Rust-native (CD-14): unset logger routes to the `log` facade, no adapter type; `env_logger`/`tracing-log`/`log4rs` integrate automatically; native `tracing` spans are a documented non-goal (no follow-up spec) |

Approval readiness: PASS — D1–D8 cite the recommended defaults applied under the owner's standing "confirm defaults" instruction and CD-12; implementation and evidence closure are complete (T371–T377), and gate 8 is ticked.

### Unresolved decisions

None in this review. The six DX friction findings from the 2026-12-11 `/plan-devex-review` (scorecard average 7.25/10 across eight dimensions) were mapped to T285 and T286, both of which are completed in `tasks.md`; no untracked DX findings remain open.

### Completion summary

- Step 0: Scope Challenge — scope accepted as-is (owner-directed addition; no reduction)
- Reality rows: 7/7 tier-1 rows emitted (`premise-table` unverified=0, `already-done` Phase 41/42 at `759d535`, `surface-check` `go doc -all` 122 exports, `binding-decisions` CD-10 superseded by CD-12, `numbers` 209/32 → 241/0, `deferred-asks` surgery/repair/CLI, `pr-count` 1 lane-sequenced PR per task)
- Architecture Review: 1 issue (PCA-008, the 32-symbol gap) — mapped to T371–T376
- Code Quality Review: 0 new issues beyond PCA-008 (FR-034 exception recorded as CD-13)
- Test Review: diagram produced, 14 gaps identified — all owned by T371–T375
- Performance Review: 0 issues; one budget row added (put path with discard logger)
- NOT in scope: written
- What already exists: written
- TODOS.md updates: 0 items proposed
- Failure modes: 0 critical gaps flagged
- Unresolved decisions: 0 in this review
- Outside voice: unavailable — not attempted this run; the two previous runs recorded `custom_provider_requires_model` and an incomplete native fallback
- Parallelization: 2 lanes (Logger, Engine), evidence and closure sequential
- Lake Score: N/A (no completeness-scored questions asked)

## Parity Completion Architecture: CLI Example, Surgery Feature, Fault Injection — PCA-009 (2026-12-18, `$speckit-clarify` + `$plan-eng-review`)

**Trigger.** Owner instruction: "fix all parity-matrix.md gaps not parity, full map to rust ports". `parity-matrix.md` carries 282 reference entry points: 238 with existing Rust evidence and 44 `Excluded` by FR-010 (25 CLI command tests, 3 surgeon, 7 failpoints, 6 dmflakey/robustness, 2 internal helpers, 1 Go harness `TestMain`). Recorded as **PCA-009**: the 100% claim is false while 44 rows have no Rust port.

**CEO review (HOLD SCOPE + owner-directed addition).** `Mode: HOLD SCOPE; approved decisions: CD-15 (owner instruction 2026-12-18f).` Alternatives: keep the 44 excluded (rejected — contradicts the instruction) vs ship a CLI product (rejected — the crate is a library, Constitution II) vs port everything as example/feature/test artifacts (chosen). No new approach decision beyond CD-15.

### Architecture

```
 reference package                 Rust port (Phase 44)                      gate
 ─────────────────────             ───────────────────────────────────────   ──────────────────────────
 cmd/bbolt (Cobra CLI)      ──►    examples/bbolt.rs  (public library only;   tests/cli_parity.rs
                                    info stats dump page page-item buckets     vs Go CLI built from the
                                    keys get pages bench compact check         oracle (stdout/stderr/exit)
                                    inspect version surgery …)
 internal/surgeon           ──►    #[cfg(feature = "surgery")] mod surgery;    tests/surgery.rs (feature)
 internal/common.Page.Dump           raw page access confined here (safe decode); + Go `check` on products
                                    xray::{find_paths_to_key*, dump_page}
 tests/failpoint (gofail)   ──►    cfg(any(test, debug_assertions)) hooks     tests/failpoint.rs
                                    + missing hooks (mlock/munmap/ENOSPC)
 tests/dmflakey, robustness ──►    tests/common/powerfailure.rs: FaultyFile   tests/powerfailure.rs
                                    open-hook harness via Options::open_file;
                                    deterministic faults via debug hooks (bounded adaptation)
 internal/freelist hashmap  ──►    src/freelist.rs unit test (Error::Invalid;  bounded deviation FR-015)
 parity-matrix.md           ──►    tests/parity_contract.rs                   282 mapped / 0 excluded
```

- Two shapes: (A) a shipped `boltdb` CLI binary — rejected: turns the library into a product and widens the public surface; (B) an example binary + an opt-in feature — chosen: same behavior, zero default surface. Depth argument: `surgery` hides every raw-page cast behind one feature-gated module; the default build exposes nothing new.
- Red flags: importable internals — raw page access is reachable only with `--features surgery` (the module is `#[cfg(feature)]`, so the default build fails to import it; `tests/reference_surface.rs` keeps an import-failure probe) · hand-synced list — the matrix is the single source of truth and `tests/parity_contract.rs` derives its counts from the file, never from a second list · two ways to do one task — the example's `surgery` subcommands call `boltdb::surgery` (no second implementation).
- Constitution check: I simplicity — one feature, one example, one harness module; II API — additive, pre-1.0, feature-gated, documented before stabilization; III file format — unchanged, surgery writes the reference layout and every product is Go-`check`ed; IV architecture — `surgery` owns raw pages, `examples/` own command parsing, tests own fault schedules; V test-first — every port red-first with the Go oracle as reference; VI Rust quality — checked byte decoding with no `unsafe` page casts or allowlist entries, no `unwrap`, rustdoc per FR-063; VII docs — rustdoc, `docs/arch.md` section, `quickstart.md` 49–50.

### Test review (value cards)

```
[+] examples/bbolt.rs
  ├── 15 command + usage paths         [GAP→T378]  protects=output/exit code equal to the Go CLI on shared fixtures;
  │                                                  fails_when=text, JSON, or exit code drifts; why_new=no CLI exists;
  │                                                  seam=example binary built by the test; no_claim=flags not exercised by the Go tests
[+] src/surgery.rs (feature)
  ├── 7 repair ops + xray + dump_page  [CLOSED T379] protects=reference semantics; every product Go-`check` clean;
  │                                                  fails_when=a page cast or layout step is wrong; seam=feature flag;
  │                                                  no_claim=products on files the Go surgeon itself rejects
[+] tests/failpoint.rs                 [CLOSED T380] protects=Error::Io or reference recovery, never a panic;
  │                                                  fails_when=a hook is missing or the outcome differs; seam=debug fault hooks
[+] tests/powerfailure.rs              [CLOSED T381] protects=reopen → committed generation → check clean under every
  │                                                  schedule; fails_when=a torn/short write corrupts a meta; seam=open_file hook;
  │                                                  no_claim=real dmflakey timing (deterministic schedules instead)
[+] tests/parity_contract.rs           [CLOSED T383] protects=282 rows, 0 Excluded, every mapping cites an existing
                                                     artifact; fails_when=a row regresses to Excluded or cites a missing fn
COVERAGE: 5/5 new paths tested and closed  |  GAPS: 0  |  owned by T378–T383
```

- Regression rule: the default build must stay byte-identical — T383 proves the feature-less build exposes no new symbol (`tests/reference_surface.rs` import probe) and T384 runs the gate with and without `surgery`.

### Failure modes

| Path | Production failure | Handling | User sees |
|---|---|---|---|
| `examples/bbolt.rs check` | corrupt database | reference error text, exit 1 | explicit output |
| `surgery::copy_page` | source page out of range | `Error::Invalid`, file untouched | explicit error |
| failpoint hook | fault fires mid-commit | `Error::Io`; prior generation intact | explicit error |
| `FaultyFile` schedule (debug-hook faults) | torn meta write | reopen selects the other meta; `check` clean | none (recovered) |

No silent failure without both a test and an error path.

### NOT in scope

- A shipped `boltdb` CLI binary, repair tooling, device-mapper rigs, native `tracing` spans (documented non-goals).

### What already exists

- `cfg(any(test, debug_assertions))` fault hooks (`src/db.rs`, `src/tx.rs`), `Options::open_file` (Phase 43 T374), `tests/common/page_graph.rs`, `tests/examples_contract.rs` (example build/run pattern), `scripts/build-conversion-ledger.py` (mapping validator), the Go oracle harness.

### Worktree parallelization strategy

| Step | Modules touched | Depends on |
|---|---|---|
| T379 surgery feature | `Cargo.toml`, `src/surgery.rs`, `src/lib.rs`, `tests/surgery.rs` | — |
| T378 CLI example | `examples/bbolt.rs`, `tests/cli_parity.rs` | T379 (surgery subcommands) |
| T380 failpoints | `src/db.rs`, `src/tx.rs` (hooks), `tests/failpoint.rs` | Phase 43 T372 (shared files) |
| T381 power loss | `tests/common/powerfailure.rs`, `tests/powerfailure.rs` | Phase 43 T374 |
| T382 helper ports | `src/common/page.rs`, `src/freelist.rs` (tests) | T379 |
| T383 contract/evidence | `parity-matrix.md`, `tests/parity_contract.rs`, docs, evidence | T378–T382 |
| T384 closure | `spec.md`, `quickstart.md`, `CHANGELOG.md` | T383 |

`Lane Surgery: T379 → T378`, `Lane Faults: T380 → T381` (after Phase 43), then `T382 → T383 → T384`.

### Implementation Tasks

Synthesized from this review; the authoritative list is `tasks.md` Phase 44 (T378–T384).

- [x] **T378 (P1, human: ~3d / CC: ~1h)** — `examples/bbolt.rs` — reference CLI commands + `tests/cli_parity.rs`
- [x] **T379 (P1, human: ~3d / CC: ~1h)** — `src/surgery.rs` — opt-in surgery feature + `tests/surgery.rs`
- [x] **T380 (P1, human: ~1d / CC: ~25min)** — hooks — `tests/failpoint.rs`
- [x] **T381 (P1, human: ~2d / CC: ~40min)** — harness — `tests/powerfailure.rs`
- [x] **T382 (P2, human: ~3h / CC: ~10min)** — unit tests — page dump table, hashmap init
- [x] **T383 (P1, human: ~1d / CC: ~30min)** — `tests/parity_contract.rs`, matrix closure, docs, evidence
- [x] **T384 (P1, human: ~1h / CC: ~10min)** — closure

### Decision ledger

| ID | Choice | State | Answer / scope |
|---|---|---|---|
| D10 | Port shape for non-library packages | approved | Example binary + opt-in feature + test harness (CD-15) — recommended default under the owner's standing "confirm defaults" |
| D11 | Raw page access boundary | approved | Only under `surgery`; default build exposes nothing (Constitution II/IV) |
| D12 | Fault injection mechanism | approved | Debug hooks for failpoints and deterministic power-loss write/fsync faults; `open_file` `FaultyFile` records hook flags/mode and schedule metadata (no device-mapper; bounded adaptation because `OpenFileHook` returns `std::fs::File`) |
| D13 | Proof | approved | `tests/parity_contract.rs` + regenerated conversion ledger (282 mapped / 0 excluded) |

Approval readiness: PASS — D10–D13 cite CD-15 and the recommended defaults; implementation and evidence closure are complete (T378–T384), and gate 9 is ticked.

### Unresolved decisions

None in this review.

### Completion summary

- Step 0: Scope Challenge — scope accepted as-is (owner-directed addition)
- Architecture Review: 1 issue (PCA-009) mapped to T378–T383 · Code Quality: 0 new · Test Review: 5 gaps, all owned · Performance: 0
- NOT in scope / What already exists: written · Failure modes: 0 critical gaps · TODOS.md: 0
- Outside voice: unavailable (not attempted; prior runs failed) · Parallelization: 2 lanes, contract/closure sequential
- Lake Score: N/A

## Concurrency Hardening Architecture: Test-Coverage Closure — CRF-001–CRF-009 (2026-12-20)

### Architecture

No engine or public API change. The concurrency model is verified sound: `RawDB.rwlock: Arc<Mutex<()>>` serializes writers; `meta_lock: RwLock<()>` mirrors bbolt `metalock` for reader/writer begin exclusion; `current_mapping: Arc<RwLock<Option<MappingSnapshot>>>` swaps immutable mmap generations; `freelist: Arc<Mutex<Freelist>>` pins reader TxIds; all public handles are `Send + Sync` by construction with zero `unsafe impl`. The documented lock order is `writer → trees → node_arena → meta → {freelist, dataref, file, stats}`.

The remediation adds six integration tests that reach untested concurrent scenarios and records two documentation boundaries:

1. **Shared read-lock + writer rejection** (T385/CRF-001): two read-only opens hold the `fs4` shared lock; a writer open with timeout must be rejected; after drop, writer open succeeds.
2. **Multi-thread cursor traversal** (T386/CRF-002): 16 threads iterate `cursor()` forward and reverse on separate read Tx snapshots while a writer churns; each sweep must be internally consistent.
3. **Close-wait and idempotent-close** (T387/CRF-003): `close_racing_in_flight_view_and_update` holds manual `begin()`/`begin_writable()` transactions while a clone closes: `close()` waits for those active transactions; late callers get `DatabaseNotOpen`; close from two clones is idempotent; no deadlock or panic. The in-flight `view`/`update`/`batch` close race is supplied separately by T392's `close_races_in_flight_view_update_batch`.
4. **Batch + update/view mixing** and **failed writer + readers** (T388/CRF-004/CRF-005): batch coalescing never drops or duplicates writes when concurrent `update`/`view` callers interleave; a rolling-back writer never leaks partial state to concurrent readers.
5. **Structural divergence documentation** (T389/CRF-006–CRF-009): the `Mutex<()>` vs `RWMutex` writer-lock divergence and the Go-reference concurrency-test absence are recorded in `docs/arch.md` and `parity-matrix.md`.

### Test review (value cards)

- T385: proves `fs4` shared/exclusive interplay — the only untested file-lock combination. Value: catches accidental lock-mode regressions.
- T386: proves cursor snapshot reads under concurrent churn — extends `shared_read_handles_allocate_without_race` (which only covers `get`/`for_each`). Value: catches cursor stack/scratch race regressions.
- T387: proves close-waits-for-manual-transactions and idempotent close from two clones — extends the sequential close tests. Value: catches Condvar/wait-order bugs; T392 supplies the in-flight `view`/`update`/`batch` race coverage.
- T388: proves batch + update never lose writes when interleaved and rollback isolation under concurrent readers. Value: catches batch-coalescing vs writer-lock interaction bugs.
- T389: prevents future reviewers from flagging the documented `Mutex` vs `RWMutex` divergence as a defect.

### Failure modes

- False negative risk: tests may pass even with subtle races (timing-dependent). Mitigation: bounded iterations (40 loops) + `cargo nextest` retry + Shuttle DST already covers the pin/snapshot protocol deterministically.
- Platform variance: `fs4` lock semantics differ Windows/Unix; the shared-lock test relies on `lock_shared` which both support. CI matrix (ubuntu/macos/windows) covers this.

### NOT in scope

- No engine source changes (`src/` untouched).
- No Loom or Miri thread-model coverage (Shuttle DST remains the deterministic scheduler).
- No new public API, feature flags, or dependencies.
- No performance benchmark changes.

### Implementation Tasks

Mapped to Phase 45 T385–T390 in `tasks.md`.

### Completion summary

- Architecture Review: 0 issues (test-only) · Code Quality: 0 · Test Review: 5 gaps, all owned (T385–T388) · Performance: 0
- Parallelization: 5 independent lanes (T385–T389 [P]), closure sequential (T390)
- Lake Score: N/A

## Engineering Review Remediation Architecture: Script Argument Contract, Close-Race Coverage, Release Contract Tests and Recovery — ERF-024–ERF-029 (2026-12-20)

### Architecture

No public API, file-format, or transaction behavior change is planned. The 2026-12-20 engineering review of the branch diff (`master...HEAD` at `bc92f3e`, 40 files) accepted four findings and two factual corrections, all in developer/release tooling, tests, and documentation:

1. **`scripts/verify.sh` argument contract** (T391/ERF-024): the dispatcher reads only `$1`, so trailing arguments are ignored and `scripts/verify.sh verus --help` starts `run_verus`. Fix: require exactly one argument and reject trailing arguments with exit 2 before any formal tool runs.
2. **Close race against in-flight helpers** (T392/ERF-025): the Phase 45 close-race test holds manual `begin()`/`begin_writable()` transactions and never races `close()` against `view`/`update`/`batch` loops. The new test targets the window where `DB::view`/`DB::update` check open, `RawTx::load` registers the freelist pin in `begin_read`, and `DB::close` flips `opened` then drains `tx_active`. If the race exposes `InvalidMapping` or a retained pin, the begin/close path is fixed together with the test that proves it (the only conditional `src/` change in this phase).
3. **Release script contract tests** (T393/ERF-026): `scripts/release.sh` is offline-testable as an orchestrator: a temporary git copy plus stubbed `cargo`/`gh`/push and a dummy token exercise help and usage exits, `--version patch|minor|major --dry-run`, the stubbed `--bump patch` flow (bump commit, evidence-refresh commit, annotated tag, notes), and complete old-version replacement in tracked docs.
4. **Release recovery** (T394/ERF-027): the remote-tag preflight fails closed on `git ls-remote` errors before any write, and a `--finish` mode resumes from the push, publish, or GitHub release stage without redoing the bump or evidence refresh.
5. **Documentation facts** (T395/ERF-028–ERF-029): T377 names the retired `--oracle` flag; the Phase 45 plan text says five tests while six were added.

### Test review (value cards)

- T391: protects `verify.sh` rejects trailing args and never starts Verus/TLA/Kani from `verus --help`; fails when `$2+` is ignored. Value: restores the documented script convention.
- T392: protects `close()` racing in-flight `view`/`update`/`batch` leaves the DB consistent with no panic, hang, or leaked pin; fails when the check-then-act window returns `InvalidMapping` or retains a pin. Value: supplies the in-flight helper race coverage for CRF-003; T387 covers the manual transactions.
- T393: protects the `release.sh` bump/changelog/evidence/tag/notes pipeline offline; fails when semver math, CHANGELOG roll, version replacement, or notes extraction regresses. Value: guards the irreversible release workflow in CI.
- T394: protects the fail-closed remote-tag preflight and `--finish` resume; fails when `ls-remote` errors are swallowed or resume repeats the bump. Value: bounded recovery for partial failures.
- T395: doc-only; no runtime test.

### Failure modes

- Close race consequence (`InvalidMapping` or retained freelist pin) is verified by T392's test before and after the engine fix; users get a deterministic `DatabaseNotOpen` after close.
- Release partial failure (publish or `gh release create` fails after tag push) is detected and recovered by `--finish`, verified with stubbed failure injection in T393.
- Offline or flaky origin preflight fails closed at `git ls-remote`; no commit or tag is written before it passes.

### NOT in scope

- No public API, file-format, transaction, or performance change.
- No live crates.io or GitHub publish in tests (stubbed binaries only).
- No product-direction change; design and CEO reviews do not apply to this developer-tooling diff.

### Implementation Tasks

Mapped to Phase 46 T391–T396 in `tasks.md`.

### Completion summary

- Step 0: Scope Challenge — scope accepted as-is; structure confirmed (40 files, 0 new classes/services) · Reality rows 7/7 complete
- Architecture Review: 1 issue (ERF-027) · Code Quality: 1 issue (ERF-024) + 2 factual corrections (ERF-028, ERF-029) · Test Review: 7 gaps (ERF-025, ERF-026 critical) · Performance: 0
- NOT in scope / What already exists: written · Failure modes: 0 critical gaps · TODOS.md: 0
- Outside voice: unavailable (`CODEX_MODEL_POLICY: custom_provider_model_not_tier`, no Codex call; native fallback unavailable) · Parallelization: 4 lanes (T391, T392, T393 → T394, T395) then T396 closure
- Lake Score: 4/4 = 100%

## GSTACK REVIEW REPORT

**Status note (2026-12-18):** PCA-001–PCA-007 were resolved by T356–T370. PCA-008 (32 formerly excluded library symbols) is closed by Phase 43 (T371–T377), and PCA-009 (44 formerly excluded non-library entry points) is closed by Phase 44 (T378–T384). Closure gates 8–9 are ticked, the evidence bundle is bound to the committed implementation revision, and the CER-005 freshness guard passes — see `spec.md` "Remediation status (2026-12-18 — closed)".

| Review | Trigger | Why | Runs | Status | Findings |
|--------|---------|-----|------|--------|----------|
| CEO Review | `/plan-ceo-review` | Scope & strategy | 3 | CLEAR | mode: HOLD SCOPE, 0 critical gaps; owner-directed Phase 42 (30 symbols), Phase 43 (32 symbols, CD-12), and Phase 44 (44 non-library entry points, CD-15) |
| Outside Review | claude-code (403) → codex/deepseek-v4-pro | Independent 2nd opinion | 1 | RESOLVED (findings fixed) | 2026-12-20: claude-code failed (403 access to model denied); codex via deepseek-v4-pro reviewed the Phase 48/49 working-tree diff — VERDICT: FINDINGS (2×P1, 1×P2,1×P3); all four findings fixed and re-verified (fail-closed negative matrix + full 606-test suite) |
| Eng Review | `/plan-eng-review` | Architecture & tests (required) | 8 | RESOLVED | 9 issues total (PCA-001–PCA-009), 0 critical gaps; PCA-001–007 resolved by Phase 41/42; PCA-008 closed by Phase 43 and PCA-009 closed by Phase 44; closure gates 8–9 ticked |
| Design Review | `/plan-design-review` | UI/UX gaps | 0 | — | — |
| DX Review | `/plan-devex-review` | Developer experience gaps | 1 | RESOLVED | scorecard average 7.25/10 (8 dimensions); 6 friction findings mapped to T285 and T286, both completed |
| Code Review | `/review` + `/speckit-analyze` | Pre-landing diff & cross-artifact audit | 2 | RESOLVED | 2026-12-20 native runs: 0 critical; 6 findings tracked as CF-50–CF-55 → T438–T443, all remediated in Phase 49; skip-hole and marker integrity verified safe |
| Pre-Landing Evidence Review | `/speckit-analyze` + `/review` | Evidence binding and dirty-tree integrity | 1 | RESOLVED | 2026-12-22: EVR-001/EVR-002 (EVR-D1/D2) tracked as Phase 50 T444–T447; implementation commit landed first, evidence-only commit binds the manifest, report, fuzz/Kani/performance markers, and traceability rows to it; dirty-tree writer/validator refusal probes pass |
| Post-Closure Verification | native `/speckit-analyze` audit of the landed tree | Residual parity audit after closure | 1 | RESOLVED | 2026-12-25: evidence gates re-verified on the clean tree (`31a46f8`); two residual gaps tracked as PCV-001 (`inspect` name encoding versus Go `encoding/json`) and PCV-002 (release-contract failure diagnostics) → Phase 51 T448–T450; no file-format, transaction, or signature change. Code review of the Phase 51 commits (`4cd8c9d`, `aa9123e`): 0 defects, PCV-003–PCV-006 recorded (one style nit and a CLI-versus-library agreement probe → T451/T452, both landed; PCV-004 withdrawn on re-inspection; the Go toolchain note accepted with manifest evidence). |

**OUTSIDE COVERAGE:** closed 2026-12-20 with a scope limitation — claude-code failed (403 access to model denied); codex via deepseek-v4-pro completed the review scoped to the Phase 48/49 working-tree diff (branch commits excluded: the provider rejects prompts over its 1M-character cap). VERDICT: FINDINGS (2×P1, 1×P2,1×P3); every finding was fixed and verified by the fail-closed validator negative matrix and the full 606-test suite. The 2026-12-17/18 reviews remain recorded as missing coverage.

**VERDICT:** CEO CLEARED; eng review closed — PCA-008 and PCA-009 are closed in Phase 43 (T371–T377) and Phase 44 (T378–T384), the evidence bundle is bound to the committed implementation revision, and closure gates 8–9 are ticked. DX review closed — the six 2026-12-11 friction findings (scorecard average 7.25/10) were mapped to T285 and T286, both completed; no untracked DX findings remain open. The 2026-12-20 native pre-landing review found 0 critical defects; its six follow-up findings (CF-50–CF-55) were remediated in Phase 49 (T438–T443), and the codex/deepseek outside review's four findings (2×P1, 1×P2, 1×P3) were fixed and re-verified — see spec.md "Review Findings (2026-12-20)". The 2026-12-22 pre-landing evidence review closed in Phase 50 (T444–T447): implementation and evidence-only commits are separated, evidence is bound to implementation revision `1990eb1`, and the writer/validator dirty-tree guards pass their negative probes. The 2026-12-25 post-closure verification closed two residual gaps in Phase 51 (T448–T450): `inspect` names now encode like the reference `encoding/json`, and the release skip-push contract names its failing stage. Its code review's follow-ups (PCV-003–PCV-005) land as T451/T452 before the evidence-only commit.

NO UNRESOLVED DECISIONS

### Phase 53
Enforce the 0.0.2 floor at release entry, preserving the normal bump and retry protocol. Document owned copies for callers retaining data across handle mutation. Reject extending lifetimes through unsafe code. Collect observations at the Rust and Go execution boundaries and compare normalized outputs independently of suite status. Keep report generation separate from release consumption to avoid a circular dependency.

The file migration smoke test builds the same client against the released tag
and candidate sources. Alternate writes on a single file, verify nested
sequence and overflow values on every reopen, then run the Go structural
checker and write through bbolt before both Rust clients read again.

The v0.0.1 and candidate scan probes each returned 1,000 ordered keys.
Quick measurements flagged the mapped scan. Keep the positioning mutex and
borrow bounds, advance within the current immutable leaf under one guard,
and use the scratch path only for potentially destructive branch traversal.
Keep the writable deletion protocol unchanged. Test initial positioning,
direction changes, exhaustion and zero allocation before repeating Criterion.

The leaf-step change alone left scan time above budget. A local sample found
repeated PageHeader decoding per record. MappedPage already validates and
owns an immutable header, so reuse its count when decoding a leaf slot.
Keep the raw-byte entry point for checks, surgery and Kani. Both entry
points must share index, span and flag validation. Test malformed spans
and out-of-range slots using the existing mapped page regressions.

### Phase 54 — compare callbacks and transaction outcomes

The generators inferred error cases from names. This incorrectly demands
errors for successful read-only checks and iteration. Select represented
comparators in one shared function. Exercise callbacks on each engine
independently. Compare observed callback order, rollback visibility,
managed completion rejection, transaction state and check results. Only
the exact bbolt managed panic and Rust TxManaged represent the same denied
operation. Unrelated panics, swallowed sentinels and missing observations
must fail. No public API or page format changes. Test classification and
negative controls first, then run both engines and both unfiltered profiles.

### Phase 55

Use separate paths and independent metadata edits. Check typed errors before normalizing them. Preserve the complete rejected file for byte comparison.

The 128 KiB reopen failed at the old 64 KiB probe ceiling. Match bbolt
getPageSizeFromSecondMeta through 16 MiB and retain the 512 B extension
and explicit size. Read only the two fixed metadata prefixes after checking
that two complete pages fit. A full maximum-size prefix would allocate
32 MiB even for ordinary opens. Use the validated copies for both selection
and the cached slots to avoid a second read. Preserve error precedence,
the highest valid txid and the high-water check. Cover a damaged primary
with live data and verify the probe bounds with Kani.

### Phase 56

Keep input discovery separate from generation publication. Check cursor answers by ordered set membership independently of the leaf scan. Pin every executable configuration to its clean run and each defect to its named invariant.

### Phase 57

Use a Go test overlay in the pinned package and a private Rust test module. Share only operation inputs, never expected outputs. Keep production types private. Check pending IDs during reload and use checked arithmetic for reader gaps. Model both boundaries and retain regression tests. No file format or public API change.

Reuse the parity build lock for readers. A shared lock guards CLI execution
without serializing independent readers or hiding missing binaries with retries.

### Phase 58

Use the package overlay and private Rust tests to call the existing statistics
methods. Bind the input vectors to the pinned cases, verify field counts and
reject incomplete traces. No new public methods or file changes are needed.

### Phase 59

Use private test adapters and the pinned Go overlay for node operations.
A round trip alone can hide a shared encoder/decoder bug, so compare the
serialized page bytes too. No public API, storage or model change.

### Phase 60

Follow bbolt's safelyCall and trySolo. Move the failed closure via the existing
per-caller channel so captured state survives. Cloning it could reset state.
Catch unwinding only around grouped callbacks and roll back before notifying
the submitter. Check caller identity in BoltBatch. No API or format change.

### Phase 61

Use independent databases per scenario and private mapping inspection.
Observe the Rust owned mapping as one resource corresponding to bbolt's
data pointer and backing slice. Commit the pending writer after close starts,
since rolling it back alone would miss commit failures. No API change.

### Phase 62

Share deterministic inputs across private Go and Rust tests. The shorter
durability test cannot establish the full 10,000-commit workload. Run that
workload in the paired gate. Compare independent enumerations with the
generated keys and with each other. Use distinct source and destination data
to detect accidental replacement. Keep the public API and format unchanged.

### Phase 63

Generate temporary bbolt files and copy before observing or repairing them.
Sharing input bytes keeps page IDs meaningful across engines. Never pass Go
diagnostics to Rust. Select the middle leaf deterministically for row 245.
Exercise the existing opt-in surgery feature with no public API change.

### Phase 64

Select physical slots explicitly when encoding exports. Reuse one page
buffer. The live database still publishes to the inactive slot. Merely
accepting both orders on read cannot establish byte compatibility. Compare
full exports from identical Go inputs at two successive transactions and
check the slot rule for both parities in the bounded model.

### Phase 65

Use the same two-generation database for both read-only recovery probes.
Hold one Rust write lock and issue independent second opens in Go and Rust
child processes. Require an explicit timeout response from each process.
Check the released path to rule out a generally inaccessible file.

### Phase 66
Use a shared input file and separate Go and Rust processes. Keep the model
solely in the Rust test. Hash complete framed observations by checkpoint to
bound report size. Reject synthetic success counts and replay with one side
missing or changed. Run smoke inputs in normal tests and full counts in pairs.

### Phase 67
Use Go overlay tests and a test-only transaction adapter. Share only the seed-42 key permutation. Inspect actual committed pages and pinned values. No API or format changes.

### Phase 68
Use disposable files, bound growth loops, and compare errors and observable thresholds. Preserve any differing results.

### Phase 69
Move consecutive prefixes out of a single owning iterator. Copying then
shrinking each suffix still moves quadratically many entries. Keep the
single-node fast path, existing threshold rules and parent updates. Test
capacity and all payloads on a small split, compare full storage fixtures,
model the partition transition, and rerun both test profiles.

### Phase 70
Use pinned gofail in a temporary module copy and existing debug-only hooks in separate Rust processes. Keep errors and recovery independent.

### Phase 71
Reproduce the short retry file with a real resize error. Change only mapping capacity on growth. Compare complete files and rerun mapping, recovery, export and storage tests.

### Phase 72
Generate shared offsets and masks. Compare each engine independently with the fixture before hashing framed recovery events.

### Phase 73
Separate the sorted multiset operation from freelist set normalization. Run an internal/common Go overlay and Rust surgery adapter. Keep corrupt headers rejected.

### Phase 74
Run independent goroutines and scoped Rust threads. Use deterministic inputs, explicit acquisition and completion, and compare actual data in worker order.

### Phase 75
Use the pinned gofail copy, a synchronous key mutation at its existing hook, and per-database Rust fault hooks. Preserve ordered IDs and error phases.

### Phase 76
Run volume cases sequentially with optimized test code, remove disposable databases after close, and report thresholds alongside local sizes. Disable data sync only for throughput workloads, never for crash tests.

### Phase 77
Test an allocation crossing a small custom threshold before changing build_mapping. Compare actual file lengths, capacity and maximum-size errors.

### Phase 78
Qualify TestMain by source path. Use a one-shot writer barrier and separate engine files for remap. A timeout alone is never successful completion.

### Phase 79
Exercise deletion across several levels, locate the surviving root and normalize it before the existing inline decision. Check the empty tree and old reader after commit.

### Phase 80
Add a Unix-only comparison on isolated files. Do not modify the reference source or infer a passing result from an upstream skip.

### Phase 81
Use a temporary pinned Go test overlay and existing Rust debug hooks.
Use independent, path-qualified Linux TestMain runs to avoid name
collisions. Record functional adaptations separately from native
observations. No change to on-disk format, public API or release policy.

### Phase 82
Use a diskless guest to isolate device mapper. Drive the Rust filesystem
operations and CLI using the pinned Go workload controller. Collect
per-subtest observations, including errors and actual integrity checks.
Avoid changes to production hooks or privileged operations on the host.

### Phase 83
Check the pinned Git object directly. Preserve numbered and supplemental
identities in the CSV so a supplemental probe cannot silently fill a gap.

### Phase 84
Check the external Rust form of every provided ledger row. Reference public
snapshot fields directly, instantiate generic methods with caller types and
exercise both halves of paired accessors. Keep signature and behavior tests
separate. Export the engine's existing default fill constant. Replace ambient
drop-write controls with an explicit, in-memory test schedule on one handle.
Check evidence provenance independently using temporary Git repositories.

### Phases 85–86
Exercise both the initial unmap fault and live-handle close, keep the
upstream skip separate from descriptor rejection and model clean retry.
Validate all events against fixed per-engine requirements for the two
approved differences, with digest and type checks. Recheck the validation
bundle with a clean implementation snapshot. Preserve historical weekly
records under the digest format used when they ran.

### Phase 87 — offline release and evidence provenance (T463–T465)

A version-only bump preserves the guarded inputs. Validate before mutation,
refresh metadata without regenerating datasets or downloading Go sources,
then validate again. Keep the registry stub isolated. Give temporary release
repositories read access to historical objects through Git alternates.
Reject missing historical commits and require v2 on current fuzz evidence.
Exercise offline bump, both resume paths, invalid digest versions and missing
history before both full test profiles. No storage, API or format changes.

### Phases 88–96 — T466–T474

Replace predictable staging with exclusive same-directory creation and scoped
cleanup. Preserve the public API and wire format. Borrow pinned mapping chunks,
serialize the snapshot's own freelist mode and pass each source entry to the
destination immediately. Avoid retaining a second complete source image.
Use the same map options on growth. Keep Go runtime profiling outside Rust
and diagnose unsupported switches. Run red regressions before each change,
then TLC positive/negative controls and release verification. Keep the two
Phase 86 engine-specific expectations unchanged.

### Phases 97–99 — T537–T540

Carry mapped traversal errors separately from exhaustion, validate element
ranges in the checker and stream through checked iteration. Avoid a full
source pre-copy or relying on a destination check to prove completeness.
Add source corruption tests before changing production code. Model read
failure independently of successful EOF, including a mutation that drops
the unread suffix. Run the release gate on clean guarded inputs.

### Phase 100 — targeted mutation controls

Use a temporary local clone pinned to HEAD and an isolated Cargo target
directory for the three Phase 100 mutations. Require named assertion
failures, run the unmodified controls before and after, and run the guard
in release-gate before evidence generation. The existing TLC matrix guards
the model independently. Keep generated artifacts and normal source
untouched. Check strict evidence and the release dry run separately.

### Phase 101 — checkout-dependent mutation checks

Use the pinned cargo-mutants campaign for the score. Run its weekly
revision contract in the original checkout first, without copying Git
metadata to mutable scratch workers. Exercise baseline failures with a
disposable runner fixture and verify one real shard. Use a separate Gamma
entry point for instrumented analysis and check a known cursor mutation.

### Phase 102 — baseline timing and complete results

Supersede the CD-5 fixed 120-second limit for normal campaigns. Measure
the unmutated suite first. Set the per-mutant timeout to twice the measured
duration with a 120-second floor. Keep the fixed limit available for
historical comparisons. Reject failed baselines and partial results before
scoring. Exercise generation and replay separately from the stored corpus.

### Phase 103 — controlled experiments

Reproduce reported mutation survivors first. Run the same mutation sites
against small Rust tests in the library binary, measure cold and warm
runs, and check the actual selected population. Use a separate report
directory per module. Merge completed scheduling hints without replacing
other modules. Keep the pinned cargo-mutants budgets and release suite.

### Phase 104 — executable equivalence review

Use executable domain checks with source fingerprints for the reviewed
assumptions. Keep Gamma reports intact and write the classification beside
them. Reject stale source, altered operations and failed checks before
promoting hints. No changes to storage, API or production error handling.

### Phase 105 — targeted storage checks

Reuse existing Rust unit and transaction integration tests with bounded
Gamma workers. Check exact operator locations and killing tests before
publishing hints. Measure separately from the original feedback loop.
No production or format changes.

### Phase 106 — measure build cost separately

Compare a small shard using the full test selection against historical
per-phase timings. Use isolated output. Strip debug symbols in test builds
without disabling assertions. Keep checkout preflight and budget intact.

### Phase 107 — read-only progress and constructor controls

Reuse assignment and baseline checks for the live JSON snapshot. Defer
cross-file and completeness checks to final validation. Use a disposable
copy for constructor probes. Never merge its outcomes into release evidence.

### Phase 108 — opposite backend control

A single production default would make one replacement equivalent and
silently choose a backend. In a temporary source copy only, supply a test
Default selecting the opposite constructor per run. Require the exact
cargo-mutants replacement, clean baseline and named assertion failure.

### Phases 109–118 — CI and production qualification

Keep quick local feedback and separate expensive work by event. Require
an explicit candidate decision before publication because independent
jobs may fail after a release job succeeds. Retain raw results and the
existing report schema. No change to storage, API or version.

| Event | Required scope (target design) |
|---|---|
| Local | Format, lint, relevant tests and focused mutation |
| PR | Existing platform matrix and integrated checks, traceability, changed-module mutation, paired-output and workflow contracts |
| Merge | PR scope plus full compatibility, proofs and Miri |
| Nightly | Extended DST, replay, faults, sanitizers and fuzz |
| Weekly | Complete mutation campaigns, extended fuzz and sustained workloads |
| Candidate dispatch | All release checks, pinned oracle, complete mutation budget, Miri, ASan, extended fuzz and validated evidence for the candidate |
| Tag | Verify previously approved candidate identity and rerun release checks |
| Production | Candidate PASS plus target workload, migration, restore and canary evidence |

Use explicit dependencies or verified candidate-bound results for each
required job. Test the event graph for skipped dependencies, failed matrix
legs, cancellation and absent artifacts. A job name found in YAML cannot
prove execution. Require a successful platform-specific replacement for
any unsupported test. Preserve Windows coverage of copy, locking and
backup isolation. Run negative controls before wiring each new guard.
Treat the existing weekly schedule as weekly only. Distinguish integrated
short fuzz from standalone extended jobs. Keep incremental selections out
of full campaign scores. See tasks.md for implementation status.

### Phase 119 — Cargo artifact checks

Add a PR and candidate crate job before the release decision. Build a
verified archive in a fresh target directory. Resolve the extracted
package from a separate Cargo project with no workspace inheritance.
Exercise both feature sets and compare public APIs to the published
baseline. Recheck the exact clean candidate with Cargo dry-run. Keep
deployment canaries downstream of package qualification.

T568 uses the Windows-only safe file-guard range API on 64-bit targets.
Lock lifetime follows the OS file handle including snapshot leases.
Avoid direct Win32 calls and retain the four audited boundaries. Keep
the failing Windows tests enabled and run them unchanged on Windows CI.

#### Interpreting the Phase 111 witnesses

Each invariants.csv model name selects verify/specs/Bolt<model>.tla
and its matching .cfg. The configuration and the finite domains in the
model are the authoritative bounds. For example, Commit and Btree have
four pages, two readers, two keys and transaction IDs through three.
The defect is expected to violate the specific invariant in outcomes.json.
Check the positive TLC run and the injected violation, then inspect both
Rust test outcomes and the independent pinned case in the release report.
INV-10 uses separate engine assertions for remapping. The Rust-specific
lifetime requirement is covered by snapshot reads after a remap.

These observations assume the documented OS lock, mapping and durability
contracts. They cannot establish physical device behavior, allocator
safety under arbitrary inputs or every concurrent schedule. Use the Linux
guest controls for ext4 and XFS, the platform CI legs for lock and mapping
behavior, and Kani, Verus, Miri, ASan and extended fuzz for their respective
scopes. Trace replay currently links only managed-clone commit and rollback
to concrete operations. Other defect cases provide model evidence only.

### Phase 120

Use Python standard-library gzip for portable, deterministic storage.
Git LFS would require a separate service and client. Keep ordinary JSON
for run-local tooling and a stdout reader for external consumers. Test
byte identity, reproducibility, interrupted publication, corrupt input,
refresh, ledger reconciliation and release resume from a fresh checkout.
