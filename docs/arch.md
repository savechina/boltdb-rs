# Global Architecture Design Record (ADR)

**Status**: Current global architecture design record for the `boltdb-rs` crate. It combines the primary architecture decision records (ADR) with the implementation architecture guide. Updated 2026-12-19.
**Reference**: etcd-io/bbolt v1.4.0, commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`.

## How to read this document

- **Part I, Primary design records (ADR)** explains the key choices, why they were made, what was rejected, and what each choice constrains. Read this first if you are evaluating or changing the architecture.
- **Part II, Current architecture guide** explains the current module map, storage layout, commit path, allocation/recovery, concurrency, diagnostics, and verification implementation. Section numbers `§4`, `§5`, `§7a`, and `§7b` are stable references used by specifications and tests.
- **Part III, Superseded decisions** records directions that are no longer current so they are not accidentally reintroduced.
- For the complete normative contract, follow the references in each ADR. This record explains **how and why**; it does not replace the normative specification, API contract, file-format contract, or data model.

## Authority

[`docs/arch.md`](arch.md) and [`contracts/file-format.md`](specs/001-bolt-foundation/contracts/file-format.md) are the north-star architecture references. This document is the global architecture design record and implementation guide.

- [`spec.md`](specs/001-bolt-foundation/spec.md) defines behavior and requirements (WHAT).
- [`api-contract.md`](specs/001-bolt-foundation/api-contract.md) defines the normative public API boundary.
- [`contracts/file-format.md`](specs/001-bolt-foundation/contracts/file-format.md) defines the normative durable byte layout.
- [`data-model.md`](specs/001-bolt-foundation/data-model.md) defines durable/runtime state entities and struct lifecycle.
- [`verification.md`](verification.md) defines the command-level verification ladder and invariant ownership.
- [`migration.md`](migration.md) defines Go bbolt API and durability migration notes.
- [`unsafe.md`](unsafe.md) records the four-site unsafe inventory and invariants.
- **`docs/arch.md` (this file)** is the global architecture design record (HOW and WHY): primary decisions, rejected alternatives, module ownership, transaction/commit flow, allocation/recovery, concurrency, arena, diagnostics, and the crate-backed unsafe boundary.

This record explains how internals realize the normative inputs and **MUST NOT contradict or redefine** them. For behavior, API, or byte-format questions, the normative inputs win until a change is recorded in both places. This document satisfies FR-022 / SC-009 and is kept in sync through the quality gates.

## Part I: Primary design records (ADR)

The index below lists the primary architecture decisions for the current 001-bolt-foundation implementation. Decision IDs from the source specification are retained for traceability (`Dn`, `EDn`, `CDn`, `PCAn`); the ADR is the single readable summary of the current decision.

### Decision index

| ADR | Status | Decision | Source decision trail |
|---|---|---|---|
| [ADR-001](#adr-001-pin-compatibility-to-bbolt-v140) | Accepted | Pin compatibility to bbolt v1.4.0 and prove it through a versioned oracle and ledger. | D1, CD-9, CD-15; research §4, §20 |
| [ADR-002](#adr-002-single-file-paged-btree-with-copy-on-write) | Accepted | Use the bbolt single-file, paged B+tree, dual-meta, copy-on-write layout. | FR-002, FR-016; research §4, §17; file-format |
| [ADR-003](#adr-003-rust-native-ownership-and-concrete-public-api) | Accepted | Use concrete public types, a generational node arena, one private spill seam, and runtime read-only checks. | FR-031, FR-032, FR-034, FR-040; research §1, §12–§17 |
| [ADR-004](#adr-004-default-zero-copy-mapping-snapshots) | Accepted | Make immutable `Arc<Mmap>` snapshots the default read path, with replacement remap independent of old readers. | FR-033, FR-043–FR-046; research §18–§19 |
| [ADR-005](#adr-005-safe-decoding-and-a-minimal-unsafe-boundary) | Accepted | Decode durable bytes with checked little-endian readers and confine crate `unsafe` to four documented sites. | FR-045; research §6, §13, §19; `unsafe.md` |
| [ADR-006](#adr-006-commit-ordering-and-durability) | Accepted | Sync data/freelist before metadata, write the non-active physical meta slot, and preserve the previous generation on failure. | FR-003, FR-008, FR-019, FR-046; research §22.7, §22.17 |
| [ADR-007](#adr-007-freelist-release-and-reader-pin-model) | Accepted | Track pending pages by transaction id, release them only past open readers, and pin snapshots atomically with `meta_lock`. | FR-006, FR-007, FR-043; research §24.1–§24.2 |
| [ADR-008](#adr-008-concurrency-teardown-and-lock-ordering) | Accepted | Serialize writes, allow concurrent readers, share handles safely with `Arc`/`parking_lot`, and use a documented lock order. | FR-018, FR-032, FR-039; research §2, §3, §14 |
| [ADR-009](#adr-009-complete-pinned-public-surface-and-recorded-deviations) | Accepted | Provide the complete pinned bbolt library surface, with explicit Rust-native adaptations and bounded deviations. | CD-7–CD-15; research §7, §8, §25 |
| [ADR-010](#adr-010-diagnostics-logging-cli-surgery-and-fault-boundaries) | Accepted | Keep diagnostics and logging in the library, expose the CLI only as an example, gate surgery behind a feature, and confine faults to debug/test hooks. | CD-11–CD-15; PCA-008, PCA-009 |
| [ADR-011](#adr-011-layered-verification-and-revision-bound-evidence) | Accepted | Verify with layered proofs, models, differential tests, fuzzing, and a revision-bound evidence bundle; measure performance last. | FR-024, FR-025, FR-044–FR-063; research §9, §20–§24 |
| [ADR-012](#adr-012-dependencies-constants-and-panic-policy) | Accepted | Use always-on verified crates, centralized format constants, safe checked codecs, and panic-free expected failure paths. | FR-015, FR-039, FR-045; ED9, ED10, D9–D11 |
| [ADR-013](#adr-013-package-identity-and-release-engineering) | Accepted | Publish as `boltdb-rs` with import path `boltdb`, keep version `0.0.1`, and gate packaging and release metadata. | FR-057, FR-060; CD-6; research §10, §20.1 |

### ADR-001: Pin compatibility to bbolt v1.4.0

- **Status**: Accepted. Pinned by D1; completed by CD-15.
- **Decision**: Acceptance is tied to etcd-io/bbolt v1.4.0 at commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`. The compatibility claim covers the pinned library surface and file format, not bbolt `main`, later releases, or unreleased API. The current completion record is 241 exported library symbols provided and 282 parity entry points mapped, with zero excluded rows.
- **Why**: A fixed revision makes byte layout, error kinds, limits, and commit behavior reproducible. Checked-in fixtures prove that Go-written files open in Rust and Rust-written files open in Go without requiring every test to rebuild Go.
- **Alternatives rejected**: tracking upstream `HEAD` (acceptance would change without review); Rust-only fixtures (cannot prove old bbolt files remain readable); an unversioned local bbolt path as the only source of truth (not reproducible in review or CI).
- **Consequences**: fixtures live under `tests/fixtures/bbolt/v1.4.0/`; the parity matrix and conversion ledger are checked artifacts; reference changes require an explicit compatibility review; platform support is limited to 64-bit little-endian Linux, macOS, and Windows until fixtures and tests cover another target.
- **Sources**: [spec.md](specs/001-bolt-foundation/spec.md) D1 and decision records; [research.md](specs/001-bolt-foundation/research.md) §4, §20; [contracts/reference-symbols.md](specs/001-bolt-foundation/contracts/reference-symbols.md); `parity-matrix.md`.

### ADR-002: Single-file paged B+tree with copy-on-write

- **Status**: Accepted. Engine architecture defined 2026-12-02; format implementation remains normative.
- **Decision**: A database is one file divided into little-endian pages. Pages 0 and 1 are duplicate meta pages; data pages are branch or leaf nodes of a B+tree; bucket headers, inline buckets, freelists, and overflow pages use the bbolt v1.4.0 layout. Writes allocate new pages and copy changed paths; a commit publishes a new metadata generation instead of modifying live pages in place. The file does not shrink when records are deleted; freed pages return to the freelist for reuse.
- **Why**: This is the durable contract the crate must preserve. Copy-on-write gives readers stable snapshots while a single writer builds the next generation. A B+tree provides ordered traversal and range scans with bounded tree depth.
- **Alternatives rejected**: an in-memory `BTreeMap` staging store (does not satisfy the engine architecture or durable behavior); a new portable or append-only file encoding (breaks bbolt compatibility); rewriting the format for Rust convenience (violates the compatibility contract).
- **Consequences**: [`contracts/file-format.md`](specs/001-bolt-foundation/contracts/file-format.md) owns every byte offset and flag; format constants live in one module and are compile-time pinned; every file-format change requires byte-level fixtures and compatibility review; page allocation must free replaced pages exactly once.
- **Sources**: [spec.md](specs/001-bolt-foundation/spec.md) FR-002, FR-004, FR-009, FR-016; [research.md](specs/001-bolt-foundation/research.md) §4, §17; [plan.md](specs/001-bolt-foundation/plan.md) "Complete B+tree Engine Architecture"; [contracts/btree-engine.md](specs/001-bolt-foundation/contracts/btree-engine.md).

### ADR-003: Rust-native ownership and concrete public API

- **Status**: Accepted. The earlier layered-trait design is superseded.
- **Decision**: The public API consists of concrete structs (`DB`, `Tx`, `Bucket`, `Cursor`, `Entry`) with inherent `&self` methods and runtime read-only checks. `DB` is `Clone + Send + Sync`; transaction handles are `Arc`-shared and `Send + Sync`, bounded by the transaction lifetime, and detect stale use after the transaction ends. Internally, `RawDB` and `RawTx` own state behind `parking_lot` locks; writes are staged in owned buffers; live tree nodes use a transaction-scoped hand-written generational `NodeArena` with `NodeId { index, generation }`; pages are materialized lazily; and one private `SpillSink` seam owns the commit spill boundary. The only public `dyn` extension points are `Logger` and `OpenFileHook`, matching the two Go extension shapes (CD-13).
- **Why**: The crate has one file backend and no multi-backend or multi-handle extension requirement. Ownership primitives, not a trait ecosystem, provide soundness. A generational arena gives stable parent/child links and stale-handle detection without raw pointers. Lazy materialization keeps read cost proportional to touched pages instead of database size.
- **Alternatives rejected**: the bbolt-rs layered sealed-trait design with `*IApi` traits and read/write trait splits (over-engineered for one backend); open public extension traits (no consumer); `Rc<RefCell<Node>>` graphs (not `Send`, runtime borrow failures, cycles); `&'tx Tx` stack borrows (block consuming `commit(self)` with live handles); compile-time read-only type-state (deferred additive enhancement).
- **Consequences**: handles are cheap `Arc` clones; bucket/cursor handles become stale after transaction end; `DB` clones share close state; no sealing machinery is needed; only `Logger` and `OpenFileHook` may use public trait objects; module boundaries own operations rather than trait layers. `NodeArena` stays hand-written until lifecycle, performance, or maintenance pressure justifies a generation-native dependency.
- **Sources**: [research.md](specs/001-bolt-foundation/research.md) §1, §12, §14–§17; [spec.md](specs/001-bolt-foundation/spec.md) FR-031, FR-032, FR-034, FR-040; [data-model.md](specs/001-bolt-foundation/data-model.md); [api-contract.md](specs/001-bolt-foundation/api-contract.md).

### ADR-004: Default zero-copy mapping snapshots

- **Status**: Accepted. Supersedes the earlier held-read-guard design (P5b) and map-staging read path.
- **Decision**: `RawDB` stores the current mapping as `MappingSnapshot(Arc<Mmap>)` behind a short-lived lock. A read transaction clones the snapshot at begin and keeps it for its lifetime. Read cursors and `get` decode branch/leaf bytes directly into `&'tx [u8]` views; no record bytes are copied per visited entry. A writer prepares data and freelist pages, constructs a replacement mapping if the file grows, publishes metadata, then swaps the current snapshot under a short write lock. Old readers keep their old `Arc` and never block the swap. Mapping is mandatory: open fails with an actionable error, and commit constructs the replacement before metadata publication so a mapping failure aborts without advancing the generation.
- **Why**: This preserves Rust aliasing rules and the Bolt zero-copy model while allowing writers to remap without waiting for long-lived readers. It keeps each reader isolated to the metadata generation observed at begin and avoids a second file-read fallback path.
- **Alternatives rejected**: holding a mapping read guard for the transaction lifetime (writers wait on every long reader; failed churn gates); copying every record into owned buffers (breaks zero-copy and adds allocations); mapping per reader (OS mapping pressure); raw mapped pointers (crate `unsafe` outside the documented boundary); an optional zero-copy feature or file-read fallback (creates two behavior modes).
- **Consequences**: every mapped access is bounds-checked against the reader's snapshot length, not a newer `datasz`; old snapshots remain valid until their last transaction drops; writer remap latency is independent of reader count; tests measure zero per-record allocation after cursor setup and enforce a host-local performance budget after correctness gates.
- **Sources**: [research.md](specs/001-bolt-foundation/research.md) §18–§19; [plan.md](specs/001-bolt-foundation/plan.md) "Zero-copy snapshot architecture"; §3, §7a, and §9a of this document.

### ADR-005: Safe decoding and a minimal unsafe boundary

- **Status**: Accepted. Finalized after the 2026-12-06 mapping decision and the ED9 dependency decision.
- **Decision**: Durable page, meta, bucket, freelist, and node fields use explicit bounds-checked little-endian readers and writers. Durable structs are plain value types; `bytemuck::Pod`/`Zeroable` derives and typed wire casts are prohibited. `memmap2` is retained for the writable-file mapping boundary because its `unsafe` constructor accurately reflects the OS contract and its supply chain is mature. Crate-owned `unsafe` is limited to four allowlisted sites: transaction byte-arena lifetime extension, `MappingSnapshot::slice_tx` lifetime extension, the initial database mapping, and replacement mapping during remap. Dependency-internal `unsafe` is allowed and is not part of this inventory.
- **Why**: Memory safety should be compiler-enforced except where Rust cannot express a lifetime or mmap ownership contract. Safe checked decoding also keeps malformed files panic-free. Replacing a small local `unsafe` site with an immature wrapper would add both supply-chain and platform risk without improving invariant coverage.
- **Alternatives rejected**: typed wire casts and `Pod`/`Zeroable` derives (host-endianness and alignment risk; crate-owned unsafe); hand-written pointer casting (the review found alignment and bounds UB); rewriting mmap or adopting a new safe-mmap experiment (`memmap3`, `tiverse-mmap`, and similar wrappers were too new, too dependent, or immutable-file-only); a silent file-read fallback.
- **Consequences**: `scripts/check-allowlist.sh` fails on any fifth site or stale allowance; every site carries a `SAFETY(FR-045)` comment and appears in [`unsafe.md`](unsafe.md); codec safety is covered by bounded and unbounded proofs plus malformed-file tests; `bytemuck` is used only for safe zero-filling, not wire casts.
- **Sources**: [research.md](specs/001-bolt-foundation/research.md) §6, §13, §19; [spec.md](specs/001-bolt-foundation/spec.md) FR-045; [`unsafe.md`](unsafe.md); §8 and §8a of this document.

### ADR-006: Commit ordering and durability

- **Status**: Accepted. Reconfirmed by the 2026-12-14 and 2026-12-15 reviews (ERF-008, ERF-020, ED4).
- **Decision**: A durable commit prepares data and freelist pages, writes the fresh freelist page, constructs any replacement mapping, synchronizes data and freelist writes, writes the non-active physical metadata slot, synchronizes it, then advances `datasz` and swaps the mapping. Both physical meta slots are cached at open and the active physical slot is tracked, so a parity-free recovered file keeps its sole valid copy on the next commit. A failure before metadata publication restores the pre-commit freelist state and leaves the previous committed generation readable. Opening selects the highest valid transaction id whose magic, version, page identity, checksum, and high-water bounds validate; one valid meta copy is sufficient. `no_sync` skips per-commit syncs but preserves ordering; `no_grow_sync` skips only the growth sync; `close` syncs as a durability safety net even after `no_sync`.
- **Why**: A reader or recovery can only ever see a complete generation. Syncing metadata before data would allow a crash to publish a pointer to unwritten pages. Tracking the physical meta slot avoids corrupting the only valid copy in recovered files whose transaction id parity does not match the slot. Bbolt's commit ordering and meta-selection rules are the reference behavior.
- **Alternatives rejected**: syncing only the metadata page; selecting the target meta slot by `txid % 2` alone; advancing `datasz` before metadata publication; rolling back by overwriting a potentially valid meta copy; skipping all durability ordering when `no_sync` is set; syncing only on close.
- **Consequences**: commit callbacks run only after the generation is visible; strict-mode checks run before metadata publication; failure-injection and power-loss schedules must leave an openable committed generation passing `Tx::check`; the commit order is pinned by `tests/commit_order.rs`, `tests/recovery.rs`, `tests/powerfailure.rs`, and the TLA+ model. This ordering is also what `docs/arch.md` §4 and `contracts/btree-engine.md` specify.
- **Sources**: [spec.md](specs/001-bolt-foundation/spec.md) FR-003, FR-008, FR-015, FR-019, FR-039, FR-046; [research.md](specs/001-bolt-foundation/research.md) §22.7, §22.17; [plan.md](specs/001-bolt-foundation/plan.md) "Remediation Architecture"; §4 and §5 of this document.

### ADR-007: Freelist release and reader pin model

- **Status**: Accepted. Refined by CD-1 and the 2026-12-15 reader-pin fix (CER-001).
- **Decision**: The freelist is an `Array` or `HashMap` backend tracking free pages, pending pages by transaction id, and open-reader pins. A commit frees replaced pages into `pending[txid]` but releases nothing immediately. The next writable transaction begin releases pending extents older than the earliest open reader and allocation extents between reader ids. `RawDB.meta_lock` coordinates the two sides: `begin_read` takes it read-side across snapshot capture, metadata read, and page pin; `load_writable` takes it write-side across `release_pending_pages` and transaction load, then drops it before returning the transaction. With `no_freelist_sync`, the freelist page is omitted and open reconstructs free pages by reachability from the root; writable mode always preloads, while read-only mode preloads only with `pre_load_freelist`.
- **Why**: A writer may not recycle pages that an open read transaction can still access. Releasing only past the earliest reader's transaction id preserves snapshot isolation without blocking all writers on a long reader. Making the snapshot and pin atomic with respect to writer release closes the window where a reader could be preempted between `meta()` and `add_readonly_txid` while a writer frees its pages.
- **Alternatives rejected**: releasing replaced pages immediately at commit (breaks snapshot isolation); reusing the mapping write lock for release (readers would block on commit fsync); holding the freelist lock across the whole reader begin (lock-order inversion with meta locks); accepting the unpinned window as a documented issue; scanning the whole database for free pages on every open by default.
- **Consequences**: long-lived readers pin old pages and can delay reuse/remap, which is documented; `meta_lock` is never taken while holding a later lock; no-sync files open with a reachability scan and transition to a synced freelist page through an empty commit when opened with sync enabled; lock order and pin behavior are covered by child-process and Shuttle schedules and the hidden-state inventory.
- **Sources**: [research.md](specs/001-bolt-foundation/research.md) §17.6, §24.1–§24.2; [spec.md](specs/001-bolt-foundation/spec.md) FR-006, FR-007, FR-043, FR-055; [plan.md](specs/001-bolt-foundation/plan.md) CD-1; §5, §7a, and §10a of this document.

### ADR-008: Concurrency, teardown, and lock ordering

- **Status**: Accepted.
- **Decision**: One writer at a time is serialized by `RawDB.rwlock`; any number of read transactions run concurrently. `DB`, `Tx`, `Bucket`, and `Cursor` are `Send + Sync`, use `Arc`-shared state, and rely on `parking_lot` locks rather than poisoning `std` locks. An unclosed writable transaction rolls back on drop and releases the writer lock. `commit(self)` and `rollback(self)` consume the transaction handle; existing bucket/cursor handles become stale and return `TxClosed`. `DB::close` is idempotent, waits for active transactions, avoids deadlock with a transaction waiting for the writer lock, and releases database resources without affecting an independent `DB` clone (a later open can succeed only after resources are released). Internal locks follow the documented order; the begin path uses `writer → meta_lock → current_mapping → meta0/meta1 → freelist`, and transaction work uses `writer → trees → node_arena → meta → {freelist, dataref, file, stats}`. `meta_lock` is never acquired while holding a later lock.
- **Why**: Serialized writers plus concurrent readers is the bbolt concurrency contract. `Arc` and explicit locks make `Send + Sync` sound without `unsafe impl` opt-outs, and consuming commit avoids lifetime tricks. A fixed lock order makes deadlocks a reviewable invariant rather than a runtime surprise.
- **Alternatives rejected**: `Rc<RefCell>` graphs with `unsafe impl Send/Sync` (unsound); `&'tx Tx` borrows (cannot consume the transaction while handles live); live atomic statistics handles (stats are snapshot value types); panic on close/tx misuse (expected misuse returns an error); locking the mapping for the whole transaction (blocks remap).
- **Consequences**: read transactions are cheap to clone and retain their mapping snapshot; nested read/write transaction misuse returns an error; statistics are snapshots merged from transaction counters; close and lock ordering are tested directly and modeled in TLA+; no component bypasses transaction boundaries to mutate pages or bucket state.
- **Sources**: [research.md](specs/001-bolt-foundation/research.md) §2, §3, §14, §24.1; [spec.md](specs/001-bolt-foundation/spec.md) FR-018, FR-032, FR-039; [data-model.md](specs/001-bolt-foundation/data-model.md); [hidden-state-inventory.md](specs/001-bolt-foundation/hidden-state-inventory.md); §7 and §7a of this document.

### ADR-009: Complete pinned public surface and recorded deviations

- **Status**: Accepted. CD-7 through CD-15 supersede the early reduced-surface scope.
- **Decision**: The Cargo package is `boltdb-rs`, the library/import path is `boltdb`, and the crate provides the complete pinned bbolt v1.4.0 library surface: all 241 exported symbols and all 282 parity-matrix entry points are mapped, with zero excluded library symbols and zero excluded matrix rows. The Rust API uses `Result<T, Error>` for expected failures, `Option<&[u8]>` for missing keys (a present empty value is `Some(&[])`), a private-field `Options` builder, `&self` methods with internal synchronization, and lifetime-borrowed reads. Reference features that conflict with foundation principles use recorded deviations: strict mode returns `Error::CheckFailed` and rolls back instead of panicking; `Tx::check` returns `Vec<CheckError>` with function-pointer renderers instead of channels; `Bucket::fill_percent` is `f64` clamped to `[0.1, 1.0]` for splits only; `Options::mode(u32)` applies only when creating a new file and defaults to `0o666`; `DB` `Display` matches Go `String()` while `Debug` is a Rust adaptation; `Tx::copy_file` preserves the source file mode; writer lock retry is 5 ms (`FLOCK_RETRY_INTERVAL`) rather than Go's 50 ms; `freelist_inuse` is an estimate when non-empty; logger timestamps are UTC; and unsupported `mlock` returns `Error::UnsupportedPlatform`.
- **Why**: Users migrating from Go need the features they rely on, not a hidden subset. Keeping Rust idioms for errors, ownership, and builders preserves ergonomics and safety. A generated symbol ledger and contract tests make the completeness claim auditable instead of relying on prose.
- **Alternatives rejected**: keeping the early excluded set (inspection, check, strict mode, compaction, logging, write hooks, CLI/repair); literal Go panics/traits/channels where they conflict with the Rust contract; a hand-maintained exclusion list (drifted repeatedly); shipping a CLI product; claiming compatibility with bbolt `main`.
- **Consequences**: every exported reference symbol must appear in the generated ledger and pass `tests/reference_surface.rs` and `tests/api_surface.rs`; API changes require regenerating the ledger and refreshing evidence; deviations are documented in the migration guide, API contract, and parity matrix; the compatibility claim always names the pinned v1.4.0 commit.
- **Sources**: [spec.md](specs/001-bolt-foundation/spec.md) FR-010, FR-020, FR-035, FR-066–FR-068 and decision records (2026-12-11, 2026-12-17, 2026-12-18); [research.md](specs/001-bolt-foundation/research.md) §7, §8, §25; [plan.md](specs/001-bolt-foundation/plan.md) "Public-Surface Compatibility Repair" and "Remaining Reference Surface"; [api-contract.md](specs/001-bolt-foundation/api-contract.md); [migration.md](migration.md).

### ADR-010: Diagnostics, logging, CLI, surgery, and fault boundaries

- **Status**: Accepted. CD-11 through CD-15; PCA-008 and PCA-009.
- **Decision**: Diagnostics that operate on a live database are part of the library: `Tx::check`, strict mode, `compact`, `Tx::inspect`/`Bucket::inspect`, `Tx::page`, `DB::info`, `Bucket::root`, `move_bucket`, and `fill_percent`. Logging has one dispatch rule in `src/logger.rs`: an installed non-discard `Logger` receives `fmt::Arguments`; otherwise diagnostics go to the `log` facade at target `"boltdb"` and stay silent until the application installs a backend. Engine paths emit debug, info, and error diagnostics; `warning` is reserved; `fatal` and `panic` exist for direct-call compatibility and are never called by the engine. `Tx::write_flag` re-opens the path through `open_file` only when non-zero; `Options::open_file` installs the Go-shaped `(path, flags, mode)` opener. The reference CLI is the example binary `examples/bbolt.rs`, not a shipped product. Raw-page repair and xray live only behind the opt-in `surgery` Cargo feature. Failpoint hooks and `FaultyFile` power-loss schedules compile only under `cfg(any(test, debug_assertions))`; they are tests, not production surfaces.
- **Why**: Operators need consistency checks, compaction, logging, and page-cache-friendly copies in the library. A shipped CLI or default raw-page repair would widen the product and safety surface beyond the library contract. The debug-only gate prevents fault-injection hooks from becoming release backdoors. The logger dispatch rule avoids double reporting and requires no logging backend dependency.
- **Alternatives rejected**: a shipped `boltdb` CLI binary; raw page access in the default build; a Go-shaped logger-only channel or an adapter type; adding `env_logger`/`tracing`/`tracing-log` as dependencies; native `tracing` spans (documented non-goal); un-gated environment-based fault hooks; a device-mapper harness.
- **Consequences**: default builds expose no CLI product and no surgery module; `--features surgery` and its tests are gated in CI; logging text is compared to the pinned Go oracle; CLI stdout/stderr/exit status is compared to the Go CLI on shared fixtures; `docs/src/diagnostics.md` is the user-facing guide; tests pin the absence of production fault hooks.
- **Sources**: [plan.md](specs/001-bolt-foundation/plan.md) PCA-008 and PCA-009; [spec.md](specs/001-bolt-foundation/spec.md) FR-066, FR-067, FR-068 and CD-11–CD-15; [research.md](specs/001-bolt-foundation/research.md) §25–§27; §12–§14 of this document.

### ADR-011: Layered verification and revision-bound evidence

- **Status**: Accepted.
- **Decision**: Correctness, recovery, compatibility, and safety gates precede performance measurement. Verification is layered: API/conformance tests and examples; deterministic tree edge cases; randomized model comparison and small-page regimes; transaction/recovery/commit-order tests; cross-implementation Go fixtures and differential replay; Shuttle deterministic schedules; structured fuzzing; bounded Kani proofs for local codec/arena/arithmetic properties; Verus proofs for unbounded span and tree-model invariants; TLA+ coupled commit and B+tree models; Miri and mutation budgets; and a host-local Criterion budget with a 5% regression cap. The external evidence bundle under `verify/evidence/` contains deterministic datasets, schemas, a conversion ledger derived from the parity matrix, and a report. Evidence is bound to a committed revision and fails when the checked-out source tree is dirty or stale. File outputs are compared byte-for-byte when declared; workflow outcomes use semantic events or pinned error kinds. LLM-assisted artifacts require the same evidence, review, and provenance as human-written artifacts.
- **Why**: No single tool proves a database port. Bounded proofs catch local arithmetic/decoding faults; unbounded proofs cover structural invariants; deterministic schedules cover interleavings; fuzzing and models cover real paths; the Go oracle proves compatibility; revision binding prevents stale evidence from certifying new code. Performance tuning before correctness would make measurements move with bugs.
- **Alternatives rejected**: benchmark-driven development before correctness; hand-written samples only; one formal tool for every property; a prose-only parity matrix; handing `HEAD` a stale evidence stamp; shallow compile-only Kani harnesses; treating generated tests as exempt from review.
- **Consequences**: `scripts/run-integrated-verification.sh` is the one gate for wide properties, DST, formal checks, fuzzing, and evidence contracts; `docs/verification.md` names every command and invariant owner; a source commit requires regenerating evidence after the implementation commit and before release validation; CI must run the fail-closed Kani gate; benchmark wall-clock data is workload evidence only, not cross-language correctness.
- **Sources**: [research.md](specs/001-bolt-foundation/research.md) §9, §20–§24; [spec.md](specs/001-bolt-foundation/spec.md) FR-024, FR-025, FR-044–FR-063; [`verification.md`](verification.md); [contracts/industrial-verification.md](specs/001-bolt-foundation/contracts/industrial-verification.md); §10, §10a, and §10b of this document.

### ADR-012: Dependencies, constants, and panic policy

- **Status**: Accepted. ED9, ED10, D9, D10, and D11.
- **Decision**: Engine dependencies are always-on in v0: standard library, `memmap2`, `fs4`, `parking_lot`, `thiserror`, `fnv`, `page_size`, `bitflags`, `bumpalo`, `bytes` (owned page and inline buffers), `bytemuck` without derives (safe zero-filling only), and `log` (default diagnostic facade). No optional Cargo feature is used for engine crates; `surgery` is the separate opt-in feature. Cross-module format and engine constants live once in `src/common/types.rs` (Shape A); codec-private wire offsets stay in their owning codec and are compile-time pinned to `types.rs`. Expected failures return `Result<T, Error>`, absence returns `Option`, and public failure paths must not panic. Library code denies `unwrap_used`, `expect_used`, `panic`, `unreachable`, `todo`, and `unimplemented`; only documented internal invariants may appear in the panic allowlist.
- **Why**: Every production dependency must be actively exercised through a verified safe API. Always-on avoids a matrix of feature combinations and API drift. A single constants owner keeps the layout auditable without leaking wire offsets across modules. Panics on malformed input or ordinary operational failures violate the crate's error contract, so they are made mechanically reviewable.
- **Alternatives rejected**: optional per-backend Cargo features; typed casting crates or `Pod`/`Zeroable` derives; hand-written unsafe codecs; scattered layout constants; retaining unused dependencies behind `cargo-machete` ignores; returning nil-like sentinel values instead of `Result`/`Option`; making panic the failure mode for expected misuse.
- **Consequences**: `cargo machete` has no ignores; `scripts/check-allowlist.sh`, `scripts/check-panic-allowlist.sh`, and `scripts/check-doc-comments.sh` are CI gates; codec and arena tests are Miri-eligible; `bytemuck` derives and typed wire casts are prohibited; dependency additions require a verified need and review.
- **Sources**: [research.md](specs/001-bolt-foundation/research.md) §6, §13, §22.15, §22.16, §23; [spec.md](specs/001-bolt-foundation/spec.md) FR-015, FR-039, FR-045, FR-063; [plan.md](specs/001-bolt-foundation/plan.md) ED9/ED10; [data-model.md](specs/001-bolt-foundation/data-model.md).

### ADR-013: Package identity and release engineering

- **Status**: Accepted. CD-6.
- **Decision**: The Cargo package name is `boltdb-rs`; the library target/import path is `boltdb`; the repository directory remains `boltdb-rs`. The crate stays at version `0.0.1` for this foundation and declares Rust edition 2024 with MSRV 1.85. The full test suite may use a newer stable toolchain because Shuttle requires Rust 1.87+, but library compatibility is enforced at 1.85. Release metadata is complete (`description`, `license = "Apache-2.0"`, `repository`, `documentation`, `readme`, keywords, categories), the package `include` list is limited to `src/**`, `examples/**`, `LICENSE`, `README.md`, and `Cargo.toml`, and `CHANGELOG.md` and `SECURITY.md` are maintained. `cargo package --list --allow-dirty` must not include verification, specification, fixture, or script trees.
- **Why**: Users should see the stable `boltdb` import spelling while dependency resolution uses the available crates.io name `boltdb-rs`. A restricted package include list prevents megabytes of evidence and oracle fixtures from leaking into published crates. An explicit MSRV protects downstream builds. Version bumps are release decisions, not side effects of a phase.
- **Alternatives rejected**: renaming the package to an unavailable registry name; documenting the Cargo-derived underscore import spelling; publishing the whole repository as the package; omitting metadata or relying on a deny-list; bumping the version during remediation; treating the full test-suite toolchain as the library MSRV.
- **Consequences**: `tests/verification_contract.rs` pins manifest metadata and package contents; docs and examples use `boltdb`, never the Cargo-derived underscore spelling; release notes use an `[Unreleased]` section until a deliberate version bump; CI has separate MSRV and full-suite jobs.
- **Sources**: [research.md](specs/001-bolt-foundation/research.md) §10, §20.1, §24.7; [spec.md](specs/001-bolt-foundation/spec.md) FR-057, FR-060, CD-6; [plan.md](specs/001-bolt-foundation/plan.md) "Package and import identity" and "Remediation Architecture: 2026-12-15".

---

**Part II: Current architecture guide**

## 1. Module map & responsibilities

| Module | Responsibility | Go source | Key types |
|---|---|---|---|
| `src/lib.rs` | Public exports + crate docs | `bolt.go` | re-exports |
| `src/db.rs` | Lifecycle, mapping, locking, meta selection, batch, stats | `db.go` | `DB`, `RawDB`, `Options` |
| `src/tx.rs` | Tx lifecycle, commit/rollback, copy/write-to | `tx.go` | `Tx`, `RawTx`, `TxStats` |
| `src/bucket.rs` | Bucket/nested ops, records, inline, sequence, stats | `bucket.go` | `Bucket`, `BucketStats` |
| `src/cursor.rs` | Positioned traversal + delete | `cursor.go` | `Cursor`, `Entry` |
| `src/node.rs` | Live B+tree nodes, generational arena, spill payload | `node.go` | `NodeArena`, `NodeId`, `Node`, `Inode`, `NodeData` |
| `src/freelist.rs` | Page accounting, array/hashmap encodings | `internal/freelist/*` | `Freelist`, `TxPending` |
| `src/common/*` | Durable safe little-endian codec + shared types | `internal/common/*` | `PageHeader`, `Meta`, `BranchElement`, `LeafElement`, `InBucket` |
| `src/os.rs` | Platform limits / storage support | `bolt_*.go` | `MAX_MAP_SIZE` |
| `src/errors.rs` | Public error/result | `errors/errors.go` | `Error`, `Result` |

Higher layers depend on explicit internal contracts; no component bypasses transaction boundaries to mutate pages or bucket state (constitution IV).

```mermaid
flowchart TD
  DB[db.rs: DB/RawDB] --> TX[tx.rs: Tx/RawTx]
  TX --> B[bucket.rs: Bucket]
  B --> C[cursor.rs: Cursor]
  B --> N[node.rs: NodeArena/Node/NodeData]
  TX --> FL[freelist.rs]
  DB --> FL
  N --> CM[common/*: safe LE codec]
  DB --> CM
  TX --> CM
  DB --> OS[os.rs / memmap2 / fs4]
```

## 2. Durable layout (summary)

Normative detail: [`contracts/file-format.md`](specs/001-bolt-foundation/contracts/file-format.md). Little-endian, 64-bit only.

- Page header 16B: `id u64 | flags u16 | count u16 | overflow u32`.
- Branch element 16B: `pos u32 | ksize u32 | pgid u64`; leaf element 16B: `flags u32 | pos u32 | ksize u32 | vsize u32`.
- Meta 64B (page offset 16): magic/version/page_size/flags u32, root bucket header, freelist/pgid/txid/checksum u64; FNV-1a 64 over bytes 0..56.
- Bucket header 16B: `root u64 | sequence u64`; root 0 = inline.
- Flags: branch `0x01`, leaf `0x02`, meta `0x04`, freelist `0x10`; bucket-leaf flag `0x01`. Freelist `count == 0xFFFF` → real count in first payload element.

All durable structs are plain `#[repr(C)]` value types without `Pod` trait implementations. Field decode/encode uses bounds-checked safe little-endian readers/writers. Element key/value use the `pos` offset (`base[pos .. pos+ksize]`, value `base[pos+ksize .. +vsize]`).

## 3. Storage & mapping

- `memmap2` provides the immutable mapping (`RawDB.current_mapping: RwLock<MappingSnapshot(Arc<Mmap>)>`); `fs4` provides cross-process shared/exclusive locks with timeout behavior.
- A committed read transaction clones the current `MappingSnapshot` under a short dataref lock at begin. `get` and mapped cursor views decode branch/leaf bytes in place as `&'tx` slices from that snapshot; no committed read clones record bytes from the mapping per record.
- Every mapped access is bounds-checked against the owning snapshot's committed length, never a newer `datasz` and never beyond the mapping. A page ID outside the reader's snapshot returns `Invalid`, not out-of-bounds access.
- `Options::initial_mmap_size` pre-grows the file at open (writable mode) so early commits do not remap; after data/freelist preparation, `maybe_remap` applies the bbolt allocation threshold (keep the existing reservation at/below `alloc_size`; otherwise reserve `need + alloc_size`), rounds with bbolt `mmapSize`, and constructs a new `Arc<Mmap>` **before metadata publication**. After metadata sync, the current snapshot pointer is atomically replaced under a short lock. Old readers retain their own `Arc`; writer and old-reader lifetimes are independent.
- `mlock` pins the mapping via memmap2 `lock()` at open and after remap (Unix; `UnsupportedPlatform` elsewhere). `mmap_flags` applies MAP_POPULATE on Linux via memmap2 `populate()`; other raw flags are best-effort ignored (documented deviation).
- Writes stage owned buffers and copy-on-write at commit via positioned file writes; the mapping sees them coherently (shared page cache).
- Completion requires safe page/meta/freelist/node codecs and confines crate-owned `unsafe` to documented writable-file mapping and transaction-arena lifetime boundaries. `memmap2` is selected for supply-chain maturity; its writable-file constructor honestly preserves the OS ownership contract. Dependency-internal unsafe is allowed; a nominal safe wrapper with immature adoption is not — FR-033/FR-045, constitution VI.

## 4. Transaction lifecycle & commit ordering

States: `ActiveReadOnly`, `ActiveWritable`, `Committing`, `Committed`, `RolledBack`, `Failed`.

- `begin` acquires `RawDB.meta_lock.read()` first and holds it across the mapping read guard, metadata snapshot, and txid pin (`add_readonly_txid`, bbolt `metalock` + `AddReadonlyTXID`); `begin_writable` rejects read-only databases (`DatabaseReadOnly`), acquires the serialized writer, takes `meta_lock.write()` across `release_pending_pages` (bbolt `beginRWTx`) and `RawTx::load`, and drops it before returning the transaction; txid increments at begin (bbolt `tx.init`).
- `TxState` rolls back on `Drop` when the last handle disappears unclosed (FR-039): unpin, merge stats, release the writer lock. `commit(self)`/`rollback(self)` consume the handle; bucket/cursor handles are Arc-shared and become stale (`TxClosed`) after the tx ends.

Normal commit order (durability enabled):

1. Snapshot the freelist state (failure recovery point).
2. Free deleted-bucket trees from the transaction's live state at delete time into `pending[txid]`; at commit free the old freelist page with its on-disk overflow span.
3. Spill opened/dirty buckets deepest-first (`rebalance → spill`, children first), inline eligible child buckets, update only touched parent headers, then free each replaced page into `pending[txid]`. Untouched buckets keep their root page id and are not rewritten; dirty nodes still spill incrementally.
4. Allocate and write the fresh freelist page (free+pending ids, overflow-count encoding); set `meta.freelist`.
5. Create the replacement mapping if the high-water mark outgrows the mapping; growth sync routes through `sync_file()` with acquire ordering. A mapping failure aborts before metadata publication.
6. Sync data and freelist writes (`sync_file`, skipped only under `no_sync`) before metadata publication.
7. Write the non-active physical metadata slot (tracked at open, not merely txid parity), encode that physical slot in the page header, and fsync unless `no_sync`.
8. Advance `datasz` only after `write_meta` succeeds, then atomically swap the already-created mapping into `current_mapping`.
9. Close (unpin/accounting/release writer); invoke commit callbacks.

Any failure before the meta write restores the pre-commit freelist snapshot (bbolt physical rollback), so the prior generation remains fully intact (FR-019). Interruption before metadata sync reopens the prior generation; after, the new generation. No-sync options skip syncs but preserve ordering and atomic meta selection. Failed metadata publication leaves `datasz` and the mapping unchanged; both physical meta slots are cached at open so a parity-free recovered file keeps its sole valid copy.

## 5. Page allocation, freelist & recovery

- `Freelist` is an enum backend (`Array`/`HashMap`) tracking free + pending page IDs plus open-reader pins (`readonly_txids`), mirroring bbolt `internal/freelist/shared.go`.
- **Release model (T069/T070/T071)**: commit frees whole old trees into `pending[txid]` but releases nothing; the *next* writable begin calls `release_pending_pages`, which releases pending extents older than the earliest open reader and allocation extents between/after reader ids. `meta_lock` excludes that release from a reader's snapshot-to-pin window, so a long-lived read tx pins its generation's pages (needed by `write_to`/`copy_file`, which re-read the file), while arena-served reads are already snapshot-stable.
- Commit frees every replaced page exactly once: dirty bucket trees via incremental spill, deleted-bucket subtrees from the transaction's live state at delete time (materialized nodes contribute their old page once; unmaterialized pages contribute their overflow span, children, and nested bucket headers), and the old freelist page. Untouched buckets keep their root pages and are skipped. New buckets start with root 0; moved buckets keep their original root. Overflow spans come from the on-disk header, not recomputed sizes (reference files may pack differently).
- **No-sync / preload (T077)**: with `no_freelist_sync`, commit records the sentinel `u64::MAX` freelist pgid and skips the freelist page (in-memory free/pending tracking still drives allocation). Open reconstructs the free set by scanning reachability from the root (`scan_freepages`, bbolt `freepages`): mark root/branch/leaf/overflow/nested-bucket pages, free = `[2, hwm)` minus reachable. Writable mode always preloads; read-only preloads only with `pre_load_freelist`. Opening a no-sync file with sync enabled runs an empty commit to flush a synced freelist page (bbolt Open transition).
- Open selects the highest valid txid whose magic/version/page-identity/checksum validate and whose high-water mark fits the real file; one valid copy suffices. Both invalid → `Err(Error::Invalid)` without file mutation.
- Live and pending pages are never allocated simultaneously; free pages are unreachable from live buckets.

## 6. Ordered tree & arena ownership

- Transaction tree state is arena-backed: `RawTx` owns a transaction-scoped `byte_arena` for stable byte slices, a `NodeArena` for live nodes, and per-path `RawBucket` lazy caches. Begin is lazy (FR-033): only the root namespace is registered and its single root page materialized (also the FR-002 corrupt-root rejection point); every top-level bucket header — and every nested namespace — resolves on demand through `ensure_tree`, so begin cost is O(1) page reads rather than O(database). Read transactions never copy bucket/inline payloads at begin; inline-bucket cursor roots borrow their slices straight from the mapping snapshot. `trees` owns namespace metadata and there is no separate staged ordered map. `NodeArena` owns generational `NodeId` handles; no raw pointers or shared mutable cells cross the public API.
- `NodeData { is_leaf, pgid, inodes }` is the owned spill payload. Dirty nodes split recursively (leaf and branch), children spill before parents, and a root split propagates the new top-level page to the bucket header.
- Buckets are root pages; nested buckets are independent namespaces; deletion records the old root and commit frees the whole subtree into pending safely.
- Writable cursors navigate a stack of `ElemRef` frames over materialized live nodes. Committed read cursors use a mapped page/node stack and return `MappedElemRef` views decoded directly from the transaction's `MappingSnapshot`; neither read path copies record bytes per visited entry. Empty buckets and traversal past the ends return `None`; delete rejects positioned nested buckets (`IncompatibleValue`).

## 7. Concurrency & lock ordering

- `DB`: `Clone + Send + Sync`, clones share state and closed status.
- `Tx`/`Bucket`/`Cursor`: `Arc`-shared, lifetime-tagged, `Send + Sync` inferred over `parking_lot` (poison-free); writable transactions hold an owned `ArcMutexGuard`, not a transmuted lifetime — never `&'tx Tx` stack borrows (so consuming commit compiles with live handles).
- Lock acquisition order: **writer → trees → node_arena → meta → {freelist, dataref, file, stats}**, During remap, replacement construction happens before publication; metadata write and snapshot swap share one short dataref-write boundary. Tree navigation holds only `trees → node_arena`; recursive spill snapshots work without retaining either transaction lock across child work. Reader transactions retain their snapshot `Arc` for their lifetime. Ordering is documented and tested (FR-032).
- Separate read transactions run concurrently; writable transactions are serialized.

## 7a. Lock ordering (T059)

Internal locks are acquired in a fixed order to prevent deadlock:

```
writer (RawDB.rwlock, parking_lot)   ← held for the whole writable tx
  → meta_lock (RawDB.meta_lock, parking_lot RwLock)
    → current_mapping (dataref RwLock) → meta0/meta1 → freelist
      ↑ OR writer → trees → node_arena → meta → {freelist, dataref, file, stats}
file work → dataref snapshot swap           ← remap publication, never meta_lock
```

Rules:
- The writer lock is acquired by `update`/`begin_writable`/`batch` and released
  on commit/rollback/drop; readers never take it.
- `meta_lock` is acquired read-side by `begin_read` across snapshot, `meta()`,
  and the page pin; write-side by `load_writable` across pending-page release
  and `RawTx::load`, then dropped before the transaction returns. No path takes
  `meta_lock` while holding a later lock; `begin_mapping_meta`, `end_read`,
  `publish_meta_with_mapping`, and `close` never take it.
- The freelist lock is taken briefly for `free`/`allocate`/`release`/pins; it is
  never held across `alloc_pgid` or another locking method (no nested freelist
  locks).
- A read transaction clones its `Arc<Mmap>` snapshot under a brief dataref read
  lock at begin. Remap constructs the replacement before metadata publication,
  then swaps the current snapshot under a brief write lock. Old readers retain
  their old `Arc`; no reader references dropped storage and no reader blocks remap.
- Shared transaction byte allocation happens under the `byte_arena` mutex; node
  allocation happens under `node_arena`. Ownership and explicit locks let
  `RawDB`/`RawTx` derive `Send`/`Sync` without unsafe opt-outs.
- **Divergence from Go bbolt (CRF-006):** `RawDB.rwlock` is a plain
  `parking_lot::Mutex<()>`, not a `RWMutex`; readers never take a database-wide
  read lock. Reader/writer begin exclusion is `meta_lock`, snapshot isolation is
  each transaction's `MappingSnapshot`, and page reuse waits on `freelist`
  reader pins. This different internal lock shape preserves bbolt's
  serialized-writer/concurrent-reader guarantee.
- **Concurrency boundary (CRF-007, CRF-008):** `RawDB`/`RawTx` contain no
  `unsafe impl Send`/`Sync`; only the FR-045 allowlisted mapping/arena
  boundaries remain (including `MappingSnapshot::slice_tx` lifetime branding,
  §8a). All thread-based concurrency coverage lives in integration suites
  (`tests/concurrency.rs`, `tests/deterministic_simulation.rs`,
  `tests/batch.rs`, `tests/platform_parity.rs`, `tests/zero_copy_read.rs`);
  source `#[cfg(test)]` unit tests remain single-threaded model checks.

## 7b. Statistics mapping (T074)

- Public `TxStats`/`BucketStats`/`Stats` are plain `i64` snapshot structs
  (api-contract §7); `difference` is signed and never saturates (FR-038).
- `TxCounters` (internal atomics) accrue: page count/bytes at allocation, cursor
  count at `Cursor::new`, node count/deref at page materialization during load,
  `split` when `NodeArena::split` produces a right node, `rebalance` once per
  unbalanced node and `rebalance_time_ns` around `rebalance_all` in
  `rebalance_bucket_live`, `spill`/`spill_time_ns` during commit spill, and
  `write`/`write_time_ns` per physical write. Closed-tx snapshots merge into
  `RawDB.stats` (bbolt `removeTx`).
- `BucketStats` walks the committed pages of every unmaterialized subtree from
  the transaction's `MappingSnapshot` through `MappedPage`, mirroring bbolt
  `Bucket.forEachPage` (`key_n`, page/overflow counts, used bytes, depth,
  nested/inline accounting); materialized writable nodes keep the documented
  staged-edits deviation, while read transactions match the reference exactly.
  Buckets below the inline threshold report `inline_bucket_n`/`inline_bucket_inuse`.
- `DB::stats` gauges: `free_page_n`/`pending_page_n` from the freelist,
  `free_alloc = (free+pending) * page_size`, `freelist_inuse = 0` when free and
  pending sets are empty (Go `MemUsed()`) and otherwise the implementation's
  estimated serialized size (recorded parity deviation), `tx_n`/`open_tx_n`
  from tx accounting.

## 8. Crate-backed unsafe boundary & port patterns

Feature→crate support and struct lifecycle are authoritative in [`research.md §13–14 and §19`](specs/001-bolt-foundation/research.md) and [`data-model.md`](specs/001-bolt-foundation/data-model.md). Engine crates are always-on in v0 (FR-039, ED9): std (safe little-endian codec, tree/arena/cursor/stats), `memmap2` (mature mapping boundary), `fs4` (locking), `parking_lot` (sync), `thiserror`, `fnv` (`fnv::FnvHasher` in `src/common/meta.rs::fnv1a64`), `page_size`, `bitflags`, `bumpalo` (transaction byte arena), `bytes` (`PageBuf`/`SharedBytes` backing page and inline storage), non-derive `bytemuck` (`bytemuck::fill_zeroes` for page/slot zeroing), and `log` (default diagnostic facade when no per-database logger is installed). `Pod`/`Zeroable` derives and typed wire casts remain prohibited by `scripts/check-allowlist.sh`. Completion requires an unsafe allowlist audit with only documented mapping/arena findings (FR-045). Go→Rust conversion follows the port-pattern matrix (research.md), not literal transliteration.

### 8a. FR-045 mapping/arena boundary documentation

Every retained FR-045 mapping/arena boundary documents the following properties:

**Mapping boundaries** (`MappingSnapshot`, `MappedPage`, `slice_tx`):
- **Lifetime**: `MappingSnapshot` is `Arc<Mmap>` + cached length; captured at begin, retained for `'tx`. `slice_tx` transmutes `&[u8]` to `&'tx [u8]` under the invariant that the `Arc` keeps the mapping alive for `'tx`.
- **Alignment**: Mapping bytes are accessed as `&[u8]`; no alignment assumptions beyond byte-level access. Page headers and elements are decoded via safe `u*::from_le_bytes` readers, not pointer casts.
- **Bounds**: Every mapped access is bounds-checked against the owning snapshot's cached `len`, never a newer `datasz`. A page ID outside the reader's snapshot returns `Invalid`, not out-of-bounds access.
- **Truncation**: File truncation is not supported; the mapping is immutable for its lifetime. Growth creates a new mapping; old readers retain the old snapshot.
- **Remap**: Replacement mapping construction occurs before metadata publication; remap failure aborts without publishing metadata. Old readers retain their snapshot; dropping the last reference releases it.
- **Aliasing**: The mapping is immutable (`Mmap`, not `MmapMut`); no mutable aliases exist. Copy-on-write allocates new pages; old pages remain immutable until no reader references them.

**Arena boundaries** (`NodeArena`, `NodeId`, `Node`):
- **Lifetime**: `NodeArena` is transaction-scoped; owned by `RawTx::node_arena` (Mutex). Cleared on rollback; spilled on commit. `NodeId` handles are valid only while the node is in the arena.
- **Alignment**: `Node` and `Inode` are heap-allocated `Vec` elements; no special alignment requirements beyond Rust's default.
- **Bounds**: `NodeId` generation detects stale handles after release; out-of-bounds index rejected. Arena free-list reuse bumps generation.
- **Truncation**: Arena is cleared as a unit on rollback; no partial truncation.
- **Remap**: N/A (arena is heap-allocated, not memory-mapped).
- **Aliasing**: Arena mutation is serialized by `node_arena` Mutex; no shared mutable cells. `NodeId` is `Copy`; node content is accessed via arena lookup under lock.

**Verification**: `verify/formal/src/unsafe_boundary_verify.rs` (Verus), `src/formal_pin.rs` congruence pins, `tests/zero_copy_read.rs` mapped cursor tests.

## 9. Public workflow contract (summary)

Normative detail: [`api-contract.md`](specs/001-bolt-foundation/api-contract.md). Inherent `DB`/`Tx`/`Bucket`/`Cursor`/`Entry` + `Options`/`Error`/stats; `&self` methods with internal serialization; `Option` for absent, `Result` for failure; `&'tx [u8]` zero-copy reads; builder options; RAII drop-rollback; consuming commit. The library exports only the concrete public API; raw-page surgery is reachable only through the opt-in `surgery` feature, and the reference CLI is the example binary `examples/bbolt.rs` (no shipped CLI product).

### 9a. Default mapping-snapshot boundary (FR-033/FR-043–FR-046)

`RawDB.current_mapping` stores `MappingSnapshot(Arc<Mmap>)`. `RawTx` captures a
clone at begin and owns it for `'tx`. Mapped cursors decode branch/leaf elements
in place; no record byte is copied from the mapping per record (T145).
Replacement mapping construction occurs before alternate metadata publication, so
remap failure aborts without publishing metadata (T142). Metadata write and
snapshot swap share the short publication boundary. Old readers retain their
snapshot; dropping the last reference releases it. There is no optional cargo
feature and no file fallback.

## 10. Verification gates

Test-first (constitution V): interface/B+tree scenarios → minimal implementation → `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, `cargo doc --no-deps` → recovery/compatibility/concurrency/snapshot/memory-safety gates → docs/examples → release benchmarks. Cross-implementation fixtures pinned to v1.4.0; ≥10,000 randomized model-compared ops; ≥32 readers + one writer. Record release baselines after safety gates and enforce a 5% same-host regression budget (FR-044). See [`quickstart.md`](specs/001-bolt-foundation/quickstart.md).

### 10a. Formal-verification track (T131)

The foundation uses a **layered bounded-invariant track**: Kani owns small,
bounded codec/arithmetic properties; Verus and TLA+ own unbounded or hidden-state
properties; fuzz, Shuttle DST, and integration tests own real-path and schedule
evidence. Each critical invariant has one owning executable proof, and a change
to that invariant must run its owner plus the full gates. The following is the
accepted FR-033/FR-040 verification contract:

| Invariant | Owning bounded proof | Gate |
|---|---|---|
| Checked page/arena decoding rejects malformed spans without panic | `src/node.rs:checked_page_decoder_survives_deterministic_fuzz_mutations`; codec units in `src/common/page.rs` | Targeted `node`/`page` tests + full nextest |
| Meta identity/version/checksum selection and single-copy recovery | `src/common/meta.rs` selection units; `tests/recovery.rs` one-copy/high-water tests; `tests/platform_parity.rs:dual_meta_version_and_checksum_errors_are_reference_exact` | Targeted recovery + full nextest |
| Freelist pending pages honor reader pins and rollback restores pre-commit state | `src/freelist.rs:reader_pin_blocks_release`; `src/freelist.rs:restore_recovers_pre_commit_state`; `src/freelist.rs:release_pending_pages_extent_between_readers` | Targeted freelist + full nextest |
| B+tree order, split/rebalance mechanics, durability, and ≥10,000 modeled operations | `tests/btree_model.rs:random_10k_ops_match_model_and_reopen`; `tests/btree_engine.rs` split/rebalance/depth tests | Targeted model/engine + full nextest |
| `writer → trees → node_arena → meta → {freelist, dataref, file, stats}` schedule and snapshot safety | `tests/concurrency.rs:mixed_bucket_lifecycle_and_record_writes_do_not_deadlock`; reader/writer snapshot suites in `tests/concurrency.rs` | Targeted concurrency + full nextest |
| Default mapping-snapshot ownership, non-blocking remap, no per-record allocation, and safe page codecs | `tests/zero_copy_read.rs:mapped_cursor_makes_no_per_record_allocation_after_setup`; `src/common/page.rs` mapped codec units | Targeted snapshot/safety tests + full nextest |
| Mapping construction failure rollback | `src/db.rs:failed_commit_mapping_preserves_last_committed_state`; `tests/platform_parity.rs:open_mapping_construction_failure_is_actionable_io` | Targeted mapping + full nextest |
| Page-element key/value span arithmetic rejects overflow or out-of-page spans without panic | `verify/formal/src/page_element_verify.rs`; `src/formal_pin.rs` production `MappedPage` congruence pins | `scripts/verify.sh verus` + `cargo test --lib formal_pin` |
| Lexicographic key order and split partitions preserve order/bounds | `verify/formal/src/node_order_verify.rs`; `src/formal_pin.rs` `split_node_index` congruence pin | `scripts/verify.sh verus` + `cargo test --lib formal_pin` |
| B+tree split bounds, ordered merge, parent separator and page ID pairing | `verify/formal/src/node_order_verify.rs` proves the sequence properties. `BoltBranch` checks three leaves and all six cache orders. The arena and Go interop tests check actual publication. | `scripts/verify.sh verus`, `scripts/verify.sh tla`, `cargo test --lib branch_publication`, `cargo test --test interop branch_routing` |
| Transaction begin/commit/rollback/drop lifecycle outcomes | `verify/formal/src/tx_state_verify.rs`; `src/formal_pin.rs` managed/manual `DB`/`Tx` lifecycle pins | `scripts/verify.sh verus` + `cargo test --lib formal_pin` |
| Page element index and fixed header span before payload access | `verify/formal/src/page_index_verify.rs`; `src/formal_pin.rs` `MappedPage::leaf_element`/`branch_element` pins | `scripts/verify.sh verus` + `cargo test --lib formal_pin` |
| Kani bounded format/arithmetic properties | `verify/formal/kani/<feature>.rs`, registered in `verify/formal/kani/harnesses.json` | `scripts/verify.sh kani` with the pinned `kani.json` toolchain |

Kani is intentionally scoped to bounded local properties: page/meta/inode/bucket
codecs, split-index arithmetic, arena generation/ownership, and signed
transaction-stat differences. Verus owns the unbounded mapped leaf/branch
key/value span arithmetic because Kani's MIR encoding does not terminate on the
`MappedPage` wrapper path within the pinned toolchain; Kani proves the direct
`MappedLeafElement`/`MappedBranchElement` decoders instead. It does not model
filesystem I/O, mmap/remap, file locking, cross-process behavior, commit I/O,
cursor traversal, or thread interleavings; those remain with Verus, TLA+, fuzz,
Shuttle DST, and integration tests. The Verus B+tree proof is a structural model
of split/merge/rebalance partitions, not a proof of every mutating arena step;
the `NodeArena` congruence pins and engine/model tests bind that model to the
production path. The release and
integrated gate fails closed when Kani is absent or does not match the pin. A
local developer may skip with `BOLTDB_KANI_ALLOW_SKIP=1`, but that skip is never
release evidence. `verify/formal/src/` is Verus-only, and there is no separate
Kani samples tree.

The continuous verification ladder is complementary: fuzzing samples real
public-API paths and compares them with `BTreeMap`; Shuttle deterministically
explores reader/writer interleavings; Criterion measures only after the
correctness and safety gates. `scripts/run-fuzz.sh` owns ten structured
targets (`kv_model`, `nested_bucket_model`, `cursor_order`,
`transaction_export`, `freelist_churn`, `writer_serialization`,
`malformed_file_recovery`, `meta_semantic_constraints`, `durable_reopen`, and
`regime_model`). The integrated verification
gate expands those same inline `tests/` targets to 1,024 property cases and
4,096 Shuttle schedules, and `cargo bench --bench foundation -- --quick` runs the
bounded benchmark smoke before a host-local baseline is recorded. Kani runs
after the ordinary correctness gates and before the final release verdict.

### 10b. Industrial equivalence and public examples (FR-057–FR-061)

The crates.io package is `boltdb-rs`; the public library target is `boltdb`.
This separation is enforced by Cargo metadata and supported-surface source
audits. The bbolt-to-Rust oracle is a versioned conversion ledger in
`verify/evidence/conversion-ledger.json`, seeded from the 282-row parity matrix.
Rows map Go entry points, datasets, workflows, and module boundaries to direct
or represented executable Rust artifacts, explicit comparators, latest evidence,
and provenance; FR-010 exclusions are named rather than silently omitted.

`scripts/run-verification.sh` generates deterministic datasets, executes Rust
and pinned bbolt validation, applies the declared `file-bytes`,
`semantic-event`, or `error-kind` comparison, emits
`verify/evidence/verification-report.json.gz`, updates ledger evidence, and fails on
stale/pending release rows. Benchmark wall-clock data is workload evidence only;
performance acceptance remains the host-local FR-044 Criterion gate.

All ten pinned Go `Example...` functions have distinct runnable Rust examples,
plus four grouped workflows. Tests supplement but never replace these public
samples. The synchronized user-facing catalog and usage patterns live in
[`getting-started.md`](getting-started.md). Materially LLM-assisted artifacts follow the same contract extraction,
dynamic/property/bounded/DST/formal evidence, compatibility/safety gates, human
review, and ledger provenance as human-written artifacts.

## 11. Simplified ownership architecture (2026-12-01)

Per FR-034/FR-040 and research.md §16 (supersedes the bbolt-rs layered-trait pattern as over-engineering for our single-backend scope): **concrete public structs** (`DB`/`Tx`/`Bucket`/`Cursor`/`Entry`) with inherent `&self` methods and runtime read-only checks; the FR-034/CD-13 exception adds only the two reference-mandated public `dyn` extension points, `Logger` and `OpenFileHook`. Internals use `Arc<RawDB>`/`Arc<RawTx>` + `parking_lot` (`Send + Sync` by construction), ONE private `SpillSink` seam (commit spill boundary; future memory backend would implement the same trait), a hand-rolled generational `NodeArena`, safe little-endian field codec, and a freelist enum. Thin handles bounded by `'tx` lifetimes prevent escape (no sealing machinery). Responsibilities split by cohesive module, not trait layer; abstractions follow the Rule of Three (constitution I). `byte_arena` uses `bumpalo`; compile-time read-only type-state is deferred additive enhancements.

## 12. Diagnostics, strict mode, and compaction

`src/check.rs` owns the reference-equal `Tx::check` implementation. It runs over
one page view: committed reads use the transaction's immutable mapping snapshot,
while writable commits read the pages just written to the data file. It checks
freelist double-frees, reachability from both metas and the freelist page span,
bucket recursion (inline buckets included), unreachable pages below the
high-water mark, page bounds/multiple references, and per-page key ordering.
Messages are byte-equal to the pinned Go `tx_check.go`; `CheckOptions` replaces
the Go channel/option pattern with a `Vec<CheckError>` and function-pointer
renderers (CD-11), defaulting to `hex_kv_stringer()`.

Strict mode (`DB::strict_mode`/`set_strict_mode`) runs that checker in
`commit_write` after data and freelist pages are written and before metadata is
published. A finding joins the messages with newlines, returns
`Error::CheckFailed`, restores the freelist snapshot, discards transaction arena
state, and leaves the prior committed generation readable (CD-11 replaces the Go
panic). Read-only databases are unaffected.

`boltdb::compact(dst, src, tx_max_size)` walks `src` in one read transaction,
collects buckets and records in reference `for_each` order, and recreates them
in `dst` with sequences preserved and `fill_percent = 1.0`. It commits and begins
a new destination transaction whenever the accumulated key+value bytes would
exceed a non-zero `tx_max_size`; on an error (including `BucketExists` for a
duplicate source bucket name) the open destination transaction rolls back while
earlier committed batches remain. The durable file format is unchanged.

## 13. Logging and file-opening hooks

`src/logger.rs` owns the pluggable `Logger` trait, `DefaultLogger`, and the
single dispatch policy for FR-067. An installed logger with `!is_discard()`
receives the engine's `fmt::Arguments` directly; otherwise diagnostics go to
the `log` crate facade at target `"boltdb"`, remaining silent until the
application installs a backend such as `env_logger` or `tracing-log`. The
engine emits the pinned oracle's open, mmap, lock, begin, sync, grow, commit,
bucket, and key operation sites with reference levels and text (including
Go `%q` byte rendering and `GOOS`/`GOARCH` names). `DefaultLogger` writes
`LEVEL: message` lines to stderr by default, supports captured writers,
optional UTC timestamps, and debug gating; `fatal` exits with status 1 and
`panic` panics with the message after writing. The engine never calls the
fatal or panic logger methods.

`Tx::write_flag`/`set_write_flag` keep a raw per-transaction re-open flag. Zero
reads the pinned transaction snapshot exactly as before; a non-zero flag
re-opens the database path read-only with that raw flag (or through
`Options::open_file`) and streams live data pages through a bounded heap
staging buffer; on Windows, after invoking the opener, it reads through the
database's locked handle because mandatory locks reject a fresh handle. `Options::open_file` installs a caller-supplied opener
receiving Go-style flags and the creation mode; an unset hook keeps the
existing `OpenOptions` path unchanged. The durable file format is unchanged.

## 14. CLI example, surgery feature, and fault injection

`examples/bbolt.rs` ports the pinned `cmd/bbolt` inspection CLI over the public
library without adding a shipped binary: `info`, `stats`, `dump`, `page`,
`page-item`, `buckets`, `keys`, `get`, `pages`, `bench`, `compact`, `check`,
`inspect`, `version`, and the `surgery` group. `tests/cli_parity.rs` builds the
example and the Go CLI from the pinned oracle and compares stdout, stderr, and
exit status on shared Rust-created fixtures (paths normalized).

The opt-in `surgery` Cargo feature compiles `src/surgery.rs`, which confines raw
page reads/writes and exposes `revert_meta_page`, `copy_page`, `clear_page`,
`clear_page_elements`, `freelist_abandon`, `freelist_rebuild`, `meta_validate`,
`meta_update`, and `xray::{find_paths_to_key, find_paths_to_key_bucket,
dump_page}`. `tests/surgery.rs` ports the reference surgeon cases and runs Go
`check` on every produced file. `tests/failpoint.rs` drives the
`cfg(any(test, debug_assertions))` hooks (mapping construction, I/O write,
fsync, meta write, resize, remap, unmap at close, mlock at open/remap, and
ENOSPC) and asserts error-or-recovery outcomes without panics.
`tests/common/powerfailure.rs` provides the faulty-file schedule harness and
`tests/powerfailure.rs` asserts that drop-write and error-write schedules leave
an openable committed generation passing `Tx::check` (no device-mapper).

## Part III: Superseded and historical decisions

These directions are retained for traceability only. They are not current architecture and must not be reintroduced without a new ADR and a normative spec update.

| Superseded direction | Why it is no longer current |
|---|---|
| Layered sealed public traits, read/write trait splits, `*IApi` layers, sealing machinery, and small `Copy` cell handles (research §15). | Rejected as over-engineering for a single-backend crate. Replaced by concrete public structs, one private `SpillSink` seam, and a generational `NodeArena` (ADR-003). The only public `dyn` extension points are `Logger` and `OpenFileHook` (CD-13). |
| Holding the current mapping `RwLock` read guard for the whole read transaction (the earlier P5b zero-copy design), or making zero-copy an optional Cargo feature with a file-read fallback. | Failed reader/writer independence and remap churn requirements. Replaced by immutable `MappingSnapshot(Arc<Mmap>)` with atomic publication and independent old-reader lifetimes (ADR-004). |
| Ordered-map/BTreeMap staging, eager load-all-at-begin, full per-bucket re-spill, and map-key cursor rebuilds. | Not a real B+tree and O(DB) in memory, begin cost, and write amplification. Replaced by lazy node materialization, the generational `NodeArena`, split/rebalance/spill mechanics, and incremental copy-on-write commit (ADR-003 and §6). |
| Reduced foundation scope that excluded inspection, page information, consistency check, strict mode, compaction, fill percent, logging, `Tx::write_flag`, and `Options::open_file`; the 62-symbol and 32-symbol exclusion phases; and the follow-up `002-bolt-admin` plan. | Superseded by CD-10, CD-12, and CD-15. The current record provides all 241 exported bbolt v1.4.0 library symbols and maps all 282 parity entry points (ADR-009). |
| `Bucket::move_bucket` omission (D2) and zero `TxStats::split`/`rebalance` counters (D6). | Superseded by CD-10 and CD-3 respectively. `Bucket::move_bucket` shares the reference implementation and counters follow the reference semantics (ADR-009). |
| Hand-maintained API exclusion list and token-substring API test. | Repeatedly drifted from the oracle. Replaced by a generated reference-symbol ledger, a bidirectional contract test, and a conversion ledger derived from the parity matrix (ADR-009 and ADR-011). |
| Typed whole-struct casting, `bytemuck::Pod`/`Zeroable` derives, and unused/ignored `bytes`, `fnv`, and `bytemuck` dependencies. | Rejected for alignment/bounds/endianness safety and dependency hygiene. Replaced by safe checked little-endian codecs and actively wired, verified safe crate APIs (ADR-005 and ADR-012). |
| Selecting the next metadata slot by `txid % 2`, advancing `datasz` before `write_meta` succeeds, and syncing only when the file grows. | Can overwrite a sole valid meta copy in parity-free recovered files or publish metadata before data is durable. Replaced by physical meta-slot tracking and explicit data/freelist sync before metadata (ADR-006). |
| Re-packing live inodes to compute `Bucket::stats` instead of walking committed pages. | Diverged from the reference on files whose layout was already identical. Replaced by the page-walk statistics model with the writable staged-edit deviation documented (ADR-009 and §7b). |
| Unconditional environment-based fault hooks in release builds and a device-mapper-based power-loss harness. | The release hook was a production DoS backdoor and the harness did not fit the library boundary. Replaced by `cfg(any(test, debug_assertions))` hooks and deterministic `FaultyFile`/`open_file` schedules (ADR-010 and §14). |

## Maintenance

This record and [`contracts/file-format.md`](specs/001-bolt-foundation/contracts/file-format.md) are living north-star documents. `arch.md` must maintain FR-022/SC-009 coverage before functional slices are accepted. Any file-format change requires byte-level fixtures and explicit compatibility review (constitution III). Keep this record consistent with `spec.md`, `api-contract.md`, and `data-model.md`; resolve drift via `$speckit-analyze`.

**Change rules**:

1. A new architecture decision gets a new ADR entry and an index row, with decision, rationale, rejected alternatives, consequences, and source references.
2. A changed decision updates its ADR and the normative spec/plan decision record in the same change. A replaced decision moves to Part III; it is not silently deleted.
3. Keep the stable section numbers `§4`, `§5`, `§7a`, and `§7b` unless every referring specification and test is updated together.
4. User-facing documentation lives in [`docs/src/`](src/introduction.md) and [`docs/getting-started.md`](getting-started.md). This file is maintainer/architect documentation and may use internal module and requirement identifiers where traceability matters.

**Cross-references**:
- [`hidden-state-inventory.md`](specs/001-bolt-foundation/hidden-state-inventory.md) — FR-047/SC-021 hidden-state and transition inventory.
- [`data-model.md`](specs/001-bolt-foundation/data-model.md) — durable/runtime state entities and struct lifecycle.
- [`verification.md`](verification.md) — command-level verification ladder and invariant ownership.
- [`migration.md`](migration.md) — Go bbolt API and durability migration notes.
- [`unsafe.md`](unsafe.md) — four-site unsafe inventory and invariants.
