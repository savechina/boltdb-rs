# Tasks: Bolt Foundation Port

**Input**: Design documents from `docs/specs/001-bolt-foundation/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, api-contract.md (§13 reuse inventory)

**Tests**: REQUIRED — the spec (FR-021/023/025/026) and constitution V mandate test-first. Write each test and confirm it FAILS before its implementation task.

**Organization**: Tasks are grouped by user story (US1–US4) so each story is independently implementable and testable. Reuse is selective per `api-contract.md §13` (keep layouts, repair algorithms, replace unsound ownership/surface).

**Review remediation (2026-12-14)**: Phase 38 closes ERF-001–ERF-023 from `spec.md §Engineering Review Findings`. Tasks marked `[EDn]` depend on a decision ED2–ED10; the owner confirmed every decision on 2026-12-14 (ED2–ED8 defaults; ED9 keep and wire verified `bytes`/`fnv`/non-derive `bytemuck`; ED10 Shape A constants in `src/common/types.rs`), so they are unblocked and take their confirmed branch (`[EDn=B]` alternatives are not applicable); unmarked tasks never needed a decision.

**Convergence remediation (2026-12-15)**: Phase 39 closes CER-001–CER-013 from `spec.md §Convergence and Release-Readiness Findings (2026-12-15)`. Tasks marked `[CDn]` depend on a decision CD-1–CD-6; the owner confirmed every decision on 2026-12-15 ("update all issue to spec"), so they are unblocked and take their confirmed branch. The slice order is `T338 → T339 → T340 → T347 → T346 → T341` on the engine lane, with `T342`, `T345`, `T343`, and `T344` in parallel; design in `plan.md` "Remediation Architecture: 2026-12-15 …", validation in `quickstart.md` scenarios 31–40.

**Engineering review remediation (2026-12-20)**: Phase 46 closes ERF-024–ERF-029 from `spec.md §Engineering Review Findings (2026-12-20)`. All four findings were accepted at review time (decisions D3–D6, no open decisions); the only engine change is the begin/close fail-closed fix in T392, which the new race test exposed. Design is in `plan.md` "Engineering Review Remediation Architecture: Script Argument Contract, Close-Race Coverage, Release Contract Tests and Recovery — ERF-024–ERF-029 (2026-12-20)".

**Analyze remediation (2026-12-01)**: closed C1 (`Tx::write_to`/`copy_file` → T037), C2 (full `DB::batch` semantics → T031), C3 (`Stats`/`TxStats` snapshots + `difference` → T038), C4 (key/value limit + empty-key validation → T051), C5 (DB batch/alloc runtime setters → T039), I3 (`Tx::move_bucket` is the only public move → T047). `[P]` markers now respect the different-file rule.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: US1–US4 for user-story phases; Setup/Foundational/Polish carry no story label
- Every task names an exact file path

## Path Conventions

Single Rust library crate: `src/`, `tests/`, `examples/`, `benches/` at repository root. Internals stay `pub(crate)`; only the `api-contract.md §1` surface is public.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Toolchain, dependency cleanup, and shared test scaffolding.

- [X] T001 Confirm edition 2024 + MSRV 1.85 and audit dependencies against the plan crate strategy in Cargo.toml
- [X] T002 Wire `bytemuck` derive; replace `once_cell`→`std::sync::OnceLock` and `memoffset`→`core::mem::offset_of!` in Cargo.toml, src/common/types.rs, src/common/meta.rs (bytes/log RETAINED and used per user 2026-12-02: BytesMut page buffer + log diagnostics) [SUPERSEDED by ED9/T336 (2026-12-14): `bytemuck` derive is prohibited; retain non-derive `bytemuck` and use safe little-endian codecs plus `bytemuck::fill_zeroes`.]
- [X] T003 [P] Create shared temp-path/open/checkpoint/error-assertion helpers in tests/common/mod.rs
- [X] T004 [P] Create independent ordered key/value model (insert/replace/delete/boundary/snapshot compare) in tests/common/ordered_model.rs
- [X] T005 [P] Create fixture-manifest parsing + pinned-revision validation helpers in tests/common/fixture_manifest.rs
- [X] T006 [P] Add public export inventory, type-size/lifetime assertions, excluded-symbol rejection, and API sample skeletons in tests/api_contract.rs
- [X] T007 [P] Add runnable foundation workflow skeleton (open/update/view/nested-cursor/copy/sync/close) in examples/foundation.rs

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Public facade, sound ownership, and crate-backed codec that MUST exist before any user story.

**⚠️ CRITICAL**: No user-story work begins until this phase is complete.

- [X] T008 Define public `Error`/`Result` with `Io(#[from] io::Error)`, contract §8 variants/messages, no `PartialEq`, in src/errors.rs
- [X] T009 [P] Define private-field `Options` + `FreelistType` + defaults (timeout 0, Array, OS page size) + builder + validation + `UnsupportedPlatform` policy in src/db.rs
- [X] T010 Export only the contract §1 surface; keep page/node/raw/freelist/traits `pub(crate)` in src/lib.rs
- [X] T011 Introduce private ownership shells `DB(Arc<RawDB>)`, `Tx<'tx>(Arc<RawTx>)`, `Bucket`/`Cursor` as `Arc`-shared lifetime-tagged handles (NOT `&'tx Tx` borrows) over `parking_lot`-protected state (`Send+Sync` by construction, no `unsafe impl`), so consuming `commit(self)`/`rollback(self)` compiles with live handles in src/db.rs, src/tx.rs, src/bucket.rs, src/cursor.rs
- [X] T012 [P] Implement `bytemuck` `Pod`/`Zeroable` durable structs (PageHeader/BranchElement/LeafElement/BucketHeader/Meta) with bounds/alignment-checked decode, `pos`-correct key/value, freelist overflow count/ids, and unit tests in src/common/page.rs, src/common/meta.rs, src/common/bucket.rs [SUPERSEDED by T221/ED9/T336: durable structs use safe little-endian field codecs; `Pod`/`Zeroable` derives remain prohibited.]
- [X] T013 [P] Implement array + hashmap freelist encode/decode, no-freelist sentinel, overflow-count behavior, and unit tests in src/freelist.rs
- [X] T014 Implement transaction node arena (slab + generational `NodeId`, `PgId`-keyed) and owned `Inode` model in src/node.rs
- [X] T015 Implement internal write-path allocation and ordered page-writer primitives with unit tests in src/db.rs, src/freelist.rs

**Checkpoint**: Public facade compiles; excluded internals unreachable from an external crate; codec unit tests pass; `tests/api_contract.rs` fails only for unimplemented behavior, not unavailable types.

---

## Phase 3: User Story 1 — Open, Validate, and Recover a Compatible Database (Priority: P1) 🎯 MVP

**Goal**: Open/create/reopen compatible files, reject unsafe files without mutation, recover from one valid metadata copy.

**Independent Test**: Open valid, new, reference-created, read-only, and invalid files; verify expected outcomes and that invalid inputs stay byte-identical; recover with one valid meta copy.

### Tests for User Story 1 ⚠️ (write first, must FAIL)

- [X] T016 [P] [US1] Add failing open/create/reopen tests (new/empty/reference-created/read-only/invalid) in tests/file_format.rs
- [X] T017 [P] [US1] Add failing magic/version/checksum/page-size/file-size/meta-selection/no-mutation/alternate-recovery tests in tests/recovery.rs
- [X] T018 [P] [US1] Add pinned v1.4.0 fixture manifest + generation script (commit 0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb) in tests/fixtures/bbolt/v1.4.0/manifest.toml, tests/fixtures/bbolt/v1.4.0/generate.sh

### Implementation for User Story 1

- [X] T019 [US1] Implement path normalization, file-creation flags, `fs4` shared/exclusive locking, timeout waiting, lock-conflict errors in src/db.rs, src/os.rs
- [X] T020 [US1] Implement `memmap2` 64-bit little-endian read/write mapping, growth bounds, cleanup, platform failure mapping in src/db.rs, src/os.rs
- [X] T021 [US1] Implement existing-file page-size discovery, metadata selection/validation returning `Err(Error::Invalid)` (not panic), high-water/freelist/root invariants, unsafe-file rejection in src/db.rs, src/common/meta.rs, src/common/page.rs
- [X] T022 [US1] Implement new-file initialization (two metadata pages, root bucket, minimum page set, first generation) in src/db.rs, src/common/meta.rs
- [X] T023 [US1] Implement freelist loading, pre-load/no-freelist behavior, free/pending selection at open in src/db.rs, src/freelist.rs
- [X] T024 [US1] Implement cooperative close/reopen, closed-state errors, `path`/`is_read_only` accessors, no open-handle leakage in src/db.rs
- [X] T025 [US1] Add rustdoc + compiling example for open/open_with/close/path/is_read_only in src/lib.rs, src/db.rs

**Checkpoint**: `cargo nextest run file_format recovery` + targeted API tests pass; invalid fixtures byte-identical; one valid meta page recovers; `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo build` green.

---

## Phase 4: User Story 2 — Complete Transactional Key-Value Work (Priority: P1)

**Goal**: Atomic read/write transactions with snapshot isolation, commit/rollback/drop-rollback, durable commit ordering, batch, statistics, and copy/write-to workflows.

**Independent Test**: Insert/replace/delete inside a write tx; later readers see exactly committed changes; abandoned/rolled-back work disappears; readers retain their snapshot across a commit; interruption reopens at the expected generation; copy output equals transaction size; batch coalesces and retries correctly.

### Tests for User Story 2 ⚠️ (write first, must FAIL)

- [X] T026 [P] [US2] Add failing transaction lifecycle tests (managed update/view closure success/error, manual begin/begin_writable/commit/rollback/drop-rollback/stale-handle/duplicate-writer, minimal put/replace/get/delete/persistence) in tests/transaction.rs
- [X] T027 [P] [US2] Add failing durability/recovery tests (data-page sync, meta sync, interruption boundary, no-sync option, read-only rejection, IO-error source preservation) in tests/recovery.rs
- [X] T028 [P] [US2] Add failing workflow-contract tests (write_to exact tx-size bytes; copy_file same-file rejection/temp+flush+atomic replace/partial-failure cleanup/symlink policy; Stats/TxStats snapshot + difference gauge-copy/negative deltas; batch coalesce/max_batch_delay/retry-alone/atomic-group/per-caller result) in tests/api_contract.rs

### Implementation for User Story 2

- [X] T029 [US2] Implement read/writable tx begin/drop lifecycle, metadata snapshot selection, transaction IDs, writer acquisition, stale/closed errors in src/db.rs, src/tx.rs
- [X] T030 [US2] Implement managed `view`/`update` orchestration with closure-result-driven commit/rollback in src/db.rs
- [X] T031 [US2] Implement full `DB::batch` semantics: coalesce concurrent callers up to `max_batch_size`, `max_batch_delay` timer trigger, idempotent callbacks, retry a failing callback alone via a normal update, commit the remaining group atomically, return each caller its own result (FR-037) in src/db.rs
- [X] T032 [US2] Implement minimal ordered B+tree put/replace/get/delete with deterministic first/last (repair inverted `del`/`read` guards) in src/node.rs, src/bucket.rs, src/cursor.rs
- [X] T033 [US2] Implement node spill/split/rebalance, page allocation, overflow, pending/free transition (repair `size`/`split_index`/`retain`) in src/node.rs, src/freelist.rs
- [X] T034 [US2] Implement commit ordering, ascending dirty-page write, freelist commit/sentinel, alternate metadata write, sync boundaries, commit callbacks in src/tx.rs, src/db.rs, src/freelist.rs
- [X] T035 [US2] Implement physical rollback, drop cleanup, freelist recovery after write failure, preservation of last valid metadata generation in src/tx.rs, src/freelist.rs
- [X] T036 [US2] Implement DB sync, no-sync semantics, runtime `set_no_sync` control, transaction size observation in src/db.rs, src/tx.rs
- [X] T037 [US2] Implement `Tx::write_to` (exactly tx-visible size) and `Tx::copy_file` (reject same-file destination, complete temp file + flush + atomic replace, partial-failure temp cleanup preserving prior destination, symlink policy, Unix source mode) per contract §4 (FR-036) in src/tx.rs
- [X] T038 [US2] Implement `Stats`/`TxStats` i64 snapshot structs + `difference` (signed counters/ns subtraction, gauge fields copied incl `open_tx_n`) + `DB::stats`/`Tx::stats` snapshot accessors (FR-038) in src/db.rs, src/tx.rs
- [X] T039 [US2] Implement DB runtime controls `max_batch_size`/`set_max_batch_size`, `max_batch_delay`/`set_max_batch_delay`, `alloc_size`/`set_alloc_size` (getters + validated setters) per contract §3 in src/db.rs
- [X] T040 [US2] Add transaction lifetime/durability/failure rustdoc + doctests; extend examples/foundation.rs in src/db.rs, src/tx.rs, src/bucket.rs, src/errors.rs

**Checkpoint**: `cargo nextest run transaction recovery api_contract` passes; readers retain snapshots across commit; interrupted/rolled-back writes reopen at expected generation; copy output equals tx size; batch coalesces/retries; all mandatory gates (except benchmarking) green.

---

## Phase 5: User Story 3 — Use Buckets, Nested Buckets, and Ordered Records (Priority: P2)

**Goal**: Nested namespaces, inline buckets, sequences, move-bucket, full cursor traversal, key/value limits, and bucket statistics with reference-equivalent ordering.

**Independent Test**: Create/nest/delete/move buckets; store/traverse/reopen ≥10,000 records across nested buckets with zero missing/duplicated/reordered/altered records vs an independent model; cursor boundaries match the contract; oversized/empty keys fail actionably.

### Tests for User Story 3 ⚠️ (write first, must FAIL)

- [X] T041 [P] [US3] Add deterministic split/merge/rebalance/min-max-key/seek-miss/boundary/duplicate-namespace/nested-cursor tests in tests/btree_model.rs
- [X] T042 [US3] Add deterministic-seed random driver (≥10,000 mixed ops) with independent-model checkpoint comparison, reopen, and post-commit invariant checks in tests/btree_model.rs
- [X] T043 [P] [US3] Add failing create/get-if-not-exists/delete/move-bucket, nested-namespace, sequence, for_each (contract shapes), bucket-stats, cursor-delete, and key/value limit + empty-key/name validation (KeyRequired/KeyTooLarge/ValueTooLarge/BucketNameRequired) tests in tests/api_contract.rs
- [X] T044 [P] [US3] Add failing inline/non-inline-nested/overflow/deleted-space/sequence fixture round-trip tests in tests/file_format.rs, tests/fixtures/bbolt/v1.4.0/manifest.toml

### Implementation for User Story 3

- [X] T045 [US3] Implement complete `Bucket` public methods (existence/create/create-if-not-exists/delete/tx back-reference/writable state) in src/bucket.rs
- [X] T046 [US3] Implement nested-bucket lookup, namespace isolation, inline storage, promotion to non-inline, recursive deletion in src/bucket.rs, src/node.rs, src/freelist.rs
- [X] T047 [US3] Implement `Tx::move_bucket` as the ONLY public bucket-move operation (internal move logic in src/bucket.rs) with transaction-level validation (same-DB/same-bucket/destination-conflict/wrong-kind errors, `None` root addressing, both-`None` → SameBuckets); do NOT expose `Bucket::move_bucket` (FR-035) in src/tx.rs, src/bucket.rs [SUPERSEDED 2026-12-17 by CD-10/T363: `Bucket::move_bucket` is provided alongside `Tx::move_bucket` and both share one implementation.]
- [X] T048 [US3] Implement sequence get/set/next persistence, overflow, read-only rejection in src/bucket.rs, src/node.rs
- [X] T049 [US3] Implement full cursor first/last/next/prev/seek/delete and branch-stack traversal (repair double-borrow + `u32` underflow), nested-bucket value representation, boundary behavior in src/cursor.rs
- [X] T050 [US3] Implement root `Tx::for_each(&[u8], &Bucket)`, `Bucket::for_each(&[u8], Option<&[u8]>)`, `Bucket::for_each_bucket(&[u8], &Bucket)` with deterministic order and early-error stop (no `Tx::for_each_bucket`) in src/tx.rs, src/bucket.rs
- [X] T051 [US3] Enforce key/value size limits and empty-key/name validation in `put`/`create_bucket` returning `KeyRequired`/`KeyTooLarge`/`ValueTooLarge`/`BucketNameRequired` (FR-013) in src/bucket.rs
- [X] T052 [US3] Implement `BucketStats` (i64) collection, allocation/in-use accounting, inline counts, snapshot-copy semantics in src/bucket.rs, src/node.rs, src/common/page.rs
- [X] T053 [US3] Add bucket/nested/sequence/traversal/limits/cursor rustdoc + doctests; complete nested-cursor example in src/bucket.rs, src/cursor.rs, examples/foundation.rs

**Checkpoint**: `cargo nextest run btree_model api_contract file_format transaction` passes with 10,000+ randomized ops, zero model mismatches, valid reopen invariants, actionable limit failures; all mandatory gates green.

---

## Phase 6: User Story 4 — Share a File Safely Across Concurrent Use (Priority: P2)

**Goal**: Concurrent readers with serialized writers and cross-process file-lock coordination.

**Independent Test**: Run ≥32 concurrent readers + one writer; every reader retains a valid snapshot; two writers never interleave; incompatible cross-process opens fail actionably without corruption.

### Tests for User Story 4 ⚠️ (write first, must FAIL)

- [X] T054 [P] [US4] Add failing ≥32-concurrent-reader + serialized-writer snapshot tests in tests/concurrency.rs
- [X] T055 [US4] Add failing cross-process incompatible-open + timeout/wait-behavior tests in tests/concurrency.rs
- [X] T056 [P] [US4] Add `Send`/`Sync` compile assertions and lock-ordering tests for DB/Tx/Bucket/Cursor handles in tests/api_contract.rs

### Implementation for User Story 4

- [X] T057 [US4] Implement `parking_lot` writer serialization + reader snapshot coordination and mmap remap safety under active readers in src/db.rs, src/tx.rs
- [X] T058 [US4] Implement cross-process `fs4` lock policy, read-only shared lock, timeout errors, no-corruption guarantee in src/db.rs, src/os.rs
- [X] T059 [US4] Document and test lock ordering (writer→meta→mmap→stat), never holding mmap across file I/O in src/db.rs, src/tx.rs

**Checkpoint**: `cargo nextest run concurrency transaction api_contract` passes; readers preserve snapshots; incompatible writers serialize or fail per options; mandatory gates green.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T060 [P] Rewrite crate-level docs for Rust semantics and complete public-item rustdoc in src/lib.rs
- [X] T061 [P] Fix README example to compile against the real public API in README.md
- [X] T062 [P] Replace host-specific page-size assertion with a power-of-two check in src/common/types.rs
- [X] T063 [P] Update getting-started and architecture documentation in docs/getting-started.md, docs/arch.md
- [X] T064 Run full quickstart.md validation (scenarios 1–7 + mandatory gates) per docs/specs/001-bolt-foundation/quickstart.md
- [X] T065 Add a `criterion` performance baseline ONLY after all correctness/recovery/compatibility gates pass and a measured need exists (deferred per FR-025/SC-011) in benches/foundation.rs

---

## Phase 8: Review-Hardening Regression Tests (api-contract.md §13)

**Purpose**: Lock each review-found defect with a regression test so it cannot recur silently. Author each regression alongside its fixing task (Phases 2–6); this phase is the consolidated final pass. Grouped by test file for parallel safety.

- [X] T066 [P] Regression: `node.del` removes an existing key, `node.read` accepts a non-empty first key, `node.size`/`split_index` boundary parity vs reference, `Nodes::retain` via `Arc::ptr_eq`, cursor empty-page `next` (no `u32` underflow) + single-borrow traversal in tests/btree_model.rs (targets src/node.rs, src/cursor.rs)
- [X] T067 [P] Regression: branch/leaf `pos`-offset key/value decode, freelist overflow count/ids, and `write_inode_to_page` pointer-diff + full page-write round-trip (no `todo!()`) at byte level in tests/file_format.rs (targets src/common/page.rs, src/common/node_entry.rs)
- [X] T068 [P] Regression: both-invalid metadata returns `Err(Error::Invalid)` (no panic), `Options` default timeout 0, `BUCKET_HEADER_SIZE == 16` in tests/recovery.rs, tests/api_contract.rs (targets src/db.rs, src/common/bucket.rs)

## Phase 9: Full-FR Gap Closure (resume review 2026-12-02)

**Purpose**: Close the remaining behavioral gaps between the implemented foundation and the pinned bbolt v1.4.0 reference / api-contract.md: freelist completeness (old multi-page trees, deleted buckets), reader-pinned release model, tx lifecycle (drop-rollback, read-only writer rejection), mmap-backed committed reads with remap, snapshot-correct write_to/copy_file hardening, and contract-shaped statistics. Each slice: regression test first, then implementation, then gates (FR-025 order).

- [X] T069 Freelist reader pinning: `readonly_txids` + `add/remove_readonly_txid` + `release_pending_pages` (port of internal/freelist/shared.go) + `restore(ids)` for commit-failure recovery, with unit tests in src/freelist.rs
- [X] T070 Tx lifecycle parity: writable txid incremented at begin (bbolt tx.init), read-tx freelist pin registered before page load and removed at close, `Drop for TxState` rolls back unclosed txs (FR-039), `begin_writable`/`update`/`batch` on read-only DB return `DatabaseReadOnly`, per-tx open/merge accounting into `RawDB.stats`; tests in tests/transaction.rs, tests/concurrency.rs
- [X] T071 Freelist completeness: free entire old data trees (leaf/branch/overflow) on commit, free deleted-bucket subtrees at commit, `create_bucket` root=0 / `move_bucket` keeps old root (no phantom pgids), commit-failure restores pre-commit freelist; churn-growth + delete-reclaim tests in tests/transaction.rs and Go-reads-churned-file interop in tests/interop.rs (targets src/tx.rs)
- [X] T072 FR-033 mmap-backed committed reads: `load_node`/`read_meta`/`read_snapshot` copy from the immutable mapping under the dataref lock (file fallback), remap with bbolt grow/mmapSize rounding when the high-water mark outgrows the mapping, honor `initial_mmap_size`; growth + concurrent reader/writer tests in tests/concurrency.rs (targets src/db.rs) [SUPERSEDED by FR-046/Phase 20 (T136–T147): mapping is mandatory with no file-read fallback; read transactions use immutable mapping snapshots.]
- [X] T073 Snapshot-correct `write_to` (own meta0/meta1 + data pages, bbolt Tx.WriteTo) and `copy_file` hardening per FR-036: final-component symlink rejection, temp write + fsync + atomic rename, temp cleanup on failure, Unix source mode; stale-tx snapshot + symlink tests in tests/transaction.rs (targets src/tx.rs)
- [X] T074 Statistics contract shape (api-contract §7, FR-038): public `TxStats` plain i64 snapshot fields + signed `difference`, real counters (page alloc/cursor/node/split/spill/write + timings; rebalance documented as implicit re-spill), `BucketStats` i64 with bbolt subtree semantics (KeyN counts bucket elements), `DB::stats` gauges (free/pending/free_alloc/freelist_inuse/tx_n/open_tx_n); update stats tests to reference semantics (targets src/tx.rs, src/bucket.rs, src/db.rs, src/cursor.rs)
- [X] T075 Exit gates + documentation sync: cargo fmt/clippy -D warnings/test/doc/interop/example/bench --no-run; close api-contract.md §13 gaps, update docs/arch.md (release model, lock order, stats mapping, mmap lifecycle) and this file

## Phase 10: Option-Behavior & Batch-Cap FR Closure (resume audit 2026-12-02b)

**Purpose**: Close the last reference-behavior gaps found by the second resume audit: FR-037's `max_batch_size` cap was not enforced, and the contract §3 option builders `no_freelist_sync`/`pre_load_freelist`/`mlock`/`mmap_flags` were accepted but inert. Test-first, then gates.

- [X] T076 FR-037 batch cap: reference defaults at open (1000 / 10ms / 16MiB), group cap with immediate trigger when full, batch-generation ids so a filler-triggered batch is never double-run, solo execution when batching disabled; `batch_respects_max_batch_size` + `batch_reference_defaults` tests (targets src/db.rs, tests/batch.rs, tests/options.rs)
- [X] T077 `no_freelist_sync` + `pre_load_freelist` behavior: sentinel freelist pgid on commit, reachability-scan reconstruction on open (bbolt `freepages`), writable always preloads / read-only preloads only on request, no-sync→sync transition flush at open, full overflow-span freelist page read; roundtrip/reuse/gauge tests + `go_reads_rust_no_freelist_sync_file` interop (targets src/db.rs, src/tx.rs, tests/options.rs, tests/interop.rs)
- [X] T078 `mlock` via memmap2 lock at open and remap (Unix; `UnsupportedPlatform` elsewhere per contract §8) and `mmap_flags` MAP_POPULATE applied via memmap2 populate on Linux (other raw flags best-effort, documented); `mlock_open_and_write` + `mmap_flags_populate_accepted` tests (targets src/db.rs, tests/options.rs)
- [X] T079 Exit gates + documentation sync: fmt/clippy -D warnings/test (134)/doc/interop (11)/example/bench --no-run; api-contract.md §13 Phase-10 note, docs/arch.md §3/§5 updates, this file

## Phase 11: Full-Chain Wiring & Contract Completion (audit 2026-12-02c)

**Purpose**: The resume review found components not wired into the live chain (parallel dead implementations) and missing cursor-contract methods. Wire the full public contract, collapse to a single live chain per constitution I (Occam), and record the FR-031 mechanism revision.

- [X] T080 Cursor/Entry/Tx/Bucket contract wiring: root-as-BucketState staging (empty path = tx root), merged record+bucket cursor traversal with nil-value bucket entries, `Tx::cursor`/`Tx::db`, `Tx`/`Bucket`/`Cursor` Clone, `Cursor::bucket`, `'tx`-bounded `Entry`/`Bucket::get` views, cursor delete kind check; tests/cursor_contract.rs (4 tests)
- [X] T081 Single live chain in src/db.rs, src/tx.rs, src/node.rs, src/common/page.rs, and src/freelist.rs: remove unwired BTreeArena/Arena/Slot/NodeId, Inodes/read_inode_from_page, raw-pointer loaders, allocate_pages/order_pages_by_id, WeakDb/Info/Logger/Ops, dead RawDB fields + dead codec setters/getters; wire bytes OwnedPage into node/meta/freelist write buffers; wire DEFAULT_*/MAX_MMAP_STEP/MAX_MAP_SIZE/BUCKET_HEADER_SIZE constants; rename TxState→RawTx; targeted dead_code allows for test-verified codec primitives only
- [X] T082 Spec/artifact sync in docs/specs/001-bolt-foundation/spec.md, plan.md, data-model.md, api-contract.md, and docs/arch.md: FR-031 mechanism revision recorded in spec.md clarifications + FR-031/FR-039/FR-040 wording; plan.md ownership, data-model.md runtime/lifecycle/lock-order, arch.md module map/§6/§11, api-contract.md §13 Phase-11 note
- [X] T083 Exit gates for Cargo.toml targets from repository root: fmt/clippy -D warnings (zero warnings)/test (131)/doc (3)/interop (11)/example/bench --no-run

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: no dependencies — start immediately
- **Foundational (Phase 2)**: depends on Setup — BLOCKS all user stories
- **User Stories (Phase 3–6)**: all depend on Foundational
  - US1 (P1) and US2 (P1) are the MVP core; US2 builds on US1's open/mmap/meta but is independently testable once US1 lands
  - US3 (P2) depends on US2's transaction/tree path; US4 (P2) depends on US1 locking + US2 transactions
  - Sequential priority order recommended: US1 → US2 → US3 → US4
- **Polish (Phase 7)**: depends on desired stories complete
- **Review-Hardening (Phase 8)**: regressions authored alongside their fixing tasks in Phases 2–6; consolidated final pass after Polish

### Within Each User Story

- Tests MUST be written and FAIL before implementation
- Codec/models before services; services before public workflow; core before integration
- Story complete and independently validated before the next priority

### Parallel Opportunities (different-file rule)

- Setup test scaffolding T003–T007 [P] (disjoint files)
- Foundational T009/T012/T013 [P] (db.rs Options vs common/* vs freelist.rs)
- US1 tests T016/T017/T018 [P]; US2 tests T026/T027/T028 [P] (transaction.rs vs recovery.rs vs api_contract.rs)
- US3 tests T041/T043/T044 [P] (T042 shares btree_model.rs with T041 → sequential); US4 T054/T056 [P] (T055 shares concurrency.rs with T054 → sequential)
- Polish T060–T063 [P]; Review-hardening T066/T067/T068 [P] (disjoint test files)
- Implementation tasks sharing src/db.rs (T019–T024, T029–T040, T057–T059) or src/bucket.rs (T045–T053) are sequential, NOT [P]

---

## Parallel Example: User Story 1

```bash
# Tests first (disjoint files), confirm FAIL:
Task: "T016 open/create/reopen tests in tests/file_format.rs"
Task: "T017 meta/recovery tests in tests/recovery.rs"
Task: "T018 fixture manifest in tests/fixtures/bbolt/v1.4.0/"
# Then implementation chain (shared src/db.rs → sequential):
Task: "T019 locking → T020 mmap → T021 meta validation → T022 new-file → T023 freelist load → T024 close → T025 docs"
```

---

## Implementation Strategy

### MVP First (User Story 1)

1. Phase 1 Setup → 2. Phase 2 Foundational (CRITICAL) → 3. Phase 3 US1 → 4. STOP & VALIDATE open/recover independently → demo if ready.

### Incremental Delivery

Setup + Foundational → US1 (open/recover) → US2 (transactions + batch/stats/copy, MVP KV) → US3 (buckets/nested/cursor/limits) → US4 (concurrency). Each story adds value without breaking prior stories; each passes its checkpoint gates before the next.

### Reuse Discipline (FR-024/§13)

Keep format-pinned layouts/checksum/tree scaffolding; repair inverted guards and decode arithmetic with a regression test first (Phase 8); replace unsound ownership and the public surface. Never weaken a test or reshape the contract to match current behavior.

---

## Notes

- [P] = different files, no incomplete dependency; [US#] maps to spec.md user stories
- Verify tests fail before implementing; commit after each task or logical group
- Stop at any checkpoint to validate a story independently
- Avoid same-file conflicts (src/db.rs and src/bucket.rs chains are sequential) and cross-story dependencies that break independence

---

## Phase 12: Foundational — Live Node Engine (plan P1; Constitution IV)

**Purpose**: Build the standalone live B+tree node engine (hand-written generational arena + node-owned tree changes), additive and unit-tested, without breaking the existing chain. Blocks all engine phases. Keep `NodeArena` hand-written for the foundation; defer `slab`, `slotmap`, and `generational-arena` until concrete lifetime, sharing, allocator-pressure, or maintenance-cost evidence exists. Reference: bbolt `node.go`.

**⚠️ Test-first (Constitution V)**: write mechanic tests and confirm they fail before implementation.

- [X] T084 [P] Mechanic tests (write first, fail): node split/split_index/rebalance, branch split depth growth, sibling merge, root collapse in src/node.rs unit tests + tests/btree_engine.rs
- [X] T085 Implement generational `NodeArena` (`Vec<NodeSlot>` + free list) and `NodeId { index, generation }` with stale-handle invalidation in src/node.rs; do not add external arena containers in this phase
- [X] T086 Implement `Node { is_leaf, pgid, key, parent: Option<NodeId>, children: Vec<NodeId>, inodes, unbalanced, spilled }` + size/size_less_than/min_keys/page_element_size/child_at/child_index/next_sibling/prev_sibling/remove_child in src/node.rs
- [X] T087 Implement `Node::put`/`del` (in-place inode edit; del sets unbalanced) in src/node.rs
- [X] T088 Implement `Node::split`/`split_two`/`split_index` (MinKeysPerPage=2, FillPercent default 0.5 clamp 0.1..1.0; creates parent on root split; branch+leaf) in src/node.rs
- [X] T089 Implement `Node::rebalance` (underfilled sibling merge, reparent children, single-child root collapse, upward propagation) in src/node.rs
- [X] T090 Implement `Node::read`/`write` via common codecs + `dereference`/`free` in src/node.rs

**Checkpoint**: node engine unit-tested standalone (FR-026 mechanics); existing 131 tests + 11 interop still green.

---

## Phase 13: User Story 3 — Lazy Bucket + Stack Cursor (plan P2/P3; Priority P2)

**Goal**: `bucket` materializes nodes lazily from pages with a cache; `cursor` traverses a page/node stack (Constitution IV: bucket owns tree ops, cursor owns traversal).

**Independent Test**: cursor traverses a multi-level bucket in order with correct boundaries and nil-value nested-bucket entries; bucket put/get/delete operate on materialized nodes.

- [X] T091 [P] [US3] Tests (write first): lazy node materialization + pgid cache, stack-cursor multi-level traversal/seek/next/prev/first/last/boundaries in tests/btree_engine.rs, tests/cursor_contract.rs
- [X] T092 [US3] Finish the crate-private `RawBucket` lazy-cache contract from its current tx-owned implementation in src/tx.rs: retain `root_node` + `nodes: HashMap<PgId,NodeId>`, add `root`, `sequence`, and `inline_page` ownership, and expose one arena-mediated lazy materialization/cache path while preserving the compatibility `BucketStage` seam until T099
- [X] T093 [US3] Route bucket put/get/delete through the materialized root node (replace BTreeMap entry ops) in src/bucket.rs
- [X] T094 [US3] Implement `RawCursor { stack: Vec<ElemRef{node,index}> }` + search/search_node/nsearch binary descent in src/cursor.rs
- [X] T095 [US3] Implement cursor first/last/next/prev/seek/key_value/delete via the stack (nested-bucket nil value; delete rejects positioned bucket) in src/cursor.rs

**Checkpoint**: US3 bucket + cursor run on live nodes; public API unchanged.

---

## Phase 14: User Story 2 — Recursive Spill + Inline + COW Commit (plan P4; Priority P1)

**Goal**: incremental copy-on-write commit — recursive multi-level dirty-tracked spill, inline buckets, fanout-bounded depth (replaces depth-2 full re-spill).

**Independent Test**: a small edit to a large tree rewrites only dirty pages; durable depth > 2; small bucket written inline (root=0); Go reads the file (interop).

- [X] T096 [P] [US2] Tests (write first): multi-level spill, inline bucket layout, incremental COW write-amplification, depth>2, deep-tree round-trip in tests/btree_engine.rs, tests/transaction.rs
- [X] T097 [US2] Implement `Node::spill` (recursive children-first, dirty-tracked, free old pgid to pending, allocate contiguous, write, parent inode insert, new-root propagation) in src/node.rs
- [X] T098 [US2] Implement `inlineable`/`max_inline_bucket_size` + inline spill into parent leaf value in src/bucket.rs
- [X] T099 [US2] Integrate commit: root.rebalance → root.spill → free old root/freelist → write freelist → publish datasz → alternate meta+fsync → remap; replace full re-spill, retain pins/snapshot-restore in src/tx.rs

**Checkpoint**: US2 commit on live engine; interop remains 11/11; format unchanged.

---

## Phase 15: User Stories 1 & 4 — Lazy Reads + Concurrency (plan P5; Priority P1/P2)

**Goal**: remove load-all-at-begin; read txs materialize nodes lazily (O(touched)); concurrent readers + serialized writer on the live engine; optional zero-copy read path.

**Independent Test**: read tx begin cost O(touched); recovery/reopen intact; 32 concurrent readers observe valid snapshots with one writer.

- [X] T100 [P] [US1] Tests (write first): lazy read materialization, single-valid-meta recovery, reopen parity in tests/recovery.rs, tests/btree_engine.rs
- [X] T101 [US1] Replace BTreeMap load-all staging with the tx node arena + lazy read materialization in src/tx.rs (depends on T099)
- [X] T102 [P] [US4] Tests (write first): 32 concurrent readers + serialized writer, snapshot consistency on live engine in tests/concurrency.rs
- [X] T103 [US4] Reader pin + mapping stability for live read nodes; lock-order verification in src/db.rs, src/tx.rs
- [X] T104 [US1] (P5b, gated perf) Zero-copy page-borrow read path holding the dataref read-guard for the tx lifetime so remap cannot invalidate borrows in src/db.rs, src/cursor.rs [SUPERSEDED by Phase 20 (T136–T147): read transactions own immutable `Arc<Mmap>` snapshots; writer remap never blocks on old readers.]

**Checkpoint**: US1/US4 on live engine; load-all removed; concurrency green.

---

## Phase 16: Polish — Performance, Gates, Docs (plan P6)

**Purpose**: baseline performance (FR-025, after correctness gates), remove superseded staging code, full gates, documentation sync.

- [X] T105 [P] Criterion baseline: cursor traversal, point get, commit write-amplification in benches/foundation.rs
- [X] T106 [P] Consolidate mechanic/depth/inline/incremental-spill assertions in tests/btree_engine.rs
- [X] T107 Remove superseded staging code (BucketStage BTreeMap, spill_leaves) once parity proven in src/tx.rs, src/node.rs
- [X] T108 Full exit gates: cargo fmt --check / clippy --all-targets -D warnings / test / doc / interop (11/11) / example / bench --no-run / FR-041 naming audit (no new *Inner/*Impl/generic-*Tree/RawPage/RawNode/NodeEntry/NodeItem/NodeElem/BTreeArena declarations); regenerate tests/fixtures/bbolt/v1.4.0
- [X] T109 [P] Documentation sync: docs/arch.md engine sections, api-contract.md §13, data-model.md, research.md §17, mark engine tasks complete

---

## Engine Phase Dependencies & Execution Order

- **Phase 12 (node engine)**: foundational, additive; blocks 13–15. Build + unit-test standalone first.
- **Phase 13 (US3 bucket+cursor)**: depends on 12. T092→T093; T094→T095; bucket before cursor integration.
- **Phase 14 (US2 spill+commit)**: depends on 12+13. T097→T099; T098 feeds T099.
- **Phase 15 (US1/US4 reads)**: depends on 14 (commit on nodes). T101 swaps staging; T103 pins; T104 gated optional.
- **Phase 16 (polish)**: depends on 13–15 parity. T107 removal only after interop green.
- **Parallel**: T084/T091/T096/T100/T102 test authors [P]; T105/T106/T109 [P] distinct files. Within a phase, impl tasks touching src/node.rs vs src/bucket.rs vs src/cursor.rs can parallelize when disjoint.
- **Invariant throughout**: public API (api-contract.md) and byte format (file-format.md) unchanged; interop must stay 11/11; each phase passes fmt/clippy/test gates (FR-025).

### MVP scope (engine)

Phase 12 + Phase 13 + Phase 14 deliver the live B+tree engine with faithful commit (the core Constitution IV requirement). Phase 15 removes the load-all simplification; Phase 16 baselines performance. Validate at each checkpoint before advancing.

---

## Phase 17: Convergence

**Purpose**: close the remaining gap between pinned bbolt v1.4.0 behavior/test coverage and the current representative Rust suite. Existing T104, T107, and T108 remain authoritative and are not duplicated here.

- [X] T110 Create a pinned bbolt-to-Rust behavioral parity matrix in docs/specs/001-bolt-foundation/parity-matrix.md covering all 282 upstream `Test`/`Example`/`Benchmark` functions, mapping each to an existing Rust test, a new required Rust test, or an explicitly excluded foundation surface (`Tx.Check`, `Tx.Page`, inspection/page wrappers, administrative/CLI/repair/logging), with pinned commit evidence per FR-027/FR-021/SC-013 (complete)
- [X] T111 Port the remaining standard public API edge/error behaviors into tests/api_contract.rs, tests/api_parity.rs, tests/cursor_contract.rs, and tests/transaction.rs from upstream `bucket_test.go`, `cursor_test.go`, `db_test.go`, `tx_test.go`, and `movebucket_test.go`: stale/closed-handle behavior reachable through Rust ownership, callback short-circuiting, boundary/restart cursors, incompatible-value cases, sequence persistence/read-only errors, key/value limits, stats shape, managed/manual transaction outcomes, and copy-file failure preservation per FR-010/FR-013/FR-015/FR-018/FR-020 (complete)
- [X] T112 Add a compact reference-equivalent durability simulation suite in tests/durability_parity.rs and tests/interop.rs for Array and HashMap freelists, normal and no-freelist-sync modes, commit/reopen checkpoints across operation/percentage variants, multiple simultaneous databases, page growth/remap, reader pinning, freelist overflow, and bidirectional inline/overflow/multipage compatibility fixtures per FR-016/FR-026/FR-037/SC-005/SC-012 (complete)
- [X] T113 Port platform/file-lifecycle failure coverage from pinned reference tests: concurrent open attempts, missing/path-required open errors, metadata version/checksum corruption, meta write failure, file-too-small rejection, mlock growth, DB unmap/close ordering, and post-close resource safety without panics per FR-002/FR-003/FR-014/FR-015/FR-019 (complete)
- [X] T114 Replace the `unsafe impl Send/Sync` opt-outs in `RawDB` and `RawTx` in src/db.rs and src/tx.rs with structurally sound ownership and automatic trait proofs; remove or scope the writer-guard lifetime transmute, then add lock-order/thread-safety regression coverage in tests/concurrency.rs per FR-032/FR-040 (contradicts, CRITICAL)

---

## Phase 18: Review Remediation

**Purpose**: close the release-blocking and parity findings from the 2026-12-05 read-only review. Tasks T110–T114 remain authoritative; this phase adds the remaining code-level remediation and regression coverage.

### P0 — data-loss fixes

- [X] T115 Reject `create_bucket`/`create_bucket_if_not_exists` when the key already addresses a record, returning `Error::IncompatibleValue`; add create-over-record and create-if-not-exists-over-record regression tests in tests/api_contract.rs and tests/transaction.rs per FR-010/FR-020 (P0)
- [X] T116 Reject `move_bucket` when the destination key addresses a record, returning `Error::IncompatibleValue`; preserve reference source/destination error order and add move-over-record regression tests in tests/transaction.rs per FR-010/FR-020/FR-035 (P0)

### P1 — correctness and soundness

- [X] T117 Gate `DB::begin`, `begin_writable`, `view`, `update`, and `batch` with `Error::DatabaseNotOpen` after close; release the mmap and file lock at close; make close idempotent; add post-close and reopen-while-clone-alive tests in tests/transaction.rs and tests/concurrency.rs per FR-018/FR-039 (P1)
- [X] T118 Use the selected valid meta for page-size discovery and high-water validation instead of reading meta0 first and choosing by raw txid; add corrupt-higher-meta/valid-lower-meta recovery tests in tests/recovery.rs per FR-003/FR-015 (P1)
- [X] T119 Harden page decoding with checked alignment/length/count/page-type/overflow validation and checked offset arithmetic; add corrupt-page fuzz/robustness tests that prove no panic or UB in src/common/page.rs, src/node.rs, and src/db.rs per FR-002/FR-015/FR-033 (P1)
- [X] T120 Make `Bucket::delete` return `Error::IncompatibleValue` for nested-bucket keys while preserving absent-key no-op behavior; add nested-delete regression tests in tests/cursor_contract.rs and tests/transaction.rs per FR-010/FR-020 (P1)
- [X] T121 Reject stale `Bucket`/`Cursor`/`Tx` handle use after commit or rollback with explicit failure/`None`; add cloned-handle stale-read tests in tests/transaction.rs and tests/cursor_contract.rs per FR-018/FR-039 (P1)
- [X] T122 Establish one documented lock order across `put`/`delete`/`delete_bucket`/`move_bucket`/commit; remove the `trees → node_arena → buckets` vs `buckets → trees` inversion and add a deadlock regression test in tests/concurrency.rs per FR-032/FR-040 (P1)
- [X] T123 Remove or soundly serialize the `unsafe impl Sync for RawTx` Bump-allocation path so concurrent `get` and `for_each_entry` cannot allocate from the same `Bump`; add a concurrency test under tests/concurrency.rs per FR-032/FR-040 (P1)

### P2 — reference parity and performance

- [X] T124 Honor `no_sync` in `RawDB::write_meta` and the commit path in src/db.rs and src/tx.rs; add a test that proves commit does not fsync when `no_sync` is enabled, while explicit `DB::sync` still syncs, in tests/options.rs per FR-010/FR-015 (P2)
- [X] T125 Make `alloc_size` affect allocation/remap growth as in the reference, or remove the inert public control and update the API contract; add a growth-policy regression test in tests/options.rs per FR-010/FR-020 (P2)
- [X] T126 Make bucket and transaction statistics reference-equivalent: derive stats from live transaction state, fix top-level inline stats, count only read transactions in `Stats.tx_n`/`open_tx_n`, and add stats regression tests in tests/transaction.rs per FR-010/FR-038/SC-015 (P2)
- [X] T127 Preserve cursor position after `Cursor::delete` so `next()` returns the following key, matching reference semantics; add delete-then-next/prev tests in tests/cursor_contract.rs per FR-012/FR-020 (P2)
- [X] T128 Match reference kind checks and error order for `move_bucket` and `delete_bucket`, including `IncompatibleValue` for record keys and source-before-destination ordering; extend tests/transaction.rs per FR-010/FR-035 (P2)
- [X] T129 Invalidate descendant `trees` cache entries when a bucket is deleted or moved, and reject stale nested handles; add delete/move-ancestor stale-handle tests in tests/transaction.rs per FR-018/FR-039 (P2)
- [X] T130 Add the contracted `Eq`/`PartialEq` derives to `Stats` and `BucketStats`; add compile-time/API inventory assertions in tests/api_contract.rs per FR-038 (P3)
- [X] T131 Add an explicit formal-verification track for unsafe page decoding, meta recovery, freelist pending release, B+tree invariants, and lock ordering using Kani/Prusti, Loom, TLA+/PlusCal, or equivalent; record the chosen scope and gates in docs/arch.md per FR-025/FR-033/FR-040 (P3)

## Phase 19: Convergence

- [X] T132 [SUPERSEDED 2026-12-06] The zero-copy-read feature will be removed rather than made feature-aware; transaction-owned `Arc<Mmap>` snapshots and default-path tests replace this task in Phase 20/21 per FR-033/FR-043–FR-046
- [X] T133 Reconcile crate-level rustdoc in src/lib.rs and formal-verification documentation in docs/arch.md with the implemented `writer → trees → node_arena → meta → {freelist, dataref, file, stats}` lock order and remove stale buckets-lock references per Constitution IV/VII and FR-040 (contradicts)
- [X] T134 Correct the FR-042 parity matrix mapping for `TestBucket_Get_FromNode` from `btree_engine.rs:put_get_del_ordered` to `src/node.rs:put_get_del_ordered` and verify the 282-entry classification remains complete per FR-042 (partial)

## Phase 20: Foundational — Zero-Copy Mapping & Safe Codec Migration

**Purpose**: introduce the transaction-owned mapping snapshot, remove the optional read feature, and eliminate typed whole-struct casting before story-specific zero-copy work.

- [X] T135 [P] [US4] Add a default-path regression in tests/zero_copy_read.rs that starts a long-lived read transaction, signals a writer, requires the writer commit to finish within a bounded channel timeout, and asserts the old reader keeps its original key/cursor views; keep the test compiled without cargo features per FR-033/FR-043
- [X] T136 Implement `pub(crate) MappingSnapshot(Arc<Mmap>)` with committed-length bounds helpers and change `RawDB` state to `RwLock<MappingSnapshot>` in src/db.rs; remove the optional `ArcRwLockReadGuard` field model but retain temporary compilation shims until T147 per FR-033/FR-045
- [X] T137 [US1] Capture one mapping snapshot clone at read-transaction begin in src/tx.rs, route existing committed page reads through that snapshot, and add stale-generation/bounds tests in tests/zero_copy_read.rs per FR-033/FR-043
- [X] T138 [P] Replace unsafe pointer casting for `PageHeader`, `BranchElement`, `LeafElement`, and mapped branch/leaf access with bounds-checked little-endian field readers in src/common/page.rs; add byte-level round-trip, `pos`-offset, overflow, and malformed-count tests in src/common/page.rs per FR-033/FR-045
- [X] T139 [P] Replace unsafe `Meta` casting/serialization with safe little-endian readers/writers in src/common/meta.rs; preserve checksum, txid parity, page-size, and recovery tests in tests/recovery.rs per FR-033/FR-045
- [X] T140 Replace remaining unsafe owned-page, freelist, and node serialization copies with safe little-endian writers and bounds-checked slices in src/common/page.rs, src/freelist.rs, and src/node.rs; add malformed-span/no-panic tests in src/node.rs and src/freelist.rs per FR-033/FR-045
- [X] T141 [SUPERSEDED 2026-12-06] A crate-private unit seam plus a real platform integration test are sufficient; do not expose public test hooks or race environment state across ordinary `cargo test` threads. [Replaced by T154]
- [X] T142 [SUPERSEDED 2026-12-06] Commit-remap ordering and rollback are validated by deterministic crate-private failure injection because there is no portable, race-free integration-only way to make only the replacement writable-file mapping fail. [Replaced by T155]
- [X] T143 [US2] Make `Tx::write_to` and `Tx::copy_file` export the transaction-owned mapping generation consistently in src/tx.rs; extend tests/transaction.rs and tests/zero_copy_read.rs for old snapshots that span multiple writer remaps per FR-007/FR-033/FR-043
- [X] T144 [US3] Add a mapped read cursor with `MappedElemRef<'tx>` and in-place branch/leaf decoding in src/cursor.rs and src/node.rs; extend tests/cursor_contract.rs for first/last/seek/next/prev, nested buckets, multi-page traversal, and stale bounds per FR-012/FR-033
- [X] T145 [US3] Add an allocation-counting integration test in tests/zero_copy_read.rs proving zero allocations/copy operations per visited record after cursor setup for point lookup and ordered scan per FR-044
- [X] T146 [US4] Add concurrency and remap-churn tests in tests/concurrency.rs for at least 32 readers, file growth, repeated writer commits, simultaneous old-reader export, and writer progress without blocking on old readers per FR-006/FR-007/FR-043
- [X] T147 Remove `zero-copy-read` from Cargo.toml, delete all `#[cfg(feature = "zero-copy-read")]` guards in src and tests, delete tests/zero_copy_read.rs feature gate, and make the snapshot path the only supported committed-read implementation per FR-033/FR-039/FR-046
- [X] T148 Keep all page, metadata, freelist, and node decoding/encoding safe; reduce crate-owned unsafe to only the explicit writable-file `memmap2` construction and transaction-arena lifetime-branding boundaries in src/db.rs and src/tx.rs; document lifetime, bounds, truncation/remap, and aliasing invariants at each boundary without weakening assertions per FR-045
- [X] T149 Add an unsafe allowlist audit in tests/api_contract.rs backed by `scripts/check-allowlist.sh` proving there are no unsafe functions, blocks, implementations, attributes, or supertraits outside the FR-045 mapping/arena boundaries; ensure tests, examples, and benches remain unsafe-free and document why `forbid(unsafe_code)` is intentionally not applied to src/lib.rs per FR-045
- [X] T150 Expand benches/foundation.rs into the required release scenarios for point get, ordered range scan, update/commit, remap churn, and 32-reader/one-writer churn with Criterion group names matching quickstart.md per FR-044
- [X] T151 Implement the `zero-copy-v1` baseline and 5% same-host regression workflow for Criterion results in scripts/check-performance-budget.sh and tests or CI documentation referenced by quickstart.md; fail missing baseline, unsupported host change, or >5% regression per FR-044/SC-018. Verified 2026-12-10 by T249: recorded baseline and passed all five required cases.
- [X] T152 Update crate rustdoc, README.md, docs/getting-started.md, and docs/arch.md to describe default mapping snapshots, non-blocking remap, mapping failure semantics, safe decoding, and benchmark gates; remove all optional-feature/read-guard language per FR-033/FR-045/FR-046
- [X] T154 Add a platform integration test in tests/platform_parity.rs that opens a mapping-incompatible regular file such as `/dev/null` and asserts the public open API returns actionable `Error::Io` without creating a database handle; keep deterministic failure injection crate-private per FR-046
- [X] T155 Add an integration-level failed-commit semantic test proving that a failed managed commit preserves the last committed metadata/freelist visibility and old-reader snapshots; retain deterministic replacement-mapping failure injection after durable preparation at the crate-private boundary per FR-043/FR-046
- [X] T153 Run the full Phase 20 gate: `cargo fmt --check`; `cargo clippy --all-targets -- -D warnings`; `cargo nextest run`; `cargo test --doc`; `cargo doc --no-deps`; FR-045 unsafe-allowlist audit; allocation/no-copy tests; concurrency/remap tests; `cargo bench --bench foundation -- --save-baseline zero-copy-v1`; and the 5% budget check per FR-033/FR-043–FR-046/SC-017–SC-020. Verified 2026-12-10 by T249: baseline and budget PASS; evidence persisted.

**Checkpoint**: Default committed reads are zero-copy snapshot reads, writer remap is independent of old readers, all mapping failures preserve state, all codecs are safe and crate-owned unsafe is confined to the FR-045 mapping/arena allowlist, and performance gates are executable.

## Phase 20 Dependencies & Execution Order

- T135 and T136 are the first executable slice; T137 depends on T136.
- T138–T140 are codec migration and may proceed after T135 review, but T140 depends on T138.
- T141 and T142 depend on T136/T137; T143–T147 depend on T142.
- T148 depends on T138–T140 and T147; T149 depends on T148.
- T150–T153 are gated after correctness, recovery, compatibility, concurrency, and safety tasks.
- Existing T133/T134 remain independent cleanup tasks and may run in parallel with T135.

## Phase 21: Foundational — Industrial Equivalence, Package Identity & Public Examples

**Purpose**: complete FR-057–FR-061 by making the package/library distinction externally testable, converting the parity matrix into machine-readable evidence, providing a reproducible external Go/Rust verification bundle, and publishing ten direct plus four grouped usage examples.

**Tests are mandatory for this phase**: contract tests are written before the corresponding identity, example, ledger, and bundle artifacts are accepted.

### Identity and verification contract tests

- [X] T156 Add a failing contract test in tests/examples_contract.rs that parses `cargo metadata --no-deps`, requires package `boltdb-rs` and library target `boltdb`, asserts the exact ten direct and four grouped example targets, checks conversion-ledger IDs/metadata in each example header, verifies `scripts/run-examples.sh` names every target, and rejects supported-surface `boltdb_rs` in README.md, docs/, rustdoc-visible examples, tests/, examples/, and benches/ while whitelisting only the audit test's composed detector literal per FR-057/FR-061
- [X] T157 Add `[lib] name = "boltdb"` with `path = "src/lib.rs"` to Cargo.toml and migrate every supported `boltdb_rs` import/path in README.md, docs/getting-started.md, docs/arch.md, rustdoc examples in src/, tests/, examples/, and benches/ to `boltdb`; keep package name and repository directory `boltdb-rs` and make T156 pass per FR-057
- [X] T158 Add a failing verification contract test in tests/verification_contract.rs that requires schema-versioned manifest/ledger/dataset/report artifacts, unique pinned ledger IDs, executable artifact/comparator links, explicit latest statuses, complete provenance for LLM-assisted rows, no pending in-scope release row, and a machine-readable verdict per FR-058–FR-060

### Ledger and bundle schemas

- [X] T159 [P] Create JSON Schemas for the conversion ledger and provenance records in verify/evidence/schemas/conversion-ledger.schema.json and verify/evidence/schemas/provenance.schema.json; encode every field required by FR-058/FR-060, including pinned revision, source anchor, contracts, artifacts, coverage class, comparator, evidence, reviewer, and model/task provenance
- [X] T160 [P] Create JSON Schemas for verify/evidence/schemas/dataset.schema.json, comparator.schema.json, result-event.schema.json, error-kind.schema.json, manifest.schema.json, and verification-report.schema.json; declare deterministic inputs, operation sequences, expected outcomes, byte/semantic/error comparator modes, hashes, tool versions, row statuses, and reproduction evidence
- [X] T161 Create scripts/build-conversion-ledger.py to parse docs/specs/001-bolt-foundation/parity-matrix.md into seed rows, preserve the pinned bbolt revision, add functional workflow/module-boundary rows, map the ten FR-061 direct examples and four grouped examples, emit stable IDs, and write verify/evidence/conversion-ledger.json without inventing coverage
- [X] T162 Generate the authoritative verify/evidence/conversion-ledger.json from all 282 parity rows plus explicit workflow/module-boundary rows; classify every in-scope row direct/represented/benchmark-derived, cite FR-010 for exclusions, name an executable Rust artifact and comparator for every in-scope row, and initialize pending statuses per FR-058

### Deterministic datasets and external runner

- [X] T163 Create verify/evidence/manifest.json with schema version, bbolt v1.4.0 commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`, boltdb-rs revision/input, tool versions, dataset inventory and hashes, comparator profiles, Go/Rust command templates, report schema reference, and release/smoke profile per FR-059
- [X] T164 Implement scripts/make-verification-datasets.py to regenerate verify/evidence/datasets/*.json deterministically from committed seeds for every direct/grouped example, ordered-tree model checkpoints, recovery/corruption cases, freelist modes, nested/inline/multipage/overflow files, transactions, copy/write-to paths, and selected benchmark workload shapes; write stable SHA-256 hashes and never derive acceptance from wall-clock timing
- [X] T165 Populate verify/evidence/datasets/ with deterministic expected-result data for bucket put/delete/foreach, forward/reverse cursors, managed update/view, manual begin/commit/rollback, copy-file/write-to, nested buckets, sequences, recovery failures, freelist modes, zero-copy/remap observations, and the eight differential-fuzz input families; each dataset names its Go source, comparator mode, expected schema, and Rust artifacts
- [X] T166 Implement scripts/validate-verification.py to validate manifest/ledger/datasets against schemas and repository reality; reject duplicate IDs, missing artifacts/comparators/schemas, wrong pinned revisions, invalid hashes, unnamed broad coverage, absent exclusions, pending release rows, and incomplete LLM provenance; emit nonzero failures with row IDs per FR-058–FR-060
- [X] T167 Implement scripts/run-verification.sh with `--bbolt-dir`, `--output-dir`, and `--profile smoke`; generate fixtures, run the pinned Go oracle and Rust tests/examples/interop/model/property owners, execute byte/semantic/error-kind comparators, preserve failure evidence/logs, and emit verify/evidence/verification-report.json in the target output directory per FR-059
- [X] T168 Create verify/evidence/README.md with external-user prerequisites, pinned revision checks, dataset regeneration commands, Go/Rust execution commands, comparator semantics, report interpretation, failure reproduction, benchmark-timing boundary, and proof/property/DST evidence links without exposing private internals per FR-059

### Direct public examples

- [X] T169 [P] Create examples/bucket_put.rs as the direct runnable mapping for `ExampleBucket_Put`; use only `boltdb::DB`/`boltdb::Options` public imports, deterministic temporary state, put/replace semantics, reopen/read assertions, stable output, bbolt/ledger metadata, no unsafe, and successful `cargo run --example bucket_put` per FR-061
- [X] T170 [P] Create examples/bucket_delete.rs as the direct runnable mapping for `ExampleBucket_Delete`; seed a record, delete it, verify an absent lookup and committed state, include bbolt/ledger metadata, use deterministic temp files, and run through public `boltdb` APIs per FR-061
- [X] T171 [P] Create examples/bucket_for_each.rs as the direct runnable mapping for `ExampleBucket_ForEach`; iterate records in key order with stable output, verify callback ordering/completion, include bbolt/ledger metadata, and avoid private APIs and unsafe per FR-061
- [X] T172 [P] Create examples/cursor.rs as the direct runnable mapping for `ExampleCursor`; demonstrate first/next ordered traversal across multiple records, print/assert visited order, include bbolt/ledger metadata, and use only the public `boltdb` cursor surface per FR-061
- [X] T173 [P] Create examples/cursor_reverse.rs as the direct runnable mapping for `ExampleCursor_reverse`; demonstrate last/prev reverse traversal, print/assert reverse order, include bbolt/ledger metadata, and remain deterministic and unsafe-free per FR-061
- [X] T174 [P] Create examples/db_update.rs as the direct runnable mapping for `ExampleDB_Update`; run a managed write through `DB::update`, reopen the database, assert committed state, include bbolt/ledger metadata, and use public `boltdb` imports per FR-061
- [X] T175 [P] Create examples/db_view.rs as the direct runnable mapping for `ExampleDB_View`; run a managed read through `DB::view`, print/assert a stable snapshot, include bbolt/ledger metadata, and require no flags or environment setup per FR-061
- [X] T176 [P] Create examples/db_begin.rs as the direct runnable mapping for `ExampleDB_Begin`; use `DB::begin_writable`, explicit commit, reopen/readback, public `boltdb` imports, deterministic cleanup, bbolt/ledger metadata, and stable output per FR-061
- [X] T177 [P] Create examples/tx_rollback.rs as the direct runnable mapping for `ExampleTx_Rollback`; begin a writable transaction, stage changes, roll back explicitly, reopen and assert the prior committed state, include bbolt/ledger metadata, and avoid private APIs per FR-061
- [X] T178 [P] Create examples/tx_copy_file.rs as the direct runnable mapping for `ExampleTx_CopyFile`; create source state, invoke `Tx::copy_file` on temporary paths, reopen both databases, assert copied content, include bbolt/ledger metadata, and use only public `boltdb` APIs per FR-061

### Grouped public workflows

- [X] T179 Create examples/grouped_bucket_workflow.rs combining the related `ExampleBucket_Put`, `ExampleBucket_Delete`, and `ExampleBucket_ForEach` contracts into one deterministic create/write/iterate/delete/read-back lifecycle; link every represented Go source and ledger row, and keep direct examples unchanged per FR-061
- [X] T180 Create examples/grouped_cursor_workflow.rs combining `ExampleCursor` and `ExampleCursor_reverse` into one ordered then reverse traversal workflow over multipage/nested data where practical; link both source rows and preserve direct cursor examples per FR-061
- [X] T181 Create examples/grouped_db_transaction_workflow.rs combining `ExampleDB_Update`, `ExampleDB_View`, and `ExampleDB_Begin` into one managed-write, managed-read, explicit-transaction workflow; link all three Go sources and keep each direct example independent per FR-061
- [X] T182 Create examples/grouped_tx_durability_workflow.rs combining `ExampleTx_Rollback` and `ExampleTx_CopyFile` into one rollback/copy durability workflow; link both Go sources, preserve temporary-state cleanup, and keep direct examples unchanged per FR-061

### Example, docs, and evidence closure

- [X] T183 Implement scripts/run-examples.sh to execute the exact ten direct targets followed by the four grouped targets, fail on the first non-zero exit, print target/ledger IDs, require a clean `boltdb` import surface, and support invocation from the repository root per FR-061
- [X] T184 Update README.md, docs/getting-started.md, docs/arch.md, and crate rustdoc to document `boltdb-rs` as the Cargo dependency, `boltdb::DB` as the import path, all direct/grouped usage examples, verification bundle usage, comparator semantics, and LLM provenance requirements; remove obsolete `boltdb_rs` and test-only example mappings per FR-057–FR-060
- [X] T185 Make tests/examples_contract.rs and tests/verification_contract.rs enforce the final Cargo/example/ledger state, exact direct/grouped inventory, header-to-ledger traceability, supported-surface `boltdb_rs` prohibition with only the audit detector literal whitelisted, schema validity, artifact existence, and no stale/pending release rows per FR-057–FR-061
- [X] T186 Run scripts/make-verification-datasets.py, scripts/validate-verification.py, scripts/run-examples.sh, and scripts/run-verification.sh against the pinned bbolt checkout; record latest passing runs, hashes, command versions, failure repro evidence, formal/property/DST links, and final release verdict in verify/evidence/conversion-ledger.json and the generated verification-report.json per FR-058–FR-060
- [X] T187 Complete provenance review for every materially LLM-assisted Phase 21 artifact in verify/evidence/conversion-ledger.json; record model/tool/version, prompt/task digest, human reviewer/date, owning contracts, dynamic/formal/bounded/DST evidence, and reject any artifact accepted only because it was generated per FR-060
- [X] T188 Run the Phase 21 release gate: `cargo fmt --check`; `cargo clippy --all-targets -- -D warnings`; `cargo nextest run`; `cargo test --doc`; `cargo doc --no-deps`; scripts/check-allowlist.sh; scripts/run-examples.sh; scripts/make-verification-datasets.py; scripts/validate-verification.py; and scripts/run-verification.sh with a pinned bbolt directory; require an all-green release report, complete provenance, ten direct examples, four grouped workflows, and zero pending in-scope ledger rows per FR-057–FR-061/SC-027–SC-031

**Checkpoint**: External users can distinguish the Cargo package from the Rust library path, run every bbolt-derived public usage sample, validate conversion coverage, execute both implementations on deterministic datasets, inspect a reproducible equivalence report, and audit all LLM-assisted artifacts.

## Phase 22: Verification Layout Continuation

**Purpose**: keep generated state out of supported source paths, add industrial fuzz/DST/bench entry points, and lock a fuzz-discovered snapshot bug with a regression.

- [X] T189 Normalize the repository layout in docs/project-layout.md, keep specification/checklist artifacts under docs/specs/ as local gitignored source-of-truth files, ignore target/corpus/artifact state, and remove generated binaries/scratch databases from source directories per Constitution IV/VII. Verified 2026-12-10 by T254: `/docs/specs/` remains ignored per explicit user decision.
- [X] T190 Add a Shuttle DST transaction test in tests/deterministic_simulation.rs proving an old mapping snapshot remains stable across writer remap; include a 512-schedule cargo-test smoke and the integrated gate's 4,096-schedule run per FR-040/FR-043
- [X] T191 Add the cargo-fuzz workspace with eight public-API targets—kv_model, nested_bucket_model, cursor_order, transaction_export, freelist_churn, writer_serialization, malformed_file_recovery, and durable_reopen—in fuzz/fuzz_targets/ plus scripts/run-fuzz.sh and contract coverage in tests/verification_contract.rs per FR-033/FR-040
- [X] T192 Add scripts/run-bench.sh for the bounded Criterion smoke while retaining benches/foundation.rs and scripts/check-performance-budget.sh as the FR-044 release baseline path
- [X] T193 Fix Tx::write_to physical meta-slot ordering for odd transaction IDs, add write_to_exports_both_transaction_id_parities to tests/transaction.rs, and update conversion ledger row bbolt-test-120 with the fuzz-discovered regression and DST evidence per FR-036/FR-042

**Checkpoint**: The fuzz, DST, and benchmark harnesses are reproducible public-API gates; every specification, checklist, and legacy TODO marker is closed without obscuring the traceable-equivalence policy.

## Phase 21 Dependencies & Execution Order

- T156 is the identity/example gate and must fail before T157. T157 must restore compilation and make T156 pass.
- T158 defines verification acceptance before T159–T168 implement schemas/data/tools.
- T159/T160 and the schema/data scripts may proceed in parallel after T158; T162 depends on T161, and T164 depends on T160.
- T163/T165–T168 depend on their matching schemas and datasets; T166 validates before T167 executes a release report.
- T169–T178 are independently parallel after T157 and T162 because each writes a disjoint example file. T179–T182 are parallel after the related direct examples and T162.
- T183 depends on T169–T182. T184 and T185 depend on the final artifacts and T183. T186 depends on T165–T168 and T183–T185. T187 depends on T186. T188 is the blocking release gate.
- Existing Phase 20 correctness/safety/benchmark tasks remain prerequisites for release interpretation; Phase 21 adds identity, equivalence evidence, and public usage-sample gates.

## Phase 23: 2026-12-06 Review Findings Closure

**Purpose**: close the release-blocking and parity-significant findings recorded in `spec.md` §Review Findings (2026-12-06). Every task starts with a failing regression, then the smallest source fix, then the named gates.

- [X] T194 [P] [US1] Add a failing Go→Rust compatibility regression in tests/interop.rs for `Tx.WriteTo`/`Tx.CopyFile` snapshots with even and odd transaction IDs; then select the highest valid metadata without requiring physical-slot parity in src/common/meta.rs, and prove both parity cases open and preserve records per RF-021/FR-001/FR-003/FR-016
- [X] T195 [P] [US2] Add a failing large-freelist regression (insert/delete enough records to span multiple freelist pages, close, reopen, then update) in tests/recovery.rs or tests/transaction.rs; encode the real overflow span in src/freelist.rs, accept valid multi-page spans in src/common/page.rs, exclude the active freelist span from src/db.rs scan fallback or fail safely, and add a Go interop case per RF-022/FR-004/FR-016/FR-019
- [X] T196 [P] [US3] Add failing cross-database and cross-transaction `move_bucket` regressions in tests/transaction.rs; compare owning `RawTx`/database identity before path lookup and return `Error::DifferentDB` in src/tx.rs (with any required accessor in src/bucket.rs) per RF-023/FR-035/FR-010
- [X] T197 [P] [US3] Add failing read-only `create_bucket_if_not_exists` regressions for existing and missing buckets in tests/api_parity.rs; check writability before the existence shortcut in src/tx.rs and src/bucket.rs per RF-024/FR-005/FR-010
- [X] T198 [P] [US3] Add a failing Go-inline-fixture `BucketStats` regression in tests/api_parity.rs or tests/transaction.rs; subtract the 16-byte `InBucket` header from `inline_bucket_inuse` in src/tx.rs and re-check the reference value per RF-025/FR-038/FR-042
- [X] T199 Correct the false/stale FR-042 mappings in docs/specs/001-bolt-foundation/parity-matrix.md; make scripts/build-conversion-ledger.py, scripts/validate-verification.py, scripts/build-verification-report.py, and tests/verification_contract.rs reject missing test/benchmark names and require per-row executable evidence rather than global pass flags; add the cross-DB/cross-tx move regressions to the named mapping per RF-026/FR-042/FR-056/FR-058/SC-016/SC-026/SC-028
- [X] T200 Make tests/interop.rs fail when tests/go/bin/interop is absent (or build it automatically), assert at least one Go→Rust and one Rust→Go case executed, and wire the same requirement into scripts/run-verification.sh and the fixture generator per RF-027/FR-016/FR-021/FR-059/SC-005/SC-029
- [X] T201 Run the Phase 23 gate after T194–T200: `cargo fmt --check`; `cargo clippy --all-targets -- -D warnings`; `cargo nextest run`; `cargo test --test interop`; `cargo test --test verification_contract`; `cargo kani`; `scripts/validate-verification.py --strict`; and the Go fixture/interop path, with no skipped interop tests and no false-green ledger rows

### Phase 23 Dependencies & Execution Order

- T194, T195, and T196 are independent release blockers and may proceed in parallel after their failing regressions are written.
- T197 and T198 are independent API/statistics regressions after T196's transaction-identity changes.
- T199 depends on the final T194–T198 test names and outcomes; T200 is independent but must land before T201.
- T201 is the blocking release gate and runs only after every finding above is closed.

## Phase 24: Kani Coverage Foundation (FR-062/SC-032)

**Purpose**: establish the canonical Kani inventory, toolchain pin, manifest-driven contract, release gate, and documentation before adding feature harnesses. Derived from plan K1–K2 and `contracts/kani-coverage.md`.

- [X] T202 [P] Create `verify/formal/kani/harnesses.json` with schema_version 1 and the initial `page_format` row; include `feature`, `path`, `module`, `proofs`, `requirements`, `bounds`, and `owner` for every Kani-eligible feature per FR-062
- [X] T203 [P] Create `verify/formal/kani/kani.json` pinning Kani 0.68.0, CBMC 6.11.0, and Rust 1.95.0 for reproducible release proof runs per FR-048/FR-062
- [X] T204 [P] Replace the hardcoded `#[kani::proof]` count in `tests/verification_contract.rs` with manifest-driven checks: parse `verify/formal/kani/harnesses.json`, validate unique feature/path/proof names, compare discovered proof names per file, reject unregistered `verify/formal/kani/*.rs`, reject `#[kani::proof]` under `verify/formal/src/`, and reject any `verify/formal/kani/samples/` directory per SC-032
- [X] T205 [P] Update `scripts/verify.sh` and `scripts/run-integrated-verification.sh` so release/integrated Kani fails closed: check `cargo kani --version` against `verify/formal/kani/kani.json`, compare `cargo kani list --format json` bidirectionally with `verify/formal/kani/harnesses.json`, run the registered harnesses with `cargo kani --output-format terse` or `--harness <name> --exact`, and fail when Kani is absent or mismatched per FR-062
- [X] T206 [P] Update `verify/README.md`, `docs/project-layout.md`, and `docs/arch.md` to document `verify/formal/kani/<feature>.rs` as the only Kani location, `harnesses.json` as the named inventory, `kani.json` as the toolchain pin, the no-samples rule, and the fail-closed release gate per FR-062

> **Parallel note**: T207–T213 create disjoint harness files and are parallelizable. T214 is the single writer for `verify/formal/kani/harnesses.json` and `src/lib.rs`; this avoids concurrent edits to the shared manifest and mount tree.

## Phase 25: Kani Harnesses for US1 (Open, Validate, Recover)

**Goal**: bound the page and metadata codec properties used by file validation and metadata recovery.

**Independent Test**: `cargo kani --harness page_header_round_trips_every_bounded_value --harness meta_format_round_trips_every_bounded_value` passes within documented bounds.

- [X] T207 [P] [US1] Expand `verify/formal/kani/page_format.rs` with bounded proofs for `MappedLeafElement`/`MappedBranchElement` index-to-span arithmetic, overflow rejection, and no out-of-bounds key/value access per FR-048/FR-062. Kani proves the direct element decoders; the `MappedPage` wrapper path is covered by the unbounded Verus proof T216.
- [X] T208 [P] [US1] Add `verify/formal/kani/meta_format.rs` proving metadata field round-trip, `sum64` checksum validation, truncated-body rejection, and dual-slot `select_meta` recovery over bounded buffers without panic per FR-003/FR-048/FR-062. Checksum self-consistency/mismatch, init validation, short-buffer selection, concrete encode/decode/validate, and the pure dual-slot `select_highest_valid_slot` choice are proved; the full `select_meta` composition still exceeds Kani 0.68 because it symbolically hashes both slots, and remains covered by the production recovery tests.

## Phase 26: Kani Harnesses for US2 (Transactional Key-Value Work)

**Goal**: bound freelist page/accounting arithmetic, node-arena ownership, and pure transaction state arithmetic.

**Independent Test**: `cargo kani --harness freelist_format_round_trips_bounded_pages --harness node_arena_rejects_stale_handle --harness tx_state_mapped_page_span_never_overflows` passes.

- [X] T209 [P] [US2] Add `verify/formal/kani/freelist_format.rs` proving Array/HashMap freelist page encode/decode bounds, `u16::MAX` overflow-count handling, short/truncated page rejection, and array-backend free/allocate/rollback local assertions without panic per FR-004/FR-048/FR-062 (Kani covers the shared page codec, the `u16::MAX` sentinel boundary, and decode safety; hashmap/array backend behavior remains covered by the backend parity tests)
- [X] T210 [P] [US2] Add `verify/formal/kani/node_arena.rs` proving node-arena generation/ownership, stale-handle rejection, index bounds, and live-handle preconditions for adopt/split operations; including pure split-index arithmetic per FR-031/FR-047/FR-062. Stale-generation, out-of-range handles, split-index bounds, and live target+child adopt release are proved; the full split allocation/grandchild-reparent path still exceeds Kani 0.68 and is covered by node unit tests `leaf_split_creates_parent_and_ordered_siblings` and `branch_split_moves_children_with_branch_inodes`.
- [X] T211 [P] [US2] Add `verify/formal/kani/tx_state.rs` proving `RawTx::mapped_page` checked span arithmetic never overflows and signed `TxStats::difference` never saturates a negative delta, with no I/O, locking, or commit-path modeling per FR-038/FR-048/FR-062

## Phase 27: Kani Harnesses for US3 (Buckets and Ordered Records)

**Goal**: bound inode/`NodeData` and bucket-header codecs used by nested-bucket and ordered-record workflows.

**Independent Test**: `cargo kani --harness inode_format_round_trips_bounded_payloads --harness bucket_header_round_trips_every_bounded_value` passes.

- [X] T212 [P] [US3] Add `verify/formal/kani/inode_format.rs` proving inode payloads round-trip through `NodeData` leaf/branch encode/decode, offset/span arithmetic never overflows, truncation is rejected, and the inode-count bound is either proven or explicitly preconditioned per FR-011/FR-062
- [X] T213 [P] [US3] Add `verify/formal/kani/bucket_header.rs` proving the 16-byte `InBucket` header round-trips for all bounded root/sequence values and rejects short buffers without out-of-bounds access per FR-011/FR-062

## Phase 29: Verus Critical Pure Proofs (FR-050/FR-054)

**Purpose**: prove pure properties beyond Kani's fixed bound while keeping every proof mirror pinned to the production codec.

- [X] T216 Add `verify/formal/src/page_element_verify.rs` proving checked leaf/branch key/value span arithmetic (overflow and page-bound rejection) and mount it through `src/formal_pin.rs` with production `MappedPage` congruence pins per FR-050/FR-054/FR-062
- [X] T217 Add Verus proofs for logical-key versus inline-byte ordering and split-index/order preservation, with production congruence pins and doc updates per FR-050/FR-054 (`node_order_verify.rs`: total lexicographic byte order, partition flatten/order lemmas, split-index bound, and `split_node_index` congruence pin)
- [X] T218 Extend `verify/formal/src/node_order_verify.rs` with structural B+tree split/merge proofs: key and child partition preservation, merge-order preservation, parent separator removal, and root collapse; pin leaf/branch `NodeArena::split` and sibling `NodeArena::rebalance` through `src/formal_pin.rs` per FR-026/FR-031/FR-050/FR-054. Scope is the structural model plus production congruence, not every mutating arena step.
- [X] T219 Add `verify/formal/src/tx_state_verify.rs` proving transaction begin/commit/rollback/drop outcomes, read-only commit rejection, txid publication, and closed-state absorption; pin managed/manual `DB`/`Tx` lifecycle through `src/formal_pin.rs` per FR-039/FR-050/FR-054. I/O, locking, and thread schedules remain with TLA+/DST/concurrency tests.
- [X] T220 Add `verify/formal/src/page_index_verify.rs` proving `index < count` and fixed element-header span checks, with production `MappedPage::leaf_element`/`branch_element` congruence pins per FR-045/FR-050/FR-054.

## Phase 28: Kani Integration and Release Closure

**Purpose**: mount all new harnesses, run the canonical set, and close FR-062/SC-032.

- [X] T214 Register the final `page_format` proof set and every new harness row in `verify/formal/kani/harnesses.json`; add `#[cfg(kani)]` `#[path = "../verify/formal/kani/<feature>.rs"]` mounts in `src/lib.rs` for `meta_format`, `inode_format`, `bucket_header`, `freelist_format`, `node_arena`, and `tx_state`; keep `page_format` mounted and ensure no ordinary build compiles them per FR-062 (29 registered proofs: page 4, meta 7, inode 7, bucket 2, freelist 3, node 4, tx 2)
- [X] T215 Run the Kani closure gate after T202–T214: `cargo test --test verification_contract`; `cargo kani --version`; `cargo kani list --format json`; `cargo kani --output-format terse`; `scripts/verify.sh kani`; `scripts/run-integrated-verification.sh`; and `cargo nextest run`, requiring every registered harness to pass and zero unregistered/duplicate/retired harnesses per SC-032. The 29-proof registered set and `scripts/run-integrated-verification.sh` pass; T208 full `select_meta` composition and T210 full split allocation/reparent path remain explicitly open above.

### Phase 24–28 Dependencies & Execution Order

- T202/T203 are parallel and establish the manifest and pin before contract/gate work.
- T204 and T206 depend on T202; T205 depends on T202/T203. T204–T206 may proceed in parallel once their inputs exist.
- T207–T213 are independent harness-file tasks and may run in parallel after T202/T204 because they do not edit the shared manifest or `src/lib.rs`; each must use the canonical `verify/formal/kani/<feature>.rs` path.
- T214 depends on T207–T213 because it registers the final proof set/rows and mounts the final module set.
- T215 is the blocking closure gate and runs only after T202–T214.
- US4 has no Kani harness by design: DB lifecycle, mmap/remap, file locking, cross-process behavior, and thread schedules are explicitly mapped to Verus/TLA+/fuzz/DST in `contracts/kani-coverage.md` and must not receive stubbed Kani proofs.

### Parallel execution example

```text
Foundation lane A: T202, T203
Foundation lane B (after A): T204, T205, T206
Harness lanes (after T204): T207 | T208 | T209 | T210 | T211 | T212 | T213
Integration lane (after T207–T213): T214
Release gate: T215
```

## Phase 30: Convergence

**Purpose**: close the remaining spec, constitution, formal-assurance, traceability, and documentation gaps found by the 2026-12-08 convergence audit.

- [X] T221 Remove the `bytemuck::Pod`/`Zeroable` derives and dependency from `src/common/meta.rs` and `src/common/bucket.rs`, and make `scripts/check-allowlist.sh` detect derive/macro-generated `unsafe` instead of only literal source text per FR-045/SC-019/Constitution VI (contradicts, CRITICAL). [SUPERSEDED 2026-12-10 by T248: `bytemuck` is retained by explicit user decision as a manual-code/future-use dependency; `Pod`/`Zeroable` derives remain prohibited and the allowlist check remains active.]
- [X] T222 Restore the promised zero-copy committed-read path for `Bucket::get` (including nested buckets) and add a test/benchmark proving no per-record mapping-byte copy on point reads per FR-033/SC-018 (partial)
- [X] T223 Fix transaction reference parity: return `TxClosed` from `Tx::rollback` after commit/rollback and reorder `move_bucket` so `TxNotWritable` precedes `DifferentDB`; add double-rollback, read-only+cross-DB order, promotion, and demotion regressions per FR-010/FR-015/FR-018/FR-035 (partial)
- [X] T224 Add the missing `copy_file` regressions for Unix mode preservation, Windows default permissions, atomic replacement of an existing destination, and partial-failure preservation of the prior destination per FR-036 (partial)
- [X] T225 Reconcile the public surface with `api-contract.md`: add `Debug` to `DB` and either document or remove `DB::is_open`, `Bucket::name`, `Stats` getters/setters, `Display for Options`, and `AddAssign for BucketStats`; add contract coverage tests per FR-028/SC-014 (contradicts)
- [X] T226 Add a workload storing, traversing, reopening, and verifying at least 10,000 records across multiple nested buckets with zero missing/duplicated/reordered records per SC-003 (missing)
- [X] T227 Add the authoritative FR-047 hidden-state and transition inventory with owner, legal transitions, invariants, observable public/file effect, compatibility boundary, and owning verification artifact for every required state domain; validate 100% SC-021 coverage per FR-047/SC-021 (missing)
- [X] T228 Add a machine-readable formal verification/proof-coverage ledger mapping every FR-045 unsafe category and foundational formal invariant to proofs, contract models, dynamic tests, tool versions, assumptions, proof holes, and bounded frontiers; include the T208/T210 Kani limits per FR-050/FR-051/SC-023 (missing)
- [X] T229 Correct and expand `verify/specs/Bolt.tla` to cover the FR-049 action list: highest-valid metadata selection without physical-slot parity, atomic visibility, lost/duplicated/reordered/torn state, rollback, failed-publication recovery, mapping snapshots, lock order, stale handles, and B+tree ordering/uniqueness/reachability/repair per FR-049/SC-022 (partial)
- [X] T230 Pin the TLA+ toolchain and make the TLC gate fail closed in the integrated/release verification path; remove the `releases/latest` download and silent Java-missing skip per FR-048/FR-051/SC-022 (partial)
- [X] T231 Extend Verus/contract-model coverage for freelist accounting, node-arena generation/ownership, and every retained FR-045 unsafe mapping/arena boundary (lifetime, bounds, alignment, truncation/remap, aliasing) with production congruence pins per FR-045/FR-050/FR-054/SC-023 (missing)
- [X] T232 Add CI workflows for pull requests and release acceptance running fmt, Clippy, nextest, doctests, examples, Verus, Shuttle, Kani, and the integrated verification gate per FR-054/FR-055/FR-061/SC-025 (missing)
- [X] T233 Add release and weekly-extended CI fuzz workflows for all eight differential targets with pinned seeds, run budgets, invariant oracles, retained evidence, and failure regressions per FR-052/FR-053/SC-024 (missing)
- [X] T234 Reconcile conversion-ledger inputs: generate or redirect the 213 missing `represented-NNN.json` datasets, map the 13 unused core datasets, add the required functional module-boundary rows, and make validation reject nonexistent dataset paths per FR-056/FR-058/SC-026/SC-028 (missing)
- [X] T235 Make the external verification bundle execute dataset comparators and emit actual/expected equivalence evidence, remove the global Go/nextest booleans, validate report-to-ledger hashes and freshness, and fix stale `verification.dynamic` fields per SC-029/FR-059/RF-026/SC-028 (partial)
- [X] T236 Reconcile `research.md` §13 and plan dependency decisions with the actual dependency set (`bytes`, `fnv`, `bumpalo`, `bytemuck`, `log`) after T221, including removing unused dependencies per FR-039 (partial). [SUPERSEDED 2026-12-10 by T248: `bytes`, `fnv`, and `bytemuck` are retained by explicit user decision; all three are documented as manual-code/future-use dependencies rather than active codec paths.]
- [X] T237 Add `scripts/run-bench.sh` and record reproducible same-host `zero-copy-v1` baseline/5% comparison evidence for the required benchmark scenarios per FR-044/SC-018/T151/T153/T192 (partial). Verified 2026-12-10 by T249: evidence at `verify/evidence/performance/zero-copy-v1.json`.
- [X] T238 Add rustdoc for every exported item and a compiling batch-workflow example or doctest, satisfying the exported-item and major-workflow requirements per Constitution VII (missing)
- [X] T239 Correct the lifecycle/architecture documentation: add the missing `ElemRef` lifecycle row, remove stale `BucketStage`/`OwnedNode`/`OwnedInode` claims, align the `Backend` seam description with `SpillSink`, and document lifetime/alignment/bounds/truncation/remap/aliasing at each FR-045 boundary per FR-022/FR-039/FR-041/FR-045 (contradicts). Verified 2026-12-10 by T256: plan `SpillSink` terminology aligned.
- [X] T240 Replace `std::sync::Mutex` poison-unwrap paths with `parking_lot` synchronization, or record an approved spec amendment, and add poison-free teardown coverage per FR-040 (partial). Verified 2026-12-10 by T256: `docs/arch.md` lock-order text now names `RawTx.meta` and `parking_lot`.

## Phase 31: Excluded-Test Internal Coverage (2026-12-09)

**Purpose**: keep FR-010's public-surface prohibition while converting every excluded test whose behavior can be validated through in-crate unit tests or an existing public test. CLI, surgery, `Tx.Check`, `Tx.Page`, fault-injection harness, and device-mapper exclusions remain explicitly out of scope.

- [X] T241 Add internal page-type matrix coverage for `TestPage_typ` in src/common/page.rs
- [X] T242 Add internal non-freelist page rejection coverage for `TestFreelist_read_panics` in src/common/page.rs
- [X] T243 Add internal PgIds sort/dedup/coalesce and randomized merge coverage for `TestPgids_merge` and `TestPgids_merge_quick` in src/freelist.rs
- [X] T244 Add `#[should_panic]` freelist debug-contract coverage for double-free, meta-page free, and same-tx rollback in src/freelist.rs. T295 later converted double-free/meta-page-free to `Error::Invalid`; same-tx rollback remains the internal debug panic.
- [X] T245 Reclassify `TestOpen_MetaInitWriteError` to the existing `platform_parity.rs:meta_initialization_io_failure_preserves_parent_and_reports_error` path-failure test
- [X] T246 Regenerate the conversion ledger/report and run fmt, clippy, targeted tests, and strict verification validation after the Phase 31 traceability changes
- [X] T247 Keep `TestDB_Consistency` excluded: raw page headers retain stale page flags after free, so page classification needs the active freelist plus `Tx.Page`

## Phase 32: Convergence

**Purpose**: close the dependency-source, performance-evidence, parity-mapping, repository-layout, and documentation gaps found by the 2026-12-10 convergence audit.

- [X] T248 Reconcile the dependency source of truth for `bytes`, `fnv`, and `bytemuck`: either add concrete production/test use or record an explicit approved retention rationale, then update `Cargo.toml`, `plan.md`, `research.md`, `docs/arch.md`, T221, T236, and the FR-039 feature-to-crate matrix so they match the committed dependency set (contradicts). Resolved by explicit user decision: retain all three as manual-code/future-use dependencies, not active codec paths; `bytemuck` derives remain prohibited. [SUPERSEDED 2026-12-14 by ED9/T336: `bytes`, `fnv`, and non-derive `bytemuck` are actively wired; `bytemuck` derives remain prohibited.]
- [X] T249 Record the missing `zero-copy-v1` release performance baseline: run `scripts/run-bench.sh` on the release host, capture every required Criterion case plus host fingerprint, make `scripts/check-performance-budget.sh --baseline zero-copy-v1` pass, and persist reproducible evidence for FR-044/SC-018 and T151/T153/T237 (missing). Evidence: `verify/evidence/performance/zero-copy-v1.json`; all five required cases PASS the 1.05 budget.
- [X] T250 Strengthen `TestBucket_Stats_RandomFill` coverage: add a deterministic random-order multi-page `BucketStats` regression validating key/page counts and alloc/inuse invariants, then update parity-matrix row 41 and ledger row `bbolt-test-041` with the correct direct/represented classification and documented fill-percent deviation (partial). Added `bucket_stats_random_fill_reports_multipage_tree`; targeted and full-suite tests pass.
- [X] T251 Add `NoFreelistSync` free-page recovery coverage matching `TestOpen_RecoverFreeList`: reopen with `no_freelist_sync` and assert `free_page_n > 0`, then reopen with default options and assert the expected free-page delta; update parity-matrix row 117 and ledger row `bbolt-test-117` (partial). Added `no_freelist_sync_reopen_reconstructs_free_pages`; targeted and full-suite tests pass.
- [X] T252 Add `Tx::write_to` failing-writer regressions for `TestTx_CopyFile_Error_Meta` and `TestTx_CopyFile_Error_Normal`: inject writer errors at the meta and data boundaries, assert actionable non-panicking errors, and update parity-matrix rows 271–272 and ledger rows `bbolt-test-271`/`272` (partial). Added `write_to_propagates_meta_writer_error` and `write_to_propagates_data_writer_error`; targeted and full-suite tests pass.
- [X] T253 Broaden `TestManyDBs` representation: exercise the reference 100-database sequential create/put/close workload or record an approved bounded deviation, then update parity-matrix row 193 and ledger row `bbolt-test-193` (partial). Added `many_databases_reference_workload_remains_isolated`; 100 DBs x 10 commits with the measured 100x100 deviation documented, targeted and full-suite tests pass in 9.1s.
- [X] T254 Resolve the T189 repository-layout contradiction: keep `/docs/specs/` in `.gitignore` per explicit user decision, do not stage the specification/plan/tasks/contracts/checklists, and update `docs/project-layout.md` and T189 evidence (contradicts)
- [X] T255 Add the missing `verify/formal/kani/README.md` required by `plan.md:126` and `research.md:367`, documenting canonical harness paths, invocation, bounds, and the fail-closed gate (missing)
- [X] T256 Reconcile plan/architecture prose with the implemented `SpillSink` and `parking_lot` meta lock: replace stale `Backend`-seam claims in `plan.md` and the `std Mutex` lock-order text in `docs/arch.md`, and update T239/T240 evidence (contradicts)

## Phase 33: Usage Documentation Sync

**Purpose**: keep the human-facing usage guide synchronized with `README.md`, the public API, and the complete runnable-example inventory.

- [X] T257 Synchronize `README.md` and `docs/getting-started.md` with the implemented usage patterns and the ten direct plus four grouped examples: add a complete quick-start program, nested-bucket/sequence and manual-transaction snippets, `batch`/statistics/snapshot-export usage, the `Example...` → Rust target catalog, the standalone `foundation` clarification, and the bbolt caveats (missing vs empty value, transaction-bounded slices, read/write transaction nesting, delete-during-cursor iteration, long reader pinning); update `docs/arch.md` §10b to link the catalog. Evidence: all code blocks compile via `rustdoc --test docs/getting-started.md`; `cargo test --test examples_contract`, `cargo test --doc`, and `scripts/run-examples.sh` pass.

## Phase 34: Compatibility Claim and Verification Hardening

**Purpose**: close the 2026-12-11 engineering-review findings — narrow the compatibility claim to bbolt v1.4.0, make the parity accounting honest, harden evidence and CI, and add the missing close/failure/cross-process/platform tests. This phase does not add public API surface.

- [X] T258 Record the 2026-12-11 normative decisions D1–D8, the compatibility claim boundary, and the remediation status in `spec.md`; add `contracts/main-scope-gap-analysis.md` and link it from `README.md`, `api-contract.md`, and `industrial-verification.md` per AF-001.
- [X] T259 Make `DB::close` wait for active read/write transactions: track the active transaction generation in `src/db.rs`, block close until it drains (or the transaction is rolled back), keep close idempotent and deadlock-free against a waiting writer, and add `close_waits_for_pending_writable_tx`, `close_waits_for_pending_read_tx`, and `close_does_not_deadlock_with_waiting_writer` regressions in `tests/transaction.rs` and `tests/concurrency.rs` per FR-039/FR-018/SC-006 (AF-003). Added `tx_active`/`tx_idle` registration in `RawDB`, close waits on the condvar after stopping new opens, and the three regressions pass; waiting writers observe `DatabaseNotOpen`.
- [X] T260 Add deterministic commit-time failure injection for meta-page write, fsync, resize/ENOSPC, and interrupted commit in `src/db.rs` using a test-only seam like the existing mapping-failure hook; assert each returns an actionable error and preserves the last committed state, mapping generation, freelist visibility, and open-reader snapshots; add regressions in `tests/api_parity.rs` and `tests/recovery.rs` per FR-015/FR-046/SC-006 (AF-007/AF-015). Added `write`/`fsync`/`meta_write`/`resize`/`remap` injection, read transactions now use the last successfully synced meta cache, failed meta publication restores/invalidates the slot, and unit plus child-process public-API regressions pass.
- [X] T261 Add a true cross-process lock test: spawn a helper child process that opens and holds the database, assert the parent times out with `Error::Timeout`, that the child releases cleanly, and that the file is not corrupted; keep the same-process test as a supplement. Use a dedicated test helper under `tests/` per FR-014/FR-015/SC-006 (AF-016). Added `cross_process_lock_child`/`cross_process_lock_is_real` in `tests/concurrency.rs` using the current test binary as a child process; Timeout, clean release, reopen, and data integrity pass.
- [X] T262 Add a Linux/macOS/Windows CI test matrix and a rustdoc warning gate to `.github/workflows/ci.yml`, make `release-gate` depend on the `doc` job, and extend `tests/verification_contract.rs` to assert both per AF-005/AF-014.
- [X] T263 Add `tests/options.rs:no_grow_sync_growth_path_remains_durable` covering multi-round growth with `no_grow_sync` and reopen; record that fsync elision itself is proven by the T260 failure-injection seam per FR-015/AF-015.
- [X] T264 Change `src/tx.rs` `next_sequence` to `wrapping_add(1)` and add `tests/transaction.rs:next_sequence_wraps_at_u64_max_like_the_reference`, matching bbolt wrap-on-overflow semantics per FR-035/AF-018.
- [X] T265 Add `tests/api_contract.rs:get_returns_borrowed_slice_without_capacity_hazard` and `public_handle_types_are_send_sync_debug_clone`; reclassify parity row 5 as represented by the Rust type system per AF-008/FR-020.
- [X] T266 Emit machine-readable fuzz evidence from `scripts/run-fuzz.sh` to `verify/evidence/fuzz/last-run.json` using `verify/evidence/schemas/fuzz-evidence.schema.json` (target, seed, run limit, sanitizer, status, minimized failures), validate it in `scripts/validate-verification.py --strict`, and make the release gate consume it per FR-053/SC-024/AF-012. `run-fuzz.sh` now records every target and the validator supports strict `--require-fuzz`; integrated verification consumes it.
- [X] T267 Regenerate `manifest.json`, `conversion-ledger.json`, and `verification-report.json` at the checked-out revision and add fail-closed stale-revision guards to `tests/verification_contract.rs` and `scripts/validate-verification.py` per AF-004/SC-028.
- [X] T268 Reconcile the parity-matrix decision summary to 230 in-scope / 52 excluded, add FR-010 citations to every excluded row, and reclassify the close-pending, capacity, and bounded-deviation rows per AF-009/AF-010/SC-016.
- [X] T269 Add the rustdoc CI gate, fix the misplaced `Bucket::tx` doc comment, and synchronize `README.md`, `docs/getting-started.md`, and `contracts/kani-coverage.md` with the 29-harness fail-closed Kani inventory per AF-014/AF-020.
- [X] T270 Record the v1.4.0-only compatibility claim boundary in `spec.md`, `api-contract.md`, `README.md`, and `contracts/industrial-verification.md`; add `contracts/main-scope-gap-analysis.md` inventorying main-only API, behavior, and concurrency changes per AF-001.
- [X] T271 Amend FR-010/FR-035 and `api-contract.md` to record the intentional `Bucket::move_bucket` omission as a compatibility boundary, keeping `Tx::move_bucket` as the only public move surface per AF-002. [SUPERSEDED 2026-12-17 by CD-10/T363: `Bucket::move_bucket` is provided; FR-035 and the API contract were updated accordingly.]
- [X] T272 Amend FR-055 and SC-025 to remove the mandatory fork-based ffs frontier: Shuttle is the required deterministic scheduler and ffs is deferred and not retained per AF-006.
- [X] T273 Amend SC-015 to exclude `TxStats::rebalance`/`rebalance_time_ns` from the 100% statistics claim and add `tests/transaction.rs:rebalance_statistics_remain_zero_as_documented` to pin the intentional zero behavior per AF-011.
- [X] T274 Add a machine-checkable FR/SC traceability appendix covering `FR-008`, `FR-009`, `FR-017`, `FR-023`, `FR-029`, `FR-030`, `FR-034`, `SC-001`, `SC-002`, `SC-004`, `SC-006`, `SC-007`, `SC-008`, `SC-009`, `SC-010`, and `SC-030`, and make the audit reject missing IDs per AF-013. Added `verify/evidence/requirements-traceability.json`, its schema, the spec appendix, `scripts/validate-verification.py` rejection logic, and the Rust contract test; strict verification validation and `cargo test --test verification_contract` pass.
- [X] T275 Remove or document the never-constructed `Error::ResizeFail` and `Error::FreePagesNotLoaded` variants, add error-mapping tests for any retained variant, and update `api-contract.md` §8 per AF-019. Removed both dead variants; resize failures map to `Io`, and `FreePagesNotLoaded` is documented as excluded with the `Tx.Page` surface. Updated the API contract, engine feature map, and error-kind schema. Evidence: `tests/error_contract.rs`.
- [X] T276 Harden test robustness: make missing Go/fixtures a clear release-gate failure, add an `mmap_flags` effect test where supported, and scope or remove environment-sensitive timing assertions from correctness gates per AF-021/PF-04. Fixture helpers now fail with a regeneration command instead of skipping; existing mmap populate test exercises mapped reads; redundant elapsed-time asserts were removed in favor of bounded channel waits.

## Phase 35: Engine Feature Map, TLA+ Boundaries, and DX Hardening

**Purpose**: close the 2026-12-11 feature-map, TLA+, business-logic, performance, and developer-experience gaps. This phase does not add public API surface; it documents, proves, and hardens the pinned v1.4.0 engine.

- [X] T277 Pin `u64` sequence wrap semantics in `spec.md` FR-035/Session 2026-12-11b and `tests/transaction.rs:next_sequence_wraps_at_u64_max_like_the_reference`; debug/release builds agree per FR-035/AF-018.
- [X] T278 Pin `no_grow_sync` observable semantics in `spec.md` Session 2026-12-11b and `tests/options.rs:no_grow_sync_growth_path_remains_durable`; fsync elision itself is proven by T260 per FR-015/AF-015.
- [X] T279 Add an option-validation matrix test in `tests/options.rs`: `page_size` 0/power-of-two/invalid, `initial_mmap_size` alignment and smaller-than-file behavior, `timeout == 0` waiting forever, and `read_only` ignoring `no_sync`/`no_grow_sync`; assert actionable `Error::Invalid` instead of unreadable files per FR-002/FR-013/Session 2026-12-11b. Added the matrix to `tests/options.rs`; normalized page size zero to the OS default, validated power-of-two/minimum sizes before file creation, accepted 512/1024/2048 meta discovery, and validated mmap alignment against the selected file page size. Evidence: options, batch, file_format, recovery, and platform_parity suites pass.
- [X] T280 Add `tests/batch.rs` regressions for per-caller error delivery (each caller receives its own success/error) and side-effect timing (permanent effects visible only after `batch` returns success), complementing the existing coalescing/retry/delay/panic tests per FR-037. Added four-caller per-result delivery and failed-callback no-partial-publish regressions; `cargo test --test batch` passes.
- [X] T281 Extend `verify/specs/Bolt.tla` with a close action that refuses to complete while a transaction or reader is active, a failure action for interrupted growth/publication (ENOSPC/resize), and batch coalescing/retry actions; update `Bolt.cfg` bounds and `tests/verification_contract.rs` pinning per FR-049/SC-022 (TLA+ gaps in `contracts/engine-feature-map.md` §12). Added `CloseRequiresIdle`/guarded `CloseDB`, `CommitResizeFailure`, `BatchQueue`/`BatchCommit`/`BatchRetry`, `MaxBatchCommits`/`MaxBatchRetries` bounds, and contract pinning; pinned TLC 1.7.4 finishes with no error (7,386,670 states generated, 1,059,958 distinct).
- [X] T282 Add `contracts/engine-feature-map.md` mapping every bbolt v1.4.0 lifecycle/option/transaction/bucket/cursor/statistics/error/format/concurrency/recovery feature to its Rust surface, FR/SC, evidence, and status, with the TLA+ coverage matrix and gap summary per AF-001/FR-042/FR-049.
- [X] T283 Add compatibility-API performance profiling evidence: allocation counts for read/scan/commit paths, lock-hold timings for writer/reader workflows, and Criterion baselines for point read, range scan, commit, remap churn, and reader/writer; record the host fingerprint and keep the 5% budget per FR-044/SC-018 (PF-01). Added `scripts/run-performance-profile.sh` and `verify/evidence/performance/last-run.json`; allocation probes, reader/writer churn, host fingerprint, and the 5% budget command are recorded.
- [X] T284 Add business-logic gap tests in `tests/file_format.rs` and `tests/recovery.rs`: txid wrap at `u64::MAX`, meta-page parity after odd/even commits, page-size mismatch rejection, freelist-type mismatch behavior, inline↔page bucket transitions, and multi-page overflow spans per FR-002/FR-003/FR-016/FR-027. Added txid-at-max boundary/parity, parity-slot alternation, page-size field rejection, Array↔HashMap reopen, inline→page→inline, and contiguous overflow-span tests; 13 file-format + 15 recovery tests pass.
- [X] T285 Add a Go→Rust migration guide (`docs/migration.md`) covering the API difference table (`Bucket::move_bucket` omission, `get -> Option<&[u8]>`, `write_to -> Result<()>`, excluded admin surface), `no_sync`/`no_grow_sync` durability semantics, and operation-context error messages; link it from `README.md` and `docs/getting-started.md` per FR-020/FR-028/DX review (PF-02). Added `docs/migration.md` and linked it from README/getting-started/architecture/layout docs. [SUPERSEDED 2026-12-17 by CD-10/T363: current `docs/migration.md` documents both `Tx::move_bucket` and `Bucket::move_bucket`.]
- [X] T286 Add a published examples/rustdoc landing page and a verification-ladder navigation guide (`docs/verification.md`): one command per gate, expected output, and which gate owns which invariant; link from `README.md`, `docs/arch.md`, and `docs/project-layout.md` per FR-022/FR-028/AF-020/DX review (PF-02). Added `docs/verification.md` with gate commands/results/invariant ownership and linked it from all four navigation docs.

## Phase 36: Convergence

**Purpose**: close the remaining codebase-vs-specification gaps found by the 2026-12-11 convergence audit: public-path panic safety, close-sync semantics, MSRV scope, API-surface and unsafe-invariant proof, interop fixture completeness, and the error-path matrix. Existing open tasks (T259–T261, T266, T274–T276, T279–T281, T283–T286) remain the owners of the close/failure/cross-process/TLA+/performance/DX work and are not duplicated here.

- [X] T289 Replace the `panic!("bolt.db.meta: invalid meta page")` in `src/db.rs:784` with an actionable `Error::Invalid` return from `RawDB::meta()` (or a fallible `try_meta` used by public paths), update the `stats`/`sync`/no-freelist-sync callers, and add a regression test proving a double-invalid meta cannot panic a public path per FR-015/SC-006 (CF-01, contradicts). `RawDB::meta()` now returns `Result<Meta>` with no panic, callers propagate the error, and `invalid_cached_meta_returns_an_error_instead_of_panicking` passes.
- [X] T288 Decide and test `DB::close` sync semantics: it currently calls `sync_file()` unconditionally, so a `no_sync` database still fsyncs on close (a durability safety net that bbolt does not have). Either keep the safety net and document it as an intentional deviation with a `no_sync` close test, or match bbolt and skip the sync; update `api-contract.md` and `tests/options.rs` per FR-039/FR-015 (CF-02, partial). Kept the safety net, documented the intentional deviation in `api-contract.md`, and added `close_keeps_the_fsync_safety_net_when_no_sync_is_enabled` plus `tests/options.rs:no_sync_close_persists_and_releases_the_lock`.
- [X] T287 Document and enforce the MSRV scope: the library builds on Rust 1.85 (`cargo +1.85 check --lib --all-features` verified locally), while the full test suite requires Rust >= 1.87 because `shuttle-engine 0.1.9` uses unstable `unsigned_is_multiple_of`; added the `msrv` CI job and release-gate dependency, pinned `proptest = "=1.11.0"` (1.12.0 requires 1.88), and documented the split in `README.md` and `plan.md` per Constitution VI (CF-03, partial).
- [X] T290 Add the design-pattern parity matrix to `contracts/engine-feature-map.md` §15 mapping each bbolt Go design pattern (file locking, mmap, meta pages, allocation, freelist, COW, B+tree, nested buckets, cursors, batch, recovery, statistics, errors, lock order, zero-copy) to its Rust mechanism, executable proof, and deliberate deviations per FR-020/FR-027/FR-042 (CF-04, partial).
- [X] T291 Add a machine-checkable public API surface snapshot test (`tests/api_surface.rs`) that asserts the exported type/function inventory and signatures (or a stable rustdoc-derived snapshot) so accidental SemVer breaks fail CI per Constitution II/FR-057 (CF-05, missing). Added `tests/api_surface.rs` with export/method inventory checks, compile-time signature assertions, and public field type pins; `cargo test --test api_surface`, `cargo fmt --check`, and `cargo clippy --all-targets -- -D warnings` pass.
- [X] T292 Publish an unsafe inventory with per-block invariants and add Miri/ASan evidence: document the four allowlisted sites (mapping/arena lifetime branding, mmap construction), add a nightly Miri job for pure codec/arena tests and an ASan/LSan fuzz job, and keep `scripts/check-allowlist.sh` at exactly four findings per FR-045/SC-019 (CF-06, missing). Added `docs/unsafe.md`, nightly `miri` and `asan-fuzz` jobs, and a contract pin for the four sites/allowlist count.
- [X] T293 Audit bidirectional Go interop fixtures for every format feature — inline buckets, overflow pages, Array/HashMap freelist, no-freelist-sync, nested buckets, and sequences — and add missing fixtures/tests under `tests/fixtures/bbolt/v1.4.0/` and `tests/interop.rs` per FR-016/FR-027/SC-005 (CF-07, partial). Added Go-written HashMap-freelist and no-freelist-sync modes plus Rust-written HashMap read-back; the 20-test interop matrix now covers both directions for Array/HashMap, no-freelist-sync, inline/nested, sequences, and overflow.
- [X] T294 Add an error-path matrix test that constructs every public `Error` variant through the public API and asserts actionable `Display` messages; remove or justify the never-constructed `ResizeFail`/`FreePagesNotLoaded` variants, coordinating with T275 per FR-015/SC-006 (CF-08, partial). Added `tests/error_contract.rs` covering all 20 remaining variants; `cargo test --test error_contract`, `cargo test --test api_contract --test api_parity --test verification_contract`, `cargo fmt --check`, and `cargo clippy --all-targets -- -D warnings` pass.

## Phase 37: Panic Discipline and Format-Constant Hygiene

**Purpose**: enforce the Constitution VI panic boundary mechanically and remove unnamed format/layout literals, closing the 2026-12-11c analysis findings PF-07..PF-18. Tests first: every task starts with a failing regression, contract, or gate test before the implementation change per constitution V.

**Dependencies & Execution Order**: T295 → T298 → T296 (the pinned panic-source inventory must be captured after the cleanup so allowances are minimal). T297 and T301 are independent `[P]`. T299's dependency half waits for D9; T301's retry value waits for D11 (name the constant first, set the value on decision). T296 and T300 both touch `src/common/page.rs`: land T300 after T298 and before T296's count is pinned, or serialize T300 behind T296.

- [X] T295 Add `tests/recovery.rs` regressions that build a checksum-valid file with `freelist >= pgid` (and `root >= pgid`) and assert `DB::open_with`/`update` return `Error::Invalid` instead of panicking; then validate root/freelist page ids against the high-water mark and reserved pages at open (`src/common/meta.rs` select/decode path), return `Result` from `Freelist::free` or prove the assertion unreachable (`src/freelist.rs:232,236`), replace the two `panic!`s in `Meta::write_to_buffer` with `Error::Invalid` (`src/common/meta.rs:78,84`), route `RawDB::meta()` through the tested `select_meta` selector in coordination with T289, and annotate the parity-matrix rows as bounded deviations (error instead of reference panic) per FR-002/FR-015/SC-006 (PF-07, PF-09, PF-13). Added checksum-valid root/freelist regressions, open-time page-id validation, fallible `Freelist::free`/`SpillSink::free`, panic-free `Meta::write_to_buffer`, and `RawDB::meta` through `select_highest_valid_slot`; parity rows 158/159 are annotated bounded deviations.
- [X] T298 Consolidate the little-endian codec helpers into `src/common/page.rs` (`pub(crate)`) and delete the private copies in `src/node.rs`; rewrite every untrusted-byte decode path in `src/common/page.rs`, `src/common/meta.rs`, `src/common/bucket.rs`, `src/node.rs`, and `src/cursor.rs` with fallible slice APIs (`get`, `first_chunk::<N>()`, `split_at`, `chunks_exact`) so no `unwrap()`, `expect()`, or unchecked index remains in a decoder; keep the Verus/Kani-mounted mirrors valid and prove zero behavior change with the existing fixture, fuzz, and Kani gates per FR-015 (PF-10, PF-11). Shared `read_u*`/`put_u*` helpers are now `pub(crate)`, node copies are deleted, and all decode slices are fallible; formal pins, Kani, Verus, fuzz, and 61 targeted tests pass.
- [X] T296 Add the fail-closed panic-source gate: `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable, clippy::todo, clippy::unimplemented))]` in `src/lib.rs`; document each retained internal-invariant site with an `// INVARIANT:` comment and an explicit allowance; extend `scripts/check-allowlist.sh` (or add `scripts/check-panic-allowlist.sh`) to scan the library target for non-debug `assert!`/`assert_eq!` and to fail on unlisted sites or stale allowances; wire it into the CI `lint` job and pin the inventory in `tests/verification_contract.rs`; update `contracts/kani-coverage.md` per FR-015/SC-019 (PF-08). Added the lint denies, invariant allowances, `scripts/check-panic-allowlist.sh` (2 audited asserts), CI lint step, contract pin, and kani-coverage section.
- [X] T297 Add the structure-aware fuzz target `fuzz/fuzz_targets/meta_semantic_constraints.rs` that mutates meta fields (root/freelist page ids, high-water mark, txid, page size) and repairs the FNV-1a checksum before reopening, asserting only `Error` outcomes and no panic from open/view/update/stats/sync; register it in the fuzz evidence, CI, and weekly schedule per FR-053/SC-026 (PF-07). Added the target, Cargo registration, runner target list, and fuzz evidence coverage.
- [X] T299 Apply D9 to `src/common/types.rs` and `Cargo.toml`: make `Byte` `pub(crate)` or inline it, document `Key`/`Value` as owned staged bytes, remove or retain `bytes`/`bytemuck`/`fnv` per the decision, add a pinned unused-dependency gate (`cargo machete` or `cargo-udeps`) to CI, reconcile the declared-but-prohibited `bytemuck` state, and update the dependency tables in `plan.md` and `research.md` per FR-045 (PF-12). Kept the three user-approved crates, made `Byte` crate-private, documented staged aliases, added pinned `cargo machete` with only those three ignores, and updated both dependency tables.
- [X] T300 Name the layout constants and pin them: declare page-header field offsets, leaf/branch element field offsets, meta body field offsets and checksum span, reserved/initial page ids, the count sentinel, and the inline-bucket threshold as `const`s owned by `src/common/page.rs`, `src/common/meta.rs`, and `src/common/types.rs`; replace every layout literal in `src/node.rs`, `src/tx.rs`, `src/freelist.rs`, and `src/cursor.rs`; add compile-time assertions for `PAGE_HEADER_SIZE`, element sizes, `BUCKET_HEADER_SIZE`, and `META_PAGE_SIZE`; add a `tests/format_constants.rs` contract test and the reference-ownership table in `contracts/file-format.md` per FR-002 (PF-17). Added named offsets/sentinels/initial ids, compile-time pins, `tests/format_constants.rs`, and updated the ownership table.
- [X] T301 Align the architecture mapping-size matrix in `src/os.rs` with bbolt v1.4.0 (mips64/mips64le 512 GB, mips/mipsle 1 GB, riscv64/s390x 256 TB) with a compile-check target list test, and replace the `5` ms lock retry literal in `src/db.rs:279` with a named `FLOCK_RETRY_INTERVAL` whose value follows D11; document the timing deviation or parity in `api-contract.md` and the parity matrix per FR-036 (PF-15, PF-16). Added the 512 GB/1 GB/256 TB cfg matrix, architecture coverage test, `FLOCK_RETRY_INTERVAL` (5 ms, D11), and documented the bounded timing deviation.

## Phase 38: Review Remediation — Engine Correctness, Rust Hygiene, and Verification Gates (2026-12-14, ERF-001–ERF-023)

**Purpose**: close the 2026-12-14 engineering-review and cross-artifact audit findings (`spec.md §Engineering Review Findings`): fix the release-blocking engine/recovery/security defects (ERF-001–ERF-009, ERF-019–ERF-020), apply Shape A common constants (`src/common/types.rs`), verified-crate wiring (`bytes`, `fnv`, non-derive `bytemuck`), and Rust hygiene cleanup (ERF-022), close CI/Kani/TLA+/contract guard gaps (ERF-012–ERF-016, ERF-021, ERF-023), then address commit cost (ERF-017), binary search on committed pages (ERF-018), and evidence regeneration (ERF-010). No public API surface is added. Design: `plan.md` "Remediation Architecture"; research: `research.md §22`; model: `data-model.md` "Remediation model"; rules: `contracts/btree-engine.md` "Remediation rules".

**Tests**: REQUIRED and red first (constitution V, FR-021/FR-023/FR-025/FR-026). Every regression named below is written and run red against the unfixed code, then the test and its fix land in one commit. No red test is committed alone, no test is `#[ignore]`d, and no existing test is weakened. Every file written by an engine regression is also checked by `go_check` (`tests/interop.rs`) and by the page-graph checker (T302).

**Decision gates (ED2–ED10)**: the owner confirmed ED2–ED8 ("confirm defaults") and ED9–ED10 ("Shape A for `src/common/types.rs`; keep and wire verified `bytes`, `fnv`, and non-derive `bytemuck`") on 2026-12-14; all answers are recorded in `plan.md` "Decision record" and `spec.md` "Decision record (2026-12-14)". A task marked `[EDn]` MUST verify that record before it starts (it is present) and takes its confirmed branch; the tasks marked `[EDn=B]` are not applicable and are closed without work.

- [X] T302 [P] Add the independent page-graph invariant checker in `tests/common/page_graph.rs` (register it in `tests/common/mod.rs`): decode the file image from `contracts/file-format.md` without engine code (page header, leaf and branch elements, meta selection, freelist page, inline bucket header); from the selected metadata check no page-0 or out-of-range reference, no page referenced twice, reachable and free pages disjoint, every unreachable page below the high-water mark free (skipped for the no-freelist-sync sentinel), keys strictly increasing, first key ≥ the ancestor separator and < the next ancestor separator (reference `tx_check.go` rules), and in strict mode (files written by this crate) each separator equal to its child's first key; keep the core a pure function over `&[u8]` and add unit tests that seed a page-0 reference, a double reference, a leaked page, and a misordered leaf and assert each violation is reported; add `tests/page_graph.rs` running the checker in reference mode over every file in `tests/fixtures/bbolt/v1.4.0/` with zero violations (ERF-004, ERF-016; required under both ED6 alternatives) per FR-016/SC-005.
- [X] T303 Add the small-page regime parameters in `tests/common/regime.rs` (after T302; same `mod.rs`): `merge` (1 KiB pages, 5-byte keys, 47-byte values, 60–240 keys, range deletes and re-inserts), `deep` (1 KiB pages, 200-byte values, 120–600 keys), and `prepend` (200 × 70-byte records, then 500 smaller keys in a second transaction), each driven by a seed and ending with a `check_effective(&BucketStats)` assertion of `depth ≥ 2` and `leaf_page_n ≥ 3` after reopen; add one test per regime proving the shape is reached on the current engine (ERF-014; required under both ED6 alternatives) per FR-026/SC-012.
- [X] T304 [US3] Add red regressions in `tests/cursor_contract.rs` — `seek_at_leaf_end_continues_to_next_leaf` (R4: 100 records at 1 KiB pages, `seek(key + "9")` for 99 keys, read-only and writable), `traversal_skips_leaves_emptied_in_the_transaction` (R3: `get(k0000)`, delete `k0012..=k0024`, then `first`, `last`, `next`, `prev` in the same transaction), and `cursor_boundary_matrix` (empty bucket, seek before the first and after the last key, `next` at the end then `prev`, `prev` at the start then `next`, delete then `next`) — then replace the two cursor implementations in `src/cursor.rs` with one algorithm over `ElemRef` (`Node` and `Mapped` through `is_leaf`, `count`, `child(i)`, `leaf(i)`) ported from `cursor.go` at v1.4.0: `search`/`nsearch` lower bound, `Seek` continues with `next` at leaf end, `First`/`Last` continue with `next`/`prev` on an empty leaf, `next`/`prev` skip emptied leaves and keep the edge position when exhausted, `delete` keeps the stack on the deleted slot; keep `cursor_delete_preserves_position_for_next_and_prev` and `cursor_skips_empty_pages_after_prefix_and_suffix_deletes` unchanged (ERF-005, ERF-006) per FR-012/FR-020.
- [X] T305 [US2] Add `mapped_binary_search_matches_linear_scan` as a unit test in `src/common/page.rs` (where `pub(crate)` `MappedPage` is accessible and runnable under Miri `--lib`; covering empty, one element, key before first, between keys, and past end), replace the scratch stub in `tests/page_test.rs` with public-API page-boundary lookup/seek regressions, and make `RawTx::mapped_find` in `src/tx.rs` and the mapped `seek` in `src/cursor.rs` binary-search page elements by index instead of scanning (ERF-018, ERF-023) per FR-033/FR-044.
- [X] T306 [US3] Add red regressions in `tests/bucket_namespace.rs` — `delete_child_then_parent_frees_each_page_once` (R6), `moved_bucket_then_deleted_source_keeps_live_pages` (R7), `promoted_persisted_nested_bucket_is_found_in_tx_and_after_reopen` (R8), `move_into_own_descendant_is_rejected_without_change` (R9) — then free a deleted bucket's tree from the transaction's live state at delete time in `src/tx.rs` (`free_bucket_tree`: materialized nodes give their old page once, unmaterialized pages give themselves, their overflow span, and their children, nested headers give their subtree; pages go to `pending[txid]`), remove `deleted_roots` and the snapshot walk for deleted buckets, resolve root-level bucket existence from the live top-level tree, and reject a move into the moved bucket or one of its descendants with `Error::SameBuckets` before any change; record both deviations (the R9 rejection and the cursor delete-then-next rule of `plan.md` CT-5) in `api-contract.md §13`, `contracts/engine-feature-map.md`, and `contracts/main-scope-gap-analysis.md`; each test also runs `go_check` (ERF-007) per FR-008/FR-010/FR-019/FR-035.
- [X] T307 [US1] Add a test-only I/O trace seam in `src/db.rs` (`BOLTDB_TEST_IO_TRACE=<path>` under `#[cfg(any(test, debug_assertions))]`, one line per data write with offset and length and one per sync, next to the existing failure-injection seam) and red regressions in `tests/commit_order.rs` (`non_growing_commit_syncs_data_before_meta`, `data_sync_failure_keeps_previous_state`) plus `src/db.rs::tests::failed_meta_write_leaves_datasz_unchanged` — then add the data sync in `src/tx.rs::write_committed` before `publish_meta_with_mapping` (skipped only under `no_sync`), route `build_mapping` growth sync through `sync_file()` with `Ordering::Acquire` (`src/db.rs:790-792`), and advance `datasz` only after `write_meta` succeeds (removing pre-meta `datasz` bumps at `src/db.rs:805,819`), taking the existing freelist-restore rollback on failure; state the order in `docs/arch.md §4` and `contracts/btree-engine.md` (ERF-008, ERF-020; required under both ED4 alternatives) per FR-003/FR-008/FR-019/FR-022/SC-002.
- [X] T308 [P] Add `tests/commit_cost.rs` recording the ERF-017 baseline into `verify/evidence/perf-baseline/commit-touch.json` (`tx_stats.page_count`, `write`, and the elapsed time of a single-record edit with 5 and 20 untouched top-level buckets of 5,000 records each; today `page_count = N + 3`) and asserting only the correctness bound (the edit is durable and the untouched buckets are unchanged); no performance limit until T330 (ERF-017) per FR-033/FR-044.
- [X] T309 [P] Make `tests/hidden_state_inventory.rs` resolve every identifier cited in the "Owning verification artifact" column of `hidden-state-inventory.md` — a TLA+ conjunct must match a definition in a `verify/specs/*.tla` module, a test must match a `fn` in `tests/` or `src/`, a Kani harness must appear in `verify/formal/kani/harnesses.json` — and replace the three stale citations (`MetaParity`, `CurIsMax`, `NodeArena::adopt`) with real names (ERF-013; required under both ED7 alternatives) per FR-047/SC-021.
- [X] T310 [US2] [ED3] ED3 is recorded (owner, 2026-12-14: port the reference mechanics); add the red regression `sibling_merge_uses_key_order_after_out_of_order_reads` in `tests/btree_rebalance.rs` (R1: 60 records, `get(k0059)`, delete `k0016..=k0020`; all 55 remaining records reachable after reopen) and the mechanic test `node::engine_tests::merge_selects_key_adjacent_sibling_after_out_of_order_materialization` in `src/node.rs`, then make `Node::key` the parent's separator (remove `parent_key`), take sibling position from parent inode order (`child_index` = first inode key ≥ `child.key`), and route child/sibling materialization and cache eviction through a transaction-backed `NodeSource` (`materialize(parent, pgid)` checking `arena.contains(id)` + `evict(pgid)`) in `src/node.rs` and `src/tx.rs` (ERF-001, ERF-023) per FR-004/FR-009/FR-016/FR-026.
- [X] T311 [US2] Add the red regression `merge_survivor_is_rewritten` in `tests/btree_rebalance.rs` (R2: `get(k0003)`, delete `k0016..=k0028`; 47 records after reopen and 47 visible to a new cursor in the transaction) and the mechanic tests `merge_survivor_is_marked_for_rewrite`, `removed_node_pages_are_returned_once`, `root_collapse_returns_child_page`, and `collapse_root_materializes_untouched_child_and_evicts_cache` in `src/node.rs`, then express structural changes as the arena operations `merge_into`, `remove_node`, and `collapse_root` (materializing an untouched lone child via `NodeSource`; with `split_node` from T312), each marking its survivors for rewrite, evicting removed/collapsed pages via `NodeSource::evict(pgid)`, and returning removed page ids to `SpillSink::free`; update `verify/formal/kani/node_arena.rs` (`adopt_fields` → `collapse_root`) and `src/formal_pin.rs` so Kani and congruence pins stay green; assert that the page-graph checker reports no leaked page on the written file (ERF-002, ERF-004, ERF-023) per FR-004/FR-008/FR-017/FR-026.
- [X] T312 [US2] Add the red regression `prepend_split_writes_no_page_zero_separator` in `tests/btree_rebalance.rs` (R5: 200 × 70-byte records, then `a0000..a0499` in a second transaction; every bucket readable after reopen, `go_check` passes) and the mechanic test `split_leaves_no_page_zero_separator` in `src/node.rs`, then order `spill` as the reference does — children sorted by key and spilled first, split, for each part free the old page, allocate, write, then insert or replace the parent separator — and delete the page-0 placeholder and the de-duplication pass in `src/node.rs` (ERF-003) per FR-002/FR-016/FR-026.
- [X] T313 [US2] Apply the reference thresholds in `src/node.rs`: no split at `MIN_KEYS_PER_PAGE × 2` entries or below for leaves and branches (clamping split index to `MIN_KEYS_PER_PAGE`), and a rebalance threshold of `page_size × fill / REBALANCE_THRESHOLD_DIVISOR` accepting internal `fill_percent: f32` (with `src/tx.rs` passing `DEFAULT_FILL_PERCENT`, since `Bucket.FillPercent` stays excluded per `api-contract.md §10`); add the mechanic tests `leaf_with_four_entries_does_not_split` and `rebalance_threshold_follows_fill_percent`; keep `contracts/btree-engine.md` in sync (ERF-011) per FR-016/FR-020/FR-027.
- [X] ~~T314 [US2] [ED3=B] Alternative to T310–T313 (only when ED3 = minimal arena patch): keep the placeholder scheme and the dual key convention, sort `children` by key after every mutation, set the dirty flag on the merge survivor, collect page ids in `release`, and drop page-0 entries when a parent is written in `src/node.rs`; then run the R1, R2, and R5 regressions and record ERF-011 as an open deviation in `contracts/engine-feature-map.md`.~~ Not applicable: ED3 default confirmed by the owner on 2026-12-14.
- [X] T315 [US2] Add `tests/btree_regime.rs`: a seed-driven model comparison (`common::ordered_model::OrderedModel`) of the three regimes from `tests/common/regime.rs`, each with reopen, forward and reverse cursor comparison, the page-graph checker, and `go_check`; revert each fix of ERF-001 to ERF-007 once locally and confirm that at least one regime fails before restoring it (ERF-014; required under both ED6 alternatives) per FR-026/FR-052/SC-012.
- [X] T316 [US2] Raise `tests/property_verification.rs` to the merge regime (1 KiB pages, 3-byte keys, 12–40-byte values, 64–256 operations per case grouped into transactions, `PROPERTY_CASES` default 48) and extend `fuzz/src/lib.rs` and `fuzz/fuzz_targets/` with structured corpora for all three regimes; keep the default run under 60 seconds and record the target list in the `scripts/run-fuzz.sh` evidence (ERF-014; required under both ED6 alternatives) per FR-026/FR-052/FR-053/SC-024.
- [X] T317 [US4] [ED4] ED4 is recorded (owner, 2026-12-14: full parity); take a read transaction's snapshot and register its pin in one critical section (a begin-read boundary in `src/db.rs` under the mapping read lock, used by `RawTx::load` and `close` in `src/tx.rs`) and add the Shuttle schedule `reader_pin_is_atomic_with_snapshot_under_writer_release` in `tests/deterministic_simulation.rs` (ERF-009) per FR-006/FR-007/FR-032/FR-043/SC-004/SC-017.
- [X] T318 [US2] [ED2] ED2 is recorded (owner, 2026-12-14: extend the existing harness); add the replay protocol v2 in `tests/common/replay.rs` — header `{ page_size, value_size, seed }`; operations `begin_write`, `commit`, `rollback`, `create_bucket`, `create_bucket_if_not_exists`, `delete_bucket`, `move_bucket`, `put`, `delete`, `get`, `seek`, `first`, `last`, `next`, `prev`, `cursor_delete`, `for_each`, `next_sequence`; step records `{ step, kind, outcome }`; `classify_go_error` from `api-contract.md §8`; a deterministic generator and a delta-debugging reducer — with unit tests for generator determinism and reducer minimality (ERF-015) per FR-021/FR-042/FR-058.
- [X] T319 [US2] [ED2] Add the `replay` mode to `tests/go/interop/main.go` (reads the operation file, opens with the header page size, prints one step record per operation and one snapshot record per commit, with an optional reference consistency check after each commit) and keep the existing modes; rebuild through the existing `interop_bin` helper (ERF-015) per FR-056/FR-059.
- [X] T320 [US2] [ED2] Add `tests/differential_replay.rs` (`DIFF_CASES` seeds; every step record and post-commit snapshot compared with the reference; the reference consistency check on the Rust file; the two excluded steps named in the report; the first mismatch reduced and written to the corpus) and wire it into `scripts/run-integrated-verification.sh`; extend `scripts/validate-verification.py --strict` to check the corpus registry (ERF-015) per FR-058/FR-059/SC-029.
- [X] T321 [US2] [ED2] Add `tests/corpus/differential/README.md` and `tests/differential_corpus.rs` replaying every corpus file against the model and, when the Go toolchain is present, against the reference; register the directory in `scripts/validate-verification.py` (ERF-015) per SC-024/SC-029.
- [X] T322 [P] [ED5] ED5 is recorded (owner, 2026-12-14: two coupled models); add `verify/specs/BoltCommon.tla` (shared key, generation, page-set, and `pending`/`free` operators) and `verify/specs/BoltCommit.tla` with `BoltCommit.cfg` (alternating non-active slot / `txid % 2`, `MaxTxid = 3`, two readers; retaining all `FR-049`/`B5` actions `BeginRead`, `EndRead`, `CommitSuccess`, `CommitFailure`, `CommitResizeFailure`, `DataSyncLost`, `Rollback`, `Remap`, `BatchQueue`, `BatchCommit`, `BatchRetry`, `ReleasePending`, `UseHandle`, `CloseDB`, `ReopenDB`; invariants `MetaNeverAheadOfData`, `PinWithSnapshot`, `SelectionHighestValid`, `NoReuseOfPinned`, `FixedLockOrder`, `CloseRequiresIdle`, `HandlePinned`, `ClosedHandlesDisabled`) (ERF-012, ERF-023) per FR-049/SC-022.
- [X] T323 [ED5] Add `verify/specs/BoltBtree.tla` with `BoltBtree.cfg`, extending the common and commit state: node level, ordered keys, parent, page, and dirty flag; actions `PutKey`, `DeleteKey`, `SplitNode`, `MergeNodes`, `RemoveEmptyNode`, `CollapseRoot`, `SpillNode`, `PublishTree`; invariants `OrderedLeaves`, `SeparatorIsFirstChild`, `ReachableEqualsStaged`, `NoPageZeroReference`, `LiveFreeDisjoint`, `FreedExactlyOnce`, `MergedPairAdjacent`; bounds of at most 6 keys, 12 pages, two levels, and 10 minutes or 50 million states per run (ERF-012) per FR-047/FR-049.
- [X] T324 [ED5] Add the `Defects` constant (`SiblingByAccessOrder`, `SurvivorNotRewritten`, `PlaceholderSeparator`, `PagesDroppedOnRemove`, `FreeFromStaleSnapshot`, `NoDataSync`, `PinAfterSnapshot`) to both models, declare the expected outcome per defect in `verify/specs/outcomes.json`, make `scripts/verify.sh tla` run both models with and without each defect and fail unless a violation is found with the defect and none without, remove `verify/specs/Bolt.tla` and `Bolt.cfg`, and update `tests/verification_contract.rs::tla_model_pin_and_fail_closed_wiring_contract`, `verify/evidence/formal-coverage-ledger.json` (`tla_model` and invariant artifact paths), `tests/hidden_state_inventory.rs` (`ARTIFACT_PATTERNS`), `verify/specs/README.md`, `docs/verification.md`, and `contracts/engine-feature-map.md §12`; extend `tests/formal_coverage_contract.rs` to assert that the matrix names ERF-001 to ERF-009 (ERF-012, ERF-013, ERF-023) per FR-049/SC-021/SC-022.
- [X] ~~T325 [ED5=B] Alternative to T322–T324 (only when ED5 = one model): extend `verify/specs/Bolt.tla` in place with the node state and a coupled `PublishTree` action, keep the defect matrix and the `Bolt.cfg` bounds (at most 6 keys, 12 pages, `MaxTxid = 3`, two readers), and update the same documents and contract tests (ERF-012).~~ Not applicable: ED5 default confirmed by the owner on 2026-12-14.
- [X] T326 [ED7] ED7 is recorded (owner, 2026-12-14: correct and enforce); un-tick the 17 contradicted items (`checklists/btree-engine.md` CHK013, CHK016, CHK020–CHK022, CHK026–CHK028, CHK034, CHK036; `checklists/foundation-quality.md` CHK014, CHK017, CHK018, CHK027; `checklists/api.md` CHK027, CHK029, CHK032) with the note `→ ERF-nnn; evidence required: <test name>`, rewrite the two copied evidence rows in `checklists/api.md`, and add to each checklist the rule that an item is ticked only when its cited test exists and passes (ERF-013) per FR-047/SC-021.
- [X] ~~T327 [ED7=B] Alternative to T326 (only when ED7 = copied rows only): rewrite the two copied evidence rows, keep the citation enforcement of T309, and record the 17 contradicted ticks as an accepted risk in the `spec.md` Remediation status (ERF-013).~~ Not applicable: ED7 default confirmed by the owner on 2026-12-14.
- [X] T328 [ED6] ED6 is recorded (owner, 2026-12-14: all four gates); widen the `miri` job in `.github/workflows/ci.yml` to `node::engine_tests`, `freelist::tests`, `common::page::tests` (covering `T305` synthetic `MappedPage` binary-search unit tests), and pure page-graph unit tests (`cargo +nightly miri test --test page_graph pure_`, isolated from the file-I/O fixture sweep), remove global `-Zmiri-disable-isolation` from pure Miri steps, and name the I/O-backed suites that stay outside Miri (ERF-016, ERF-021) per FR-045.
- [X] T329 [ED6] Add the weekly and manual-dispatch `mutation` job to `.github/workflows/ci.yml` running `cargo-mutants` over `src/node.rs`, `src/cursor.rs`, and `src/freelist.rs` with `cargo nextest run`; record the budget in the workflow and the job summary — at least 90 % of mutants caught in the rebalance, split, spill, seek, next, and prev functions and at least 85 % overall, timeouts block acceptance, baseline from the first run and enforced from the second — and document it in `docs/verification.md` (ERF-016) per FR-060.
- [X] T334 [US1] Gate `BOLTDB_TEST_MAPPING_FAILURE` behind `#[cfg(any(test, debug_assertions))]` (`src/db.rs:375-378,505-506`) with a contract check `release_build_disables_mapping_failure_env_hook` in `tests/verification_contract.rs`; fix parity-free meta recovery in `src/db.rs:532-540,656-693` to decode and cache both disk meta slots at open, track `active_meta_slot`, and write new commits to the non-active physical slot so a parity-free file never overwrites or zeroes the sole valid meta copy on commit or failure, with red-first regression `parity_free_meta_recovery_does_not_overwrite_sole_valid_slot` in `tests/recovery.rs` (ERF-019, ERF-020) per FR-003/FR-015/FR-046.
- [X] T335 [ED10] ED10 is recorded (owner, 2026-12-14: Shape A); consolidate all cross-module format and engine constants into `src/common/types.rs` (`MAGIC`, `VERSION`, `MAX_KEY_SIZE`, `MAX_VALUE_SIZE`, `MIN_KEYS_PER_PAGE`, `DEFAULT_FILL_PERCENT`, `MIN_FILL_PERCENT`, `MAX_FILL_PERCENT`, `REBALANCE_THRESHOLD_DIVISOR`, `PAGE_HEADER_SIZE`, `BRANCH_PAGE_ELEMENT_SIZE`, `LEAF_PAGE_ELEMENT_SIZE`, `BUCKET_HEADER_SIZE`, `META_PAGE_SIZE`, `META_SLOT_COUNT`, `PGID_SIZE`, `PAGE_COUNT_SENTINEL`, `BUCKET_LEAF_FLAG`, `PGID_NO_FREELIST`, `FIRST_DATA_PGID`, `INITIAL_*`, `INLINE_BUCKET_THRESHOLD_DIVISOR`, `MAX_MMAP_STEP`, `DEFAULT_MAX_BATCH_*`, `DEFAULT_ALLOC_SIZE`, `FLOCK_RETRY_INTERVAL`, `LINUX_MAP_POPULATE`), re-export public `MAX_KEY_SIZE`/`MAX_VALUE_SIZE` via `src/bucket.rs` and `src/lib.rs`, keep codec-private wire byte offsets (`*_OFFSET`) in `src/common/{page,meta,bucket}.rs` compile-time pinned to `types.rs`, eliminate all 7 residual layout magic literals (`src/db.rs:330-334,493,532,537,656`, `src/tx.rs:507`, `src/common/bucket.rs:46-47,62-63`, `src/common/meta.rs:40,113,119`, `src/node.rs:509`), share `meta_error_rank` (`src/common/meta.rs`) and `checked_page_offset` (`src/common/page.rs`), and replace brittle `include_str!` checks in `tests/format_constants.rs` with compiled value/layout assertions (ERF-022) per FR-002/FR-015.
- [X] T336 [ED9] ED9 is recorded (owner, 2026-12-14: keep and actively wire verified `bytes`, `fnv`, and non-derive `bytemuck`); add `PageBuf = bytes::BytesMut` and `SharedBytes = bytes::Bytes` in `src/common/types.rs` backing `OwnedPage` (`BytesMut::zeroed` in `src/common/page.rs`) and immutable `RawBucket::inline_page` (`Option<SharedBytes>` in `src/tx.rs`) while keeping committed reads zero-copy `&'tx [u8]`; wire `fnv::FnvHasher` into `src/common/meta.rs::fnv1a64` (eliminating the manual `bytes[index]` loop while keeping zero allocations and Kani `meta_format` passing); drop `features = ["derive"]` from `bytemuck` in `Cargo.toml`, wire `bytemuck::fill_zeroes` for page/slot zeroing, narrow `scripts/check-allowlist.sh` to ban `Pod`/`Zeroable` derives, `zerocopy::`, and wire casts (`bytemuck::cast*`/`from_bytes*`/`pod_read_unaligned`) while allowing `bytemuck::fill_zeroes`, and remove `[package.metadata.cargo-machete]` ignores (updating `tests/verification_contract.rs`); clean Rust hygiene: remove crate-wide `#![allow(clippy::mut_from_ref, ...)]` and legacy `extern crate` in `src/lib.rs`, move `#![cfg_attr(not(test), deny(...))]` outside the crate doc-example fence, remove blanket `#![allow(dead_code)]` in `src/node.rs` (after T310–T313), drop non-FFI `#[repr(C)]` from `Inode` and `BucketStats`, narrow `src/os.rs::MAX_MAP_SIZE` to `pub(crate)`, and replace unchecked `index as u32` casts in `src/node.rs` (ERF-022) per FR-015/FR-030/FR-045.
- [X] T337 [P] Harden CI and Kani verification guards: update `.github/workflows/ci.yml` push branch `main` → `master`, add `scripts/check-allowlist.sh` to the `lint` job, reorder `release-gate` (and align `scripts/run-verification.sh`) so fuzz/integrated verification runs before finalizing and validating report hashes with `--require-fuzz`, and raise `verify/formal/kani/node_arena.rs::split_index_is_bounded` bound from `count <= 4` to `count <= 5` so the split threshold branch executes under Kani (ERF-021) per FR-045/FR-048/FR-051/FR-053/SC-022/SC-032.
- [X] T330 [US2] [ED8] ED8 is recorded (owner, 2026-12-14: defer one slice); run only after T304–T316 and T318–T321 are green: replace the commit driver in `src/tx.rs` with the reference bucket recursion — `rebalance` over the bucket's materialized nodes and opened child buckets, `spill` children first (inline conversion, then the child's root), headers written through a cursor seek on the parent's live tree, then the bucket's own root — delete `bucket_snapshot` and the per-bucket full walk, and make `tests/commit_cost.rs` assert that `page_count` is independent of the number of untouched buckets, that untouched bucket roots keep their page ids, and that the N = 20 time stays within 20 % of N = 5 on the same host (ERF-017) per FR-033/FR-044/SC-011.
- [X] T331 Update `contracts/engine-feature-map.md` (deviations: the rewrite rule, cursor delete-then-next, the move-into-descendant rejection; re-certify the rows flagged by ERF-001–ERF-023), `parity-matrix.md`, and `hidden-state-inventory.md` (rows for reader-pin atomicity, the structural node operations, page freeing, the meta-slot/`datasz` state of ERF-020, and the `NodeSource` cache of ERF-023), and link the new gates in `README.md` and `docs/verification.md` per FR-022/FR-042/FR-047.
- [X] T332 Regenerate the verification evidence at the checked-out revision — `verify/evidence/manifest.json`, `conversion-ledger.json`, `verification-report.json`, and the fuzz evidence — through `scripts/run-integrated-verification.sh`, `scripts/build-verification-report.py`, and `scripts/validate-verification.py --strict --require-fuzz`, so that `tests/verification_contract.rs::verification_evidence_is_not_stale_for_the_checked_out_revision` passes; do not regenerate before ERF-001 to ERF-009 and ERF-019 to ERF-023 are fixed (ERF-010) per SC-028/SC-029.
- [X] T333 Close the findings in the artifacts: set each ERF-001 to ERF-023 row's task column in `spec.md` to its task ids, tick the eight Closure Gates with their evidence, set the "Remediation status" to closed, mirror the result in the `plan.md` "Decision record" and `quickstart.md` scenarios 22–29, and run the full gate (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`, `scripts/check-allowlist.sh`, `scripts/check-panic-allowlist.sh`, `cargo machete`, `scripts/run-integrated-verification.sh`) per FR-025.

### Phase 38 Dependencies & Execution Order

- **Engine lane (one owner for `src/`)**: T334 → T335 → T304 → T305 → T306 → T307 → [ED3] T310 → T311 → T312 → T313 → T336 → T315 → T316 → [ED4] T317 → [ED8] T330. T308 precedes T330.
- **Harness lane**: T302 → T303; [ED2] T318 → T319 → T320 → T321 (T318 follows T303 because both register modules in `tests/common/mod.rs`).
- **Formal and checklist lane**: T309; [ED5] T322 → T323 → T324; [ED7] T326. T309 must precede T324's inventory assertions.
- **CI and Kani guard lane**: [ED6] T328, T329, and T337.
- **Closure**: T331 → T332 → T333 after every lane is green.
- T315 and T316 stay red until the node-mechanics tasks land (T310–T313), because the merge and prepend regimes trigger ERF-001 to ERF-003.
- A gated task verifies its recorded decision (ED2–ED10 all confirmed 2026-12-14) and never waits for another lane.

### Parallel execution example

```text
Lane Engine:   T334 → T335 → T304 → T305 → T306 → T307 → T310 → T311 → T312 → T313 → T336 → T315 → T316
Lane Harness:  T302 → T303 ─────────────────────────────────────────────→ T318 → T319 → T320 → T321
Lane Formal:   T309 ────────────────────────────────────────────────────→ T322 → T323 → T324 → T326
Lane CI/Kani:  T328, T329, T337 (independent files)
Then:          T317, T330 → T331 → T332 → T333
```

**Independent test criteria**: engine lane — T334 to T307 and T310 to T313 are proven by their named regressions plus `go_check` and the page-graph checker (T335/T336 by `format_constants`, `verification_contract`, Kani, and `cargo machete`); harness lane — T302 by the corrupt-image tests and the fixture sweep, T315 to T321 by the regime and differential gates with a locally reverted fix; formal lane — T324 by the defect matrix in `outcomes.json`; closure — T333 by a fully green default and integrated gate.

**MVP scope**: T302–T307 + T334 — the page-graph checker, release-hook/parity-free meta recovery, the cursor port, binary search, live-state bucket freeing, and the data sync — all decision-independent, each closing P0 findings.

---

## Phase 39: Convergence (2026-12-15, post-Phase-38 audit: CER-001–CER-013)

**Purpose**: `$speckit-converge` audited the working tree after Phase 38 (all of T302–T337 ticked; `cargo nextest run` 422/422, Verus 92/0, TLA+ 16/16 declared outcomes, Kani 162/0, integrated differential/replay/fuzz green) against `spec.md`, `plan.md`, and the pinned v1.4.0 oracle. Two Phase 38 closures are partial — the ERF-009 reader-pin window is still open in the Rust protocol (CER-001) and `Bucket::stats` reports a re-packing model rather than the file's pages (CER-002/CER-003) — `TxStats` never counts rebalance work (CER-004), the release evidence names a revision that does not contain the implementation it verified (CER-005/CER-006), the mutation budget is not a gate and the fuzz inventory drifted (CER-007/CER-013), and the crate is not yet packageable for a pre-beta release (CER-008–CER-012). Design: `plan.md` "Remediation Architecture: 2026-12-15 Convergence and Release-Readiness Findings"; research: `research.md` §24; model: `data-model.md` "Convergence and release-readiness model"; validation: `quickstart.md` scenarios 31–40. Every task is one slice; behavioral gaps are red first.

**Decision gates (CD-1 to CD-6)**: auto-decided to the recommended option during the review and confirmed by the owner ("update all issue to spec") on 2026-12-15; every answer is recorded in `spec.md` "Decision record (2026-12-15)" and in the `plan.md` decision record of the same date. A task marked `[CDn]` verifies that record before it starts (it is present) and takes the confirmed branch; no task waits for a decision.

**Tests**: REQUIRED. CER-001, CER-002, CER-004, CER-005, and CER-007 are written red first (a child-process schedule that forces the snapshot→pin interleave; a Go↔Rust statistics differential that fails on the current engine; a counter test after splitting and deleting transactions; a dirty-tree staleness guard; a budget script that fails below threshold), then the fix lands in the same commit as its test. Documentation-only tasks name the artifact they change and the test that pins it.

- [X] T338 **CRITICAL** [CD-1] (CER-001) Close the ERF-009 window: `load_writable` (`src/tx.rs:1773-1785`) calls `release_pending_pages()` under the writer lock only, while `RawDB::begin_read` (`src/db.rs:894`) holds `current_mapping.read()` across snapshot→pin and no writer path holds `current_mapping.write()` during the release, so a reader preempted between `meta()` and `add_readonly_txid` can have its snapshot's pages recycled by a writer transaction that starts in that window (the TLA+ `PinWithSnapshot` protocol is the intended one; the Rust protocol diverges). Add `meta_lock: RwLock<()>` to `RawDB` (`src/db.rs`), mirroring bbolt's `metalock`: `begin_read` takes the read guard first and holds it across the mapping read guard, the snapshot, `meta()`, and the pin; `load_writable` takes the write guard after `rwlock` and holds it across `release_pending_pages()` and `RawTx::load(db, true)` — bbolt `beginRWTx` (`db.go:828-847`) holds `metalock` across `init` and `ReleasePendingPages` — dropping it before the transaction is returned; `begin_mapping_meta`, `end_read`, `publish_meta_with_mapping`, and `close` never take `meta_lock`, so the order `rwlock → meta_lock → current_mapping → meta0/meta1 → freelist` has no cycle. Add the park hook `BOLTDB_TEST_PARK_BEGIN_READ=before_pin` + `BOLTDB_TEST_PARK_BEGIN_READ_RELEASE=<path>` under `cfg(any(test, debug_assertions))` (the `BOLTDB_TEST_IO_FAILURE` class) and write the schedule red first: `tests/deterministic_simulation.rs::pending_release_waits_for_an_in_flight_reader_begin` re-executes itself through the `spawn_child` pattern of `tests/commit_order.rs` (the child parks a reader between its snapshot and its pin, calls `begin_writable()` under a 2 s watchdog that must not fire, creates the release file, lets the reader finish, and exits 0; before the fix the writer completes inside the watchdog); add `scenario_pending_release_cannot_pass_an_unpinned_snapshot` (Shuttle: two committed generations so `pending[txid-1]` holds a page reachable from the reader's snapshot; a writer begin releases and reallocates that page; the reader still reads its records) registered under `reader_pin_is_atomic_with_snapshot_under_writer_release`; update `docs/arch.md` §4/§5 and the lock order in §7a, the pin row of `hidden-state-inventory.md` together with `tests/hidden_state_inventory.rs`, and the `RawDB.meta_lock` row of `contracts/engine-feature-map.md`; the TLA+ model is unchanged (`BoltCommit.tla` `BeginRead` is already the atomic step) per FR-007/FR-043/FR-055 (partial).
- [X] T339 **HIGH** [CD-2] (CER-002/CER-003) Make `Bucket::stats` reference-equivalent: `RawTx::bucket_stats`/`local_bucket_stats` (`src/tx.rs:915-1016`) re-pack live inodes with `NodeData::leaf_groups`/`branch_capacity` instead of reading the file's pages, so on the same file Go reports `b` LeafPageN=20/LeafInuse=129332/LeafAlloc=327680/BranchInuse=483 and Rust 9/129156/147456/232 (probe 2026-12-15, 1840 keys after range deletes; the same divergence on the exact `TestBucket_Stats` workload: Go 3/73/81920 vs Rust 2/67/65536; Go reads the Rust-written file as identical to its own, so the engine layout is already right). Walk the committed pages of every subtree not materialized in the transaction exactly like `Bucket.forEachPage` (`bucket.go:614-693`), measuring each page from the transaction's `MappingSnapshot` through the `MappedPage` accessors of `src/common/page.rs` (`count`, `overflow`, `is_leaf_page`/`is_branch_page`, `leaf_element`/`branch_element`; add only what is missing): leaf `used = PAGE_HEADER_SIZE + LEAF_PAGE_ELEMENT_SIZE × (count − 1) + last.pos + key.len + value.len` (zero elements → header only), branch `used = PAGE_HEADER_SIZE + BRANCH_PAGE_ELEMENT_SIZE × (count − 1) + last.pos + key.len`; accumulate `key_n`, `leaf_page_n`, `leaf_overflow_n`, `leaf_inuse`, `branch_page_n`, `branch_overflow_n`, `branch_inuse`, depth (max over inline sub-buckets), `bucket_n`, `inline_bucket_n`, `inline_bucket_inuse`, and `alloc = (pages + overflow) × page_size`; keep live-node accounting (`NodeData { page_count, serialized_size }`) only for pages materialized in the transaction, so `writable_bucket_stats_include_staged_edits` and `bucket_stats_subtree` keep protecting the documented staged deviation and read transactions (empty cache) match the reference exactly; add the `stats <db>` mode to `tests/go/interop` (one JSON `BucketStats` per bucket path, `a/b` joined with `/`, from `Bucket.Stats()` over `Tx.ForEach` + `Bucket.ForEachBucket`) and `tests/interop.rs::bucket_stats_match_go_on_both_implementations_files` comparing field by field on every Go-written fixture, the Rust-written merge/deep/prepend regime files, and the CER-002 probe workload; port `TestBucket_Stats` into `tests/transaction.rs::bucket_stats_match_reference_table` (4096-byte pages: BranchPageN 1, BranchInuse 149, LeafPageN 7, LeafOverflowN 10, LeafAlloc 69632, KeyN 501, Depth 2; 16384-byte pages: BranchInuse 73, LeafPageN 3, LeafAlloc 212992); make `DB::stats().freelist_inuse` (`src/db.rs:1025`) report 0 when the free and pending sets are empty (Go `MemUsed()`), keeping the estimate otherwise as a recorded parity-matrix deviation; re-certify `parity-matrix.md` rows 40–46 and the `DB.Stats`/`Bucket.Stats` rows of `contracts/engine-feature-map.md` (◐ → ✅ with the new tests); record the `stats` interop mode in `contracts/industrial-verification.md` §5; correct `docs/arch.md` §7b ("reads the durable subtree") per FR-010/FR-038/SC-015 (partial).
- [X] T340 MEDIUM [CD-3] (CER-004) Count `TxStats::split`, `rebalance`, and `rebalance_time_ns` like the reference: none is ever incremented (`split` is always 0 although `arch.md:152` says it reports live work and the spec excludes only `rebalance`/`rebalance_time_ns`), and the "rebalance is folded into the dirty-spill pass" rationale (`arch.md:153`, `src/tx.rs:1829`, `api-contract.md` §8/§11 notes, `spec.md` D6/Assumptions) is stale since T330 runs the explicit `rebalance_bucket_live` pass that `arch.md:85` itself describes. Add `SpillSink::split()` and `SpillSink::rebalanced()` as default no-ops (`src/node.rs`) so `RecordingSink` and the test sinks stay untouched, and forward them from `TxSpillSink` to `TxCounters` (`src/tx.rs`): call `split()` when `NodeArena::split_node_id` returns a right node (`IncSplit` in `splitTwo`, `node.go:263`); call `rebalanced()` in `NodeArena::rebalance` once the `unbalanced` check passes and before the fill-threshold decision (`IncRebalance`, `node.go:372`); accumulate `rebalance_time_ns` around `rebalance_all` in `rebalance_bucket_live` (`IncRebalanceTime` in `Commit`, `tx.go:197`). Write `tests/transaction.rs::tx_stats_count_rebalance_and_split_like_the_reference` red first (`split ≥ 1` after a splitting transaction; `rebalance ≥ 1` and `rebalance_time_ns ≥ 0` after a deleting transaction), delete `rebalance_statistics_remain_zero_as_documented`, and retire D6 and the "folded into the dirty-spill pass" wording in `spec.md` (D6/Assumptions), `api-contract.md` (header, §8, §11), the `TxStats` rustdoc, `docs/arch.md` §7b, and the `TxStats` rows of `contracts/engine-feature-map.md` per FR-038 (contradicts).
- [X] T341 **HIGH** [CD-4] (CER-005/CER-006) Bind the evidence bundle to the implementation it verified: `verify/evidence/manifest.json` pins `99b33dc`, which does not contain the Phase 38 sources (the bundle was regenerated from the dirty tree), and `verify/evidence/fuzz/last-run.json` records `seed: null` for every target (FR-052 requires deterministic, persistent seeds). Write the guard red first in `tests/verification_contract.rs::verification_evidence_is_not_stale_for_the_checked_out_revision`: when `recorded == HEAD`, fail if `git status --porcelain -- src tests examples benches fuzz scripts verify Cargo.toml Cargo.lock` prints anything (the `CARGO_GAMMA` skip stays); make `scripts/run-fuzz.sh:21` default `seed="${FUZZ_SEED:-20261208}"` and make the evidence writer exit 2 on an empty seed, recording the default in `docs/verification.md`; then, after T346 lands the implementation, run `FUZZ_SEED=20261208 scripts/run-integrated-verification.sh` → `scripts/build-verification-report.py` → `scripts/validate-verification.py --strict --require-fuzz` and commit `verify/evidence/*` as the last commit, so `recorded` names a committed revision that contains the verified sources and `last-run.json` records `seed: 20261208` for all ten targets per FR-024/FR-052/SC-028/SC-029 (contradicts).
- [X] T342 [P] MEDIUM [CD-5] (CER-007/CER-013) Enforce the ED6 mutation budget: the `mutation` job only writes a step summary and "enforces from the second run", but no baseline exists under `verify/evidence/` and nothing fails below ≥90 % (rebalance/split/spill/seek/next/prev) / ≥85 % overall. Add `scripts/mutation-budget.py` (parses `target/mutants/mutants.out/{outcomes.json, mutants.json, caught.txt, missed.txt, timeout.txt, unviable.txt}`; named = functions matching `rebalance|merge|split|spill|seek|next|prev` with `caught / named ≥ 0.90`; overall = `caught / (total − unviable) ≥ 0.85`; the first run writes `verify/evidence/mutation/last-run.json` with `mode: baseline` and exits 0, later runs write `mode: enforced` and exit non-zero below budget) and `scripts/run-mutation-budget.sh` (wraps `cargo mutants 27.1.0 --file src/node.rs --file src/cursor.rs --file src/freelist.rs --timeout 120 --output target/mutants --test-tool nextest`); pin `cargo install cargo-mutants --version 27.1.0 --locked` in the `mutation` job of `.github/workflows/ci.yml` and replace its summary-only step with the script; add `verify/evidence/schemas/mutation-evidence.schema.json` and `tests/verification_contract.rs::mutation_budget_evidence_is_recorded_and_enforced` pinning the script, the schema, the CI step, and both constants; make the same contract test fail when `fuzz/fuzz_targets/`, the `contracts/industrial-verification.md` §5 table, and SC-024 disagree on the target inventory (ten targets today) per FR-051/SC-032 and FR-052/SC-024 (partial).
- [X] T343 [P] MEDIUM (CER-008) Re-certify the 17 checklist items un-ticked by ERF-013 (`checklists/api.md` CHK027/029/032; `checklists/btree-engine.md` CHK013/016/020/021/022/026/027/028/034/036; `checklists/foundation-quality.md` CHK014/017/018/027) with their named passing tests — all 12 cited test names resolve and pass at the audited tree — then record the re-certification in `spec.md` "Remediation status (2026-12-14)" so "Closed" and Closure Gate 5 are backed by ticks, keeping the `scripts/check-*` citation enforcement of ED7 (partial).
- [X] T344 [P] LOW (CER-009) Complete the excluded-surface list: `api-contract.md` §10 (and its compatibility-boundary header) now lists `DB.StrictMode` (it only configures the excluded `Tx.Check`), `DB.String`, and `DB.GoString` (applied by the 2026-12-15 plan run); verify the three entries are present and extend `tests/api_surface.rs` so every excluded item, including these three, is proven unreachable from an external crate; keep the `Bucket::stats` deviation row until T339 lands per FR-010/FR-020 (partial).
- [X] T345 [P] **HIGH** [CD-6] (CER-010) Make the crate packageable for a pre-beta release: `Cargo.toml` lacks `description`, `license`, `repository`, `documentation`, `keywords`, `categories`, `readme`, and `include`; `cargo package --list` ships 463 files including `verify/` (2.1 MB), `docs/specs`, the Go oracle, and scripts. Add to `[package]` in `Cargo.toml`: `description`, `license = "Apache-2.0"`, `repository = "https://github.com/savechina/boltdb-rs"`, `documentation = "https://docs.rs/boltdb-rs"`, `readme = "README.md"`, `keywords = ["boltdb", "bbolt", "embedded-database", "key-value", "btree"]`, `categories = ["database-implementations"]`, and `include = ["src/**", "examples/**", "LICENSE", "README.md", "Cargo.toml"]` (the package stays `boltdb-rs` with the library target `boltdb`, and the version stays `0.0.1` — never bump `Cargo.toml`'s `version` or README's `boltdb-rs = "0.0.1"` in this phase; any later release bump is a separate owner decision); add `CHANGELOG.md` (Keep a Changelog; an `## [Unreleased]` section stating the v1.4.0 compatibility boundary and the documented deviations, naming no version other than `0.0.1`) and `SECURITY.md`; prove `cargo package --allow-dirty --list` shows only include-listed files (plus the generated `Cargo.lock`) and that the dry run passes, pinned by `tests/verification_contract.rs::crate_manifest_metadata_and_package_include_are_complete` per FR-057 (missing).
- [X] T346 **HIGH** [CD-6] (CER-011) Land the Phase 38 work as lane-scoped green commits: 69 modified and ~30 untracked files (engine, harness, formal models, CI, evidence, docs) form one uncommitted mass, which defeats the one-intent-per-commit and bisectability rules of AGENTS.md and Constitution V. Commit in this order with the full gate green at each step: (1) `test(btree): page-graph checker and small-page regimes` (T302/T303); (2) `fix(db): gate release test hooks and track the active meta slot` + `refactor(common): Shape A constants and verified-crate wiring` (T334/T335/T336); (3) `fix(cursor)`, `fix(bucket)`, `fix(node)`, `fix(tx)` (T304–T307, T310–T313); (4) `fix(tx): sync data before meta and pin readers with the snapshot` (T316/T317); (5) `perf(tx): reference commit driver` (T308/T330); (6) `test: differential replay, regimes, and commit order` (T318–T321); (7) `verify: TLA+ models, Kani bounds, and evidence` (T322–T324, T328/T329/T337, T332); (8) `docs: contracts, spec closure, README, and guide` including the untracked mdBook (`docs/book.toml`, `docs/src/`, `docs/.gitignore`) that `README.md` already links; each Phase 39 slice (T338–T340, T347, T342, T345) lands as its own green commit; then run T341's regeneration per Constitution V (contradicts).
- [X] T347 LOW (CER-012) Hygiene follow-ups: replace the 29 `const _: () = assert!(…)` sites in `src/common/{page,meta,bucket}.rs` with `::core::assert!` (the nightly rustc used by Kani reports a future incompatibility; confirm the report disappears from `scripts/verify.sh kani`), and remove the vestigial `#[allow(dead_code)] NodeArena::free`/`dereference` (`src/node.rs:694-733`; superseded by `free_live_node_pages` and owned inodes) with `cargo clippy --all-targets -- -D warnings` clean per FR-045 (partial).

### Phase 39 Dependencies & Execution Order

- **Engine lane (`src/` single owner)**: T338 → T339 → T340 → T347. T338 and T339 both touch `src/tx.rs`; T339's Go `stats` mode lands in the same slice as its Rust page walk; T340 waits for T339 only because both edit `RawTx` in `src/tx.rs`.
- **Evidence lane**: T341 after T346 (regeneration needs the implementation committed). T342 and T345 are independent of `src/` and of each other's primary files (`scripts/`, `.github/workflows/ci.yml`, `verify/evidence/schemas/` vs `Cargo.toml`, `CHANGELOG.md`, `SECURITY.md`); both append a test function to `tests/verification_contract.rs`, so give that file one owner in the order T342 → T345, and T341's guard edit lands last.
- **Artifact lane**: T343 and T344 are independent of the engine lane and of each other (`checklists/*.md` + `spec.md` remediation status vs `tests/api_surface.rs` + `api-contract.md` §10).
- **Landing**: T346 (commit split) is the last engine-side action; T341's regeneration commit follows it.
- Every `[CDn]` task verifies its recorded decision (CD-1 to CD-6 all confirmed 2026-12-15) and never waits for another lane.

### Phase 39 Parallel Execution Example

```text
Lane Engine:    T338 → T339 → T340 → T347 ─────────────────────────────→ T346 (commit split) → T341 (regenerate)
Lane Evidence:  T342, T345 (independent files)
Lane Artifacts: T343, T344
```

**Independent test criteria**: T338 by `pending_release_waits_for_an_in_flight_reader_begin` (child-process schedule, fails before the lock) plus the new Shuttle scenario under the release `DST_ITERATIONS` budget and `docs/arch.md` §4/§5/§7a; T339 by the Go↔Rust statistics differential on both implementations' files and the ported `TestBucket_Stats` table; T340 by the new stats test; T341 by the guarded staleness test and a seeded `last-run.json`; T342 by `scripts/run-mutation-budget.sh` exiting 0 in baseline mode and non-zero below budget in enforced mode; T343 by `scripts/check-*`; T344 by `tests/api_surface.rs`; T345 by the `cargo package` dry run; T346 by a green gate at every commit; T347 by clippy and the Kani run.

**MVP scope**: T338–T340 + T347 → T346 → T341 close the P0/P1 engine and evidence findings (CER-001–CER-006, CER-011, CER-012); T342 and T345 make the release gates real (CER-007, CER-010, CER-013); T343 and T344 close the artifact findings (CER-008, CER-009).

## Phase 40: Documentation-Comment Coverage (FR-063/SC-033, 2026-12-15, DOC-0–DOC-3)

**Purpose**: execute `plan.md` "Documentation-Comment Coverage Architecture: FR-063/SC-033": add a zero-dependency source audit and fixture contract tests, backfill rustdoc for every exported public API item and every production struct/field under `src/` (including `pub(crate)`/private structs), and wire a fail-closed CI gate alongside the independent rustdoc warning gate. Contract: `contracts/documentation-coverage.md`; decisions: `research.md §23`; model: `data-model.md` "Documentation-comment model"; validation: `quickstart.md` scenario 30.

**Tests**: REQUIRED. Scanner fixture tests in `tests/documentation_contract.rs` are written before the repository gate; the audit and the existing `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` gate are separate and both fail closed. No public API, behavior, or file-format change is permitted.

- [X] T348 DOC-0 Add `scripts/check-doc-comments.sh` (bash wrapper plus embedded Python; `--root <path>` fixture support; scan sorted `src/**/*.rs`; skip `src/testing.rs`, `src/formal_pin.rs`, and `#[cfg(test)]` blocks/items/fields; tokenize comments/strings/attributes/braces; derive exported names from `src/lib.rs` `pub use` plus public inherent methods/variants on exported types; require directly attached non-empty `///`, `/** ... */`, or `#[doc = "..."]`; reject `//`, empty docs, and `#[doc(hidden)]`; print `src/path.rs:<line>: missing documentation for <kind> <name>`; no allowlist or count baseline) and add `tests/documentation_contract.rs` synthetic fixture tests for documented items, missing public methods/enum variants, missing private and `pub(crate)` struct fields, ordinary/empty comments, `#[doc = "..."]`, excluded test-only files/`#[cfg(test)]`, and `bitflags!` handling; run the script against the repository to record the current missing-item baseline without wiring CI per FR-063/SC-033.
- [X] T349 [P] DOC-1 Backfill rustdoc in `src/db.rs` and `src/errors.rs`: cover exported `DB`, `FreelistType`, `Options`, `Stats`, `Error`, and `Result` items/methods/variants; all production structs and fields including `DB`'s tuple field, `Options` private fields converted from `//` to `///`, `RawDB`, `MappingSnapshot`, and `Batch`; include purpose, behavior, errors, transaction/lifetime/ownership/thread constraints, units, lock-order, and invariants per FR-063/SC-033.
- [X] T350 [P] DOC-1 Backfill rustdoc in `src/tx.rs`: cover exported `Tx`/`TxStats` items/methods/fields and internal structs/fields (`RawTx`, `RawBucket`, `TxSpillSink`, `TxNodeSource`, `TxCounters`), including lock-order, lifetime, ownership, and statistics invariants per FR-063/SC-033.
- [X] T351 [P] DOC-1 Backfill rustdoc in `src/bucket.rs` and `src/cursor.rs`: cover exported `Bucket`, `BucketStats`, `Entry`, and `Cursor` items/methods/fields plus internal `RawCursor` and cursor frame structs, including transaction-bound lifetimes, missing-vs-empty bucket semantics, and geometry/statistics units per FR-063/SC-033.
- [X] T352 [P] DOC-2 Backfill rustdoc in `src/common/types.rs`, `src/common/page.rs`, `src/common/meta.rs`, `src/common/bucket.rs`, `src/common/inode.rs`, and `src/os.rs`: cover every production struct/field, including a type-level comment on the `bitflags!` `PageFlags` declaration, codec invariants/layout units/lifetimes, and exported constants such as `MAX_KEY_SIZE`/`MAX_VALUE_SIZE`; leave crate-private non-struct helpers and macro-generated fields out of scope per FR-063/SC-033.
- [X] T353 [P] DOC-2 Backfill rustdoc in `src/node.rs` and `src/freelist.rs`: cover `NodeId`, `NodeSlot`, `Node`, `NodeArena`, `NodeData`, `TxPending`, `FreelistSnapshot`, and `Freelist` fields/methods with ownership, generation, tree, pending/allocation invariants, units, and lock-order notes; skip `#[cfg(test)]` helper structs per FR-063/SC-033.
- [X] T354 DOC-3 Enable the fail-closed gate: add a repository-root audit test in `tests/documentation_contract.rs` that invokes `scripts/check-doc-comments.sh` and asserts success with zero missing items; add the script to the `lint` job in `.github/workflows/ci.yml`; extend `tests/verification_contract.rs::ci_workflow_is_single_per_step_pipeline` to pin the script in `lint` while keeping the existing `doc` job (`cargo doc --no-deps` with `RUSTDOCFLAGS: "-D warnings"`) and release-gate dependency pins unchanged (depends on T349–T353) per FR-063/SC-033.
- [X] T355 DOC-3 Close documentation artifacts and verify: add the `scripts/check-doc-comments.sh` / `tests/documentation_contract.rs` gate rows to `docs/verification.md`; add FR-063/SC-033 rows to `verify/evidence/requirements-traceability.json` and update `scripts/validate-verification.py`/`tests/verification_contract.rs` only if the traceability schema requires them; run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`, `scripts/check-doc-comments.sh`, `scripts/check-allowlist.sh`, `scripts/check-panic-allowlist.sh`, and `cargo machete`; confirm no public API snapshot or format change (depends on T354) per FR-063/SC-033.

### Phase 40 Dependencies & Execution Order

- **Audit harness**: T348 (DOC-0) starts immediately; its synthetic fixture tests must pass before backfill and CI wiring.
- **Backfill lanes (parallel, disjoint files)**: T349, T350, T351, T352, and T353 all depend on T348 and can run in parallel; one owner per file group (`src/db.rs`/`src/errors.rs`; `src/tx.rs`; `src/bucket.rs`/`src/cursor.rs`; `src/common/*.rs`/`src/os.rs`; `src/node.rs`/`src/freelist.rs`).
- **Gate wiring**: T354 depends on all backfill tasks T349–T353.
- **Closure**: T355 depends on T354; run the full gate after every lane is green.
- Existing Phase 39 convergence tasks T338–T347 are independent of Phase 40 and do not share files with the documentation backfill except `src/tx.rs`/`src/db.rs` if executed concurrently; sequence those edits by owner per `AGENTS.md`.

### Phase 40 Parallel Execution Example

```text
Lane Harness:  T348
Lane Facade:   T349 || T350 || T351
Lane Internal: T352 || T353
Then:          T354 → T355
```

**Independent test criteria**: T348 by synthetic fixture cases and a non-wired baseline run; T349–T353 by the audit reporting zero missing items in each file group plus `cargo doc --no-deps`/doctests; T354 by `cargo nextest run --test documentation_contract --test verification_contract` and the CI pin assertions; T355 by the full documented gate list and zero missing items from `scripts/check-doc-comments.sh`.

**MVP scope**: T348–T354 deliver the complete documentation audit gate and all required comments; T355 is the required closure/evidence step.

## Phase 41: Public-Surface Compatibility Repair (2026-12-17, PCA-001–PCA-006, CD-7–CD-9)

**Purpose**: execute `plan.md` "Public-Surface Compatibility Repair and Reference Feature Architecture": provide the reference creation-mode parameter (`Options::mode`, FR-064), close the two parity-coverage gaps and re-cite the imprecise parity rows under the FR-058 assertion-class rule (PCA-003–PCA-005), and make the provided/excluded surface provably complete through the generated `contracts/reference-symbols.md` ledger and a bidirectional contract test (FR-065, PCA-002/PCA-006). No engine, file-format, or transaction behavior changes; the crate version stays `0.0.1` (CD-6).

**Tests**: REQUIRED. T357 and T358 tests are written before their non-test edits; T356 adds its mode tests in the same slice as the builder. The ledger script and ledger file already exist from the spec repair (`scripts/build-reference-symbol-ledger.py`, `contracts/reference-symbols.md`, 241 symbols); this phase adds the contract test, CI wiring, and the `Open` mode row.

- [X] T356 [CD-7] Add `Options::mode(u32)` (FR-064): private field `mode: u32` defaulting to `0o666`; builder `pub fn mode(mut self, value: u32) -> Self`; in `RawDB::new` (`src/db.rs:452-455`) apply `#[cfg(unix)] oo.mode(options.mode)` only on the create path (`!options.read_only`), leaving read-only opens non-creating and existing files untouched; rustdoc per FR-063. Add `mode` to `METHOD_NAMES` and `assert_public_signatures` in `tests/api_surface.rs`; add `tests/options.rs` cases `creation_mode_is_applied_to_new_files` (`0o600` → `metadata.permissions().mode() & 0o777 == 0o600` under the current umask), `default_creation_mode_is_unchanged` (`0o666 & !umask`), `creation_mode_leaves_existing_files_untouched`, `read_only_open_never_creates_a_file` (asserts `Error::Io(NotFound)` and no file), and `copy_file_preserves_source_mode_over_options_mode`; update `api-contract.md` §3 text ("Phase 41, T356" → implemented), `contracts/engine-feature-map.md` `Open` row, `docs/getting-started.md`, and `README.md` option list.
- [X] T357 [CD-9] Close the parity-coverage gaps (PCA-003/PCA-004/PCA-005) in `tests/transaction.rs`: `bucket_get_returns_none_for_nested_bucket_key` (create `widgets`, nested `foo` with a record inside; assert `get(b"foo") == None` in the writable transaction, after commit in a read transaction, after reopen, and with `Options::page_size(1024)` plus enough records to spill the child so it is not inline) and `read_only_commit_returns_tx_not_writable` (`db.begin()` → `commit()` is `Err(Error::TxNotWritable)`; a following `view` still reads committed data). Re-cite `parity-matrix.md` rows 4 and 251 to the new tests and drop the `coverage repair pending` markers; rows 30, 38, 39, 84, 121, and 194 already cite the assertion-class tests from the spec repair — verify each cited test asserts the Go error kind and note it in the row text. No production code change is expected; if a test fails, fix the root cause in the engine under the Phase 38 rules.
- [X] T358 [CD-8] Make the reference surface ledger a gate (FR-065, PCA-002/PCA-006): add `tests/reference_surface.rs` that parses `contracts/reference-symbols.md` (every row `Provided`/`Excluded`, 241 rows, header names the pinned revision), asserts every `Excluded` symbol's Go name appears in `api-contract.md` §10 and every `Provided` symbol's Rust form (backticked identifier) appears in `api-contract.md` §9 or §§1–8, asserts `Excluded` receivers never appear as public methods (`Tx::write_flag`, `Bucket::move_bucket`, `Bucket::root`, `Bucket::fill_percent`, `Options::open_file`, `Options::logger`, `DB::info`, `DB::logger`, `DB::strict_mode`, `DB::string`, `DB::go_string`, `Tx::check`, `Tx::page`, `Tx::inspect`, `Tx::copy`, `Compact`) via the existing `assert_external_compile_fails` helper, and runs `scripts/build-reference-symbol-ledger.py --check --oracle $BBOLT_ROOT` when `BBOLT_ROOT` is set (skipping the live check otherwise, never failing open); add the `--check` step to the `lint` CI job with the Go oracle checked out at `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`, pin it in `tests/verification_contract.rs::ci_workflow_is_single_per_step_pipeline`, add the gate to `docs/verification.md`, and replace the hand-maintained token loop in `tests/api_surface.rs::excluded_surface_is_unreachable_from_external_crates` with a ledger-driven check (coordinate the shared file with T356: T356 lands first). [SUPERSEDED by T369/T376 (Phases 42–43): all 241 library symbols are Provided / 0 Excluded; the excluded-receiver probes no longer include these now-provided methods.]
- [X] T359 [CD-9] Propagate the spec repair into evidence: regenerate `verify/evidence/conversion-ledger.json` through `FUZZ_SEED=20261208 scripts/run-integrated-verification.sh` → `build-verification-report.py` → `validate-verification.py --strict --require-fuzz` after T356–T358 land; add FR-064/FR-065/SC-034/SC-035 rows to `verify/evidence/requirements-traceability.json` and extend `scripts/validate-verification.py`/`tests/verification_contract.rs` if the schema requires them; re-certify `checklists/requirements.md`, `checklists/api.md`, and `checklists/foundation-quality.md` items touched by FR-058/FR-064/FR-065 with the new evidence.
- [X] T360 Close Phase 41: tick the six closure gates in `spec.md` "Public-Surface Compatibility Audit Findings (2026-12-17)", set its remediation status to closed, update `quickstart.md` scenarios 41–43 with results, add a `CHANGELOG.md` `[Unreleased]` entry for `Options::mode`, and run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`, `scripts/check-doc-comments.sh`, `scripts/check-allowlist.sh`, `scripts/check-panic-allowlist.sh`, and `cargo machete`.

### Phase 41 Dependencies & Execution Order

- **Ledger gate first**: T358 is the longest lane and owns `tests/api_surface.rs`; land its ledger-driven rewrite before T356 adds `mode` to the same file (or sequence T356's one-line `METHOD_NAMES`/signature edits after T358).
- **Behavior tests in parallel**: T357 touches only `tests/transaction.rs` and `parity-matrix.md` rows; it is independent of T356/T358.
- **Evidence last**: T359 depends on T356–T358 and must run on a clean committed tree (CER-005 rule).
- **Closure**: T360 depends on T359.
- Phase 40's `src/db.rs` doc comments are complete; T356 keeps every new item documented per FR-063.

### Phase 41 Parallel Execution Example

```text
Lane Gate:     T358
Lane Options:  T356 (after T358 touches api_surface.rs) 
Lane Coverage: T357
Then:          T359 → T360
```

**Independent test criteria**: T356 by `cargo nextest run --test options --test api_surface` on a umask-controlled temp dir; T357 by `cargo nextest run --test transaction` with the two new tests red-first against a temporarily reverted assertion; T358 by `cargo nextest run --test reference_surface` plus a negative fixture (a symbol removed from §10 fails) and the live `--check` when the oracle is present; T359 by `validate-verification.py --strict --require-fuzz`; T360 by the full gate.

**MVP scope**: T356–T358 deliver the three decisions; T359–T360 are the required evidence and closure steps.

## Phase 42: Reference Feature Implementation (2026-12-17, PCA-007, CD-10/CD-11, FR-066)

**Purpose**: execute `plan.md` "Public-Surface Compatibility Repair and Reference Feature Architecture": implement the 30 reference symbols the port lacked (CD-10) with the pinned oracle's semantics and Go-port tests—per-bucket fill percent, `Info` and `DB` presentation, `Bucket::root` and the `Bucket::move_bucket` receiver form, `BucketStructure` inspection, `PageInfo` with `Error::FreePagesNotLoaded`, the consistency check with strict mode (`Error::CheckFailed`), the deprecated `Tx::copy` alias, and `boltdb::compact`. Principle conflicts resolve to the foundation principle with a recorded deviation (CD-11). The file format is unchanged; the crate version stays `0.0.1`; no new crate dependencies.

**Tests**: REQUIRED and red-first per task: each Go-port test is written from the pinned Go test body and fails before the feature exists. Parity rows 45, 110, 134, 191, 192, 245, 246, and 248 become in-scope and cite these tests at T369.

- [X] T361 [CD-10] FR-066a per-bucket fill percent: make `DEFAULT_FILL_PERCENT`/`MIN_FILL_PERCENT`/`MAX_FILL_PERCENT` `f64` in `src/common/types.rs`; add `fill_percent: f64` (default `0.5`) to `RawBucket` (`src/tx.rs:43`) and `Bucket::fill_percent() -> f64` / `Bucket::set_fill_percent(&self, value: f64)` (sets the path's transaction state; rustdoc records CT-6: handles of one bucket in one transaction share the value, unlike Go's per-handle field); replace `DEFAULT_FILL_PERCENT` at `src/tx.rs:1191`, `:1547`, `:1587`, `:1594` with the path's value; convert `split_node_id`/`branch_capacity` (`src/node.rs:436-438`, `:986-989`) and the rebalance threshold (`src/node.rs:858-905`) to `f64` math that matches Go exactly: split `int(page_size × fill)`, rebalance `int(page_size × fill / 2)`, clamp `[0.1, 1.0]` at use; newly created or opened buckets start at `0.5` (no inheritance). Tests in `tests/transaction.rs`: `fill_percent_defaults_and_clamps_like_the_reference`, `fill_percent_changes_page_count_like_go` (page size 1024, ~600 records; `1.0` versus `0.5` page counts compared with a Go twin through `tests/go/bin/interop stats`), `fill_percent_does_not_inherit_to_new_buckets`; `src/formal_pin.rs` and the Kani/Verus mirrors keep using the constant. Update `tests/api_surface.rs`, `api-contract.md` §5, `contracts/file-format.md` (threshold constants become per-bucket parameters), rustdoc per FR-063.
- [X] T362 [CD-10] FR-066b/FR-066h `Info` and presentation: add `pub struct Info { pub page_size: usize, pub mapped_bytes: usize }` and `DB::info()` in `src/db.rs` (CD-11: mapping length instead of the Go mmap base address); implement `core::fmt::Display` and `Debug` for `DB` as `DB<"<path>">` (`Display` mirrors reference `DB.String()`; `Debug` is a documented Rust-specific adaptation with the same text, since the reference `DB.GoString()` returns `bolt.DB{path:"<path>"}`); add `#[deprecated(since = "0.0.1", note = "use `Tx::write_to` instead")] pub fn copy<W: std::io::Write>(&self, w: W) -> crate::Result<()>` delegating to `write_to`. Tests in `tests/api_contract.rs`: `info_reports_page_size_and_mapping_length`, `db_display_matches_reference_string`, `copy_alias_writes_identical_bytes` (`#[allow(deprecated)]`); export `Info` from `src/lib.rs`; `api-contract.md` §1/§3/§4.
- [X] T363 [CD-10] FR-066c root and receiver move: add `Bucket::root() -> u64` (0 for inline buckets) and `Bucket::move_bucket(&self, key: &[u8], dst: &Bucket<'tx>) -> crate::Result<()>` implementing the Go precedence from `bucket.go:336-360`: `TxClosed` when either transaction is closed, `TxNotWritable` when either is read-only, `DifferentDB` when the database paths or transactions differ, then the FR-035 rules (`SameBuckets`, `BucketNotFound`, `BucketExists`, `IncompatibleValue`) with no change on error; both forms share one internal path so `Tx::move_bucket` stays the single implementation. Tests in `tests/transaction.rs`: `bucket_root_is_zero_for_inline_and_pgid_for_spilled`, `bucket_move_bucket_matches_reference_error_precedence` (ports `TestBucket_MoveBucket_DiffDB`, `_DiffTx`, and the receiver cases of `movebucket_test.go`); `api-contract.md` §5; `tests/api_surface.rs` signature inventory.
- [X] T364 [CD-10] FR-066d inspection: add `pub struct BucketStructure { pub name: String, pub key_n: i64, pub children: Vec<BucketStructure> }` (rustdoc per FR-063), `Tx::inspect()` (root named `root`) and `Bucket::inspect()` walking the cursor (`bucket.go:406-430`): `key_n` counts only non-bucket entries; nested buckets recurse in key order; inline and spilled buckets both work. Test `inspect_matches_reference_structure` in `tests/transaction.rs` (port of `TestBucket_Inspect`: nested buckets, an empty child, a spilled child with `page_size(1024)`, root naming); export from `src/lib.rs`; `api-contract.md` §4/§5.
- [X] T365 [CD-10] FR-066e page information: add `pub struct PageInfo { pub id: u64, pub type: String, pub count: usize, pub overflow_count: u32 }` and `Tx::page(&self, id: u64) -> crate::Result<Option<PageInfo>>` per `tx.go:623-650`: `TxClosed` when closed, `None` when `id >= meta.pgid()`, `Error::FreePagesNotLoaded` when `RawDB::freelist` is `None` (read-only open without `pre_load_freelist`), otherwise `type` = `"free"` for freed pages else the page-type name (`meta`, `leaf`, `branch`, `freelist`); add `Error::FreePagesNotLoaded` (`"free pages are not pre-loaded"`) and update `tests/error_contract.rs:52` (remove it from the removed-variant list, add its Display case). Tests `page_info_classifies_meta_leaf_branch_freelist_and_free_pages`, `page_returns_none_beyond_high_water_mark`, `page_requires_loaded_freelist_in_read_only_without_preload`, `page_on_closed_tx_is_tx_closed` in `tests/transaction.rs`/`tests/options.rs` (port of `TestMethodPage` and the page-typing assertions of `TestOpen_Check`); export from `src/lib.rs`; `api-contract.md` §4/§8.
- [X] T366 [CD-10] FR-066f consistency check: add `pub struct CheckError { pub page_id: Option<u64>, pub message: String }` (`Display` = message), `pub struct CheckOptions { pub page_id: Option<u64>, pub key_to_string: fn(&[u8]) -> String, pub value_to_string: fn(&[u8]) -> String }` with `Default` = `hex_kv_stringer()` (CD-11: function pointers, no public trait), and `Tx::check(&self, options: CheckOptions) -> Vec<CheckError>` implementing `tx_check.go`: load the freelist when needed; report double-freed pages (`page %d: already freed`), track reachability from meta 0/1 and the freelist page span, recurse buckets (`Bucket::root`/inline) and, with `page_id`, the page subtree; report `page %d: unreachable unreferenced page` below the high-water mark; verify per-page key order with the reference messages (`verifyKeyOrder`); the check reads through one page view: materialized arena nodes for a writable transaction's staged pages, otherwise the transaction's mapping snapshot. Tests in `tests/transaction.rs`/`tests/interop.rs`: `check_reports_no_errors_on_every_rust_produced_file` (every fixture under `tests/data` and `tests/fixtures`, plus freshly written multi-level trees), `check_detects_misplaced_page_and_corrupted_leaf_with_go_messages` (ports `TestTx_RecursivelyCheckPages_MisplacedPage`, `_CorruptedLeaf`, and the `tx_check_test.go` corruption cases; messages compared with the Go `check` output on the same files), `check_with_page_id_limits_to_subtree`, `check_custom_stringers_render_keys`; export from `src/lib.rs`; `api-contract.md` §4.
- [X] T367 [CD-10] FR-066g strict mode: add `strict_mode: AtomicBool` to `RawDB`, `DB::strict_mode() -> bool` and `DB::set_strict_mode(&self, enabled: bool)`, and `Error::CheckFailed(String)` (`"check fail: {0}"`, newline-joined messages); in `commit_write` (`src/tx.rs:1633`) run `check` after the data write and before the meta write when strict mode is on and the database is writable; on a non-empty result return `CheckFailed`, do not publish the metadata/freelist generation, roll back transaction state, and leave the prior committed state readable (CD-11: error instead of the Go panic; `tx.go:251-262`); read-only databases are unaffected. Tests in `tests/transaction.rs`: `strict_mode_commit_returns_check_failed_and_preserves_prior_state` (test-only staged-corruption hook under `cfg(any(test, debug_assertions))`, following `set_io_failure_for_test`), `strict_mode_is_inert_on_clean_commits`, `strict_mode_is_inert_for_read_only_databases`; `tests/error_contract.rs` adds `CheckFailed`; `api-contract.md` §3/§8.
- [X] T368 [CD-10] FR-066i compaction: add `pub fn compact(dst: &DB, src: &DB, tx_max_size: u64) -> crate::Result<()>` in `src/db.rs` (exported at the crate root) per `compact.go`: walk `src` in one read transaction in `for_each`/`for_each_bucket` order (buckets first, then records, recursively), create every bucket in `dst` with its sequence and `fill_percent = 1.0`, `put` every record, commit and begin a new `dst` transaction when `size + len(k) + len(v) > tx_max_size` with `tx_max_size != 0`, commit at the end, roll back the open `dst` transaction on the first error (`BucketExists` when `dst` already has a bucket, like the reference). Tests in `tests/transaction.rs`/`tests/interop.rs`: `compact_output_is_logically_equal_and_go_readable` (differential dump through `tests/go/bin/interop`, then Go `check`), `compact_reclaims_space_after_churn`, `compact_honors_tx_max_size_with_multiple_commits`, `compact_into_non_empty_destination_fails_like_reference`, `compact_preserves_sequences_and_nested_buckets`; `api-contract.md` §3; `docs/getting-started.md` example.
- [X] T369 [CD-10] Surface, parity, and evidence propagation: remove the `(Phase 42 T3xx)` markers from `scripts/build-reference-symbol-ledger.py` and regenerate `contracts/reference-symbols.md` (`--check` byte-identical; 209 provided / 32 excluded); `tests/reference_surface.rs` treats every `Provided` row as required; update `tests/api_surface.rs` (`EXPORTED_NAMES` += `BucketStructure`, `CheckError`, `CheckOptions`, `Info`, `PageInfo`; `METHOD_NAMES` += `check`, `compact`, `copy`, `fill_percent`, `hex_kv_stringer`, `info`, `inspect`, `page`, `root`, `set_fill_percent`, `set_strict_mode`, `strict_mode`; `EXCLUDED_MEMBERS` and the compile-failure probes shrink to `logger`, `open_file`, `write_flag`); flip `parity-matrix.md` rows 45, 110, 134, 191, 192, 245, 246, and 248 to `Existing` citing the new tests and update SC-016's counts (238 in-scope / 44 excluded); set `contracts/engine-feature-map.md` rows to ✅ with evidence; add `docs/arch.md` "Diagnostics, strict mode, and compaction" and update `docs/getting-started.md`, `README.md`, `contracts/file-format.md`; regenerate `verify/evidence/*` through `FUZZ_SEED=20261208 scripts/run-integrated-verification.sh` → `build-verification-report.py` → `validate-verification.py --strict --require-fuzz` on a clean committed tree; add FR-066/SC-036 rows to `verify/evidence/requirements-traceability.json`; re-certify the touched checklist items.
- [X] T370 Close Phase 42: tick closure gate 7 in `spec.md`, set the 2026-12-17 remediation status to closed, record results for `quickstart.md` scenarios 44–46, add `CHANGELOG.md` `[Unreleased]` entries for the ten features, and run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`, `scripts/check-doc-comments.sh`, `scripts/check-allowlist.sh`, `scripts/check-panic-allowlist.sh`, `scripts/check-performance-budget.sh`, and `cargo machete`.

### Phase 42 Dependencies & Execution Order

- **Engine first**: T361 changes the split/rebalance threshold parameter type; every later feature test depends on a stable engine.
- **Single owner on `src/tx.rs`/`src/bucket.rs`**: T363 → T364 → T365 → T366 → T367 → T368 run in order (T366 defines the page view T367 reuses; T368 uses T361's fill percent and T364's inspection walk).
- **Parallel lane**: T362 (`src/db.rs`, `src/lib.rs` exports of `Info`) can run alongside T363–T365; coordinate `src/lib.rs` export lines by owner.
- **Evidence last**: T369 depends on T361–T368 and must run on a clean committed tree (CER-005 rule); T370 depends on T369.
- Phase 41's T356 also edits `src/db.rs` (`Options::mode`); land Phase 41 T356 before T362 or sequence the two edits by owner.

### Phase 42 Parallel Execution Example

```text
Lane Engine:   T361
Lane Tx:       T363 → T364 → T365 → T366 → T367 → T368
Lane DB:       T362 (after T361)
Then:          T369 → T370
```

**Independent test criteria**: each task's tests are red before the feature and green after; T366/T367 additionally prove Go-equal messages against the oracle on the same corrupted files; T368 proves Go readability and logical equality of the compacted file; T369 proves the ledger, surface inventory, parity rows, feature map, and evidence agree; T370 runs the full gate.

**MVP scope**: T361–T368 deliver the ten features; T369–T370 are the required surface/evidence and closure steps.

## Phase 43: Remaining Reference Surface — Logging, Write Flag, Open Hook (2026-12-18, CD-12/CD-13, FR-067/SC-037)

**Purpose**: execute `plan.md` "Remaining Reference Surface Architecture: Logger, WriteFlag, OpenFile": implement the 32 reference symbols CD-10 left out (owner instruction 2026-12-18: the complete v1.4.0 library surface is provided in this spec; nothing is deferred) with the pinned oracle's semantics and Go-oracle evidence—`Logger`/`DefaultLogger` with `Options::logger`/`DB::logger`, reference-equal engine diagnostics, `Tx::write_flag`, and `Options::open_file`—so the ledger reaches 241 provided / 0 excluded and only non-library packages stay out of scope. Rust follows the repo conventions (`Result<T, Error>`, `#[cfg(test)]`/`tests/` layout, rustdoc per FR-063, no new crate dependencies); `Logger` and `OpenFileHook` are the recorded FR-034 `dyn` exception (CD-13).

**Tests**: REQUIRED and red-first per task: every test is written from the pinned Go behavior and fails before the feature exists. Evidence comes from the Go oracle's new `log` mode (T375) because no Go test exercises these symbols (SC-016's 238/44 counts are unchanged).

- [X] T371 [CD-12] FR-067a/FR-067b logger surface: add `src/logger.rs` with `pub trait Logger: Send + Sync` (`debug`, `error`, `info`, `warning`, `fatal`, `panic` required and taking `std::fmt::Arguments<'_>`; `debugf`, `errorf`, `infof`, `warningf`, `fatalf`, `panicf` defaulted aliases; `is_discard(&self) -> bool` default `false`), the crate-private `DiscardLogger`, and `pub struct DefaultLogger` (`new()` → stderr, `with_writer(Box<dyn Write + Send>)`, `enable_timestamps(&self)` / `enable_debug(&self)` through `AtomicBool`, lines `LEVEL: message\n` with `DEBUG`/`INFO`/`WARN`/`ERROR`/`FATAL` headers, `YYYY/MM/DD HH:MM:SS ` prefix in UTC when enabled (CD-13), debug lines gated, `fatal`/`fatalf` writing then `std::process::exit(1)`, `panic`/`panicf` writing then `panic!("{message}")`; write errors are ignored like the reference's `_ = l.Output(...)`); add `logger: Option<Arc<dyn Logger>>` to `Options` (`Options::logger(Arc<dyn Logger>)`; manual `Debug` for `Options` printing the logger as set/unset) and `RawDB`, `DB::logger() -> Arc<dyn Logger>` returning the discard logger when unset; add the crate-private dispatch helper `emit(logger: &Arc<dyn Logger>, level: Level, args: fmt::Arguments<'_>)` (CD-14: an installed logger with `!is_discard()` receives the line and nothing reaches the facade; otherwise `log::log!(target: "boltdb", level, "{args}")`, which is silent until the application installs a backend — no adapter type, no backend dependency); export `Logger` and `DefaultLogger` from `src/lib.rs`; add `RecordingLogger` (`Arc<Mutex<Vec<String>>>` lines) to `src/testing.rs`. Tests in `tests/logger.rs`: `default_open_emits_no_output_and_discards` (default `DB::logger().is_discard()`; a put/commit sequence writes nothing to a captured stderr via a subprocess probe), `installed_logger_receives_open_begin_commit_lines`, `default_logger_header_and_debug_gating` (`INFO: x`, `DEBUG:` only after `enable_debug`), `default_logger_timestamp_shape_is_utc` (`YYYY/MM/DD HH:MM:SS INFO: x`, compared with a stamp computed from `SystemTime`), `default_logger_fatal_exits_with_status_one` (subprocess probe with the existing env-guarded pattern), `default_logger_panic_payload_is_the_message`, `logger_is_send_and_sync` (static assertion), `tests/log_facade.rs` (own process; once-installed capturing `log::Log`, explicit `log::set_max_level`, serial tests): `facade_receives_engine_lines_at_target_boltdb` (Debug/Info/Warn/Error with the reference text), `facade_is_silent_without_a_backend`, `installed_logger_suppresses_facade_output`; `installing_a_logger_changes_no_durable_byte` (same operation with and without a logger yields byte-equal files); add exactly one audited entry for `DefaultLogger::panic` to `scripts/check-panic-allowlist.sh` and rustdoc `# Process exit`/`# Panics` sections on `fatal`/`fatalf`/`panic`/`panicf`; `api-contract.md` §1/§3/§9.
- [X] T372 [CD-12] FR-067c engine diagnostics: add `go_quote_bytes(&[u8]) -> String` (Go `%q` for `[]byte`: double quotes, `\"`, `\\`, `\n`/`\r`/`\t`, `\x..` for other non-printable bytes, printable UTF-8 kept) to `src/common/types.rs` and `go_os()`/`go_arch()` (`std::env::consts` → Go names: `macos` → `darwin`, `x86_64` → `amd64`, `aarch64` → `arm64`, `x86` → `386`) to `src/os.rs`; store the logger on `RawDB` and emit every reference log site at the equivalent point with the reference level and text: `db.go` Open start/success/failure and each open step (`failed to open db file`, `failed to lock db file`, `failed to get db file's stats`, `failed to initialize db file`, `failed to get page size`, `failed to map db file`, `starting readwrite transaction failed`), `mmap` (`getting file size failed`, `getting map size failed`, `mmap failed`, `both meta pages are invalid`), `munlock`/`mlock` failures, `writeAt`/`fdatasync` failures, `Begin` debug/success/failure, `Sync` debug/success/failure, `grow` (`getting file size failed`, `truncating file failed`, `syncing file failed`); `tx.go` `Commit` (`Committing transaction %d`, each step failure: `spilling data onto dirty pages failed`, `committing freelist failed`, `growing db size failed`, `writing data failed`, `writeMeta failed`, success), `allocate`, `write` (`writeAt failed, offset: %d`), `writeMeta`; `bucket.go` `CreateBucket`/`CreateBucketIfNotExists`/`DeleteBucket`/`MoveBucket`/`Put`/`Delete` debug/success/failure with `%q` keys and the four `MoveBucket` error lines; guard debug sites with `!logger.is_discard()`; replace the `log::debug!` facade call at `src/db.rs:1328` with the logger (the `log` dependency stays as the default channel: every site calls T371's dispatch helper, so `cargo machete` reports no unused dependency); add the internal Go-format stringers `file_mode_string(u32)` (`-rw-rw-rw-` for `0o666`) and `options_go_string(&Options)` (`{Timeout: 0s, NoGrowSync: false, …}` with `OpenFile:`/`Logger:` as `0x0`/`0x1`) for the Open info line, leaving public `Debug`/`Display` unchanged; rustdoc records the CD-13 deviations (munmap failure unobservable through `memmap2`'s infallible drop; UTC timestamps). Tests in `tests/logger.rs`: `go_quote_bytes_matches_go_percent_q` (`foo`, `a"b`, `a\\b`, `\n`, `0x00 0xff`, `héllo`, empty), `go_os_and_go_arch_use_go_names`, `engine_error_sites_log_reference_text` (recording logger captures `failed to open db file (%s): %v` for a missing parent directory, `failed to lock db file (%s), readonly: %t, error: %v` for a locked file, `Creating bucket %q failed: %v` for `BucketExists`, `Putting key %q failed: %v` for `KeyRequired`, `Committing transaction failed: %v` for a read-only commit), `discard_logger_skips_debug_formatting` (a `Probe` logger whose `is_discard()` is true and whose `debug` panics if called proves the guard). `scripts/check-panic-allowlist.sh` needs no new entry (no engine panic).
- [X] T373 [CD-12] FR-067d write flag: add `write_flag: i32` to the transaction state with `Tx::write_flag() -> i32` and `Tx::set_write_flag(&self, flag: i32)`; in `Tx::write_to` (`src/tx.rs:2165`) keep the pinned-snapshot path when the flag is 0; otherwise open `db.path()` read-only with Unix `custom_flags(flag)` through `Options::open_file` when set (`O_RDONLY | flag`, mode 0) or `OpenOptions` otherwise, synthesize the two meta pages from the transaction's meta exactly as today, and stream the data pages from the descriptor with a `#[repr(align(65536))]` page-aligned staging buffer sized to the page size (the alignment `O_DIRECT` requires); non-Unix hosts accept and ignore non-zero bits (documented); `Tx::copy_file` uses the same path. Tests in `tests/transaction.rs`: `write_flag_zero_keeps_snapshot_bytes` (byte-equal to the pre-change output on a multi-level tree and after a later concurrent commit), `write_flag_nonzero_reopens_path_with_custom_flags` (Unix: a recording `open_file` hook observes `O_RDONLY | O_CLOEXEC`-style harmless bit and mode 0; the output opens in the Go oracle `check`), `write_flag_nonzero_streams_live_data_pages` (the copy is a valid database with the transaction's meta), `write_flag_is_per_transaction` (a new transaction starts at 0), `write_flag_platform_parity` (non-Unix ignores unknown bits); rustdoc per FR-063; `api-contract.md` §4/§9.
- [X] T374 [CD-12] FR-067e open hook: add `pub type OpenFileHook = Arc<dyn Fn(&Path, i32, u32) -> std::io::Result<std::fs::File> + Send + Sync>`, `Options::open_file(OpenFileHook)`, and `pub mod open_flags { O_RDONLY = 0, O_RDWR = 2, O_CREAT = <reference syscall value per host via cfg> }` exported from the crate root; in `RawDB::new` (`src/db.rs:463-471`) call the hook once with `O_RDWR | O_CREAT` (writable) or `O_RDONLY` (read-only) and `options.mode`, keep `OpenOptions` when unset, and keep `lock_with_timeout` on the returned file; the T373 re-open goes through the hook with `O_RDONLY | flag`, mode 0. Tests in `tests/options.rs`: `open_file_hook_receives_reference_flags_and_mode` (writable: `O_RDWR | O_CREAT`, mode `0o600`; read-only: `O_RDONLY`), `open_file_hook_injects_open_failure` (`io::Error::from(ErrorKind::PermissionDenied)` → `Error::Io` without touching the filesystem), `open_file_hook_wraps_file_to_observe_sync` (counts `sync_all` through a wrapper that forwards to the real file), `open_file_default_path_is_unchanged` (unset hook → byte-identical file and behavior), `open_file_hook_is_used_by_write_to_reopen`; rustdoc per FR-063; `api-contract.md` §1/§3/§9.
- [X] T375 [CD-12] FR-067f Go-oracle evidence: add a `log` mode to `tests/go/interop/main.go` that runs the standard script (Open with `DefaultLogger`, `Begin(true)`, `CreateBucket("widgets")`, `Put("foo", ...)`, `Delete("foo")`, `Commit`, `Sync`, `Close`; timestamps off) and two failure scripts (open a path under a missing directory; open a path locked by the harness) and prints each line prefixed with `LOG `; build it through `tests/interop.rs::interop_bin`. Tests in `tests/logger.rs`: `engine_log_lines_are_go_equal_for_the_standard_script`, `open_failure_log_lines_are_go_equal` (both normalize only the database path, the `OpenFile:`/`Logger:` pointer fields, and the OS-error wrapper — Go `open <path>: ` prefix and Rust ` (os error N)` suffix — so every other byte must match); value: independent oracle for level and text; no claim: timestamp locality and munmap failure (not observable).
- [X] T376 [CD-12] Surface, ledger, docs, and evidence propagation: reclassify the 32 rows in `scripts/build-reference-symbol-ledger.py` from `Excluded` to `Provided` with the FR-067 forms and regenerate `contracts/reference-symbols.md` (`--check` byte-identical; 241 provided / 0 excluded); update `tests/reference_surface.rs` (`EXPECTED_PROVIDED = 241`, `EXPECTED_EXCLUDED = 0`; the §10 rule becomes "§10 names no ledger symbol"; replace the `Tx.WriteFlag` §10 negative probe with an injected `Excluded` row; `excluded_receivers_are_unreachable_from_external_crates` drops the `write_flag`/`open_file`/`logger` method probes and the `boltdb::Logger` import probe, keeping `boltdb::Page`/`Surgery`/`Repair`/`Command`; add required-surface probes for `Tx::write_flag`, `Options::open_file`, `Options::logger`, `DB::logger`, `boltdb::Logger`); update `tests/api_surface.rs` (`EXPORTED_NAMES` += `Logger`, `DefaultLogger`, `OpenFileHook`, `open_flags`; `METHOD_NAMES` += `logger`, `open_file`, `write_flag`, `set_write_flag`, `enable_timestamps`, `enable_debug`, `is_discard`; the excluded-member list becomes empty); update `api-contract.md` §10 (no library symbol), `parity-matrix.md` header note (no Go test covers the 32 symbols; evidence is the oracle `log` mode), `contracts/engine-feature-map.md` (Logger/OpenFile/WriteFlag rows ✅ with evidence), `docs/arch.md` "Logging and file-opening hooks", `docs/getting-started.md` (with the `env_logger::init()` / `tracing_log::LogTracer::init()` setup example), `README.md` boundary paragraph, `quickstart.md` scenarios 47–48, `CHANGELOG.md` `[Unreleased]`; add a put-path performance-budget row with the discard logger to `scripts/check-performance-budget.sh`; regenerate `verify/evidence/*` through `FUZZ_SEED=20261208 scripts/run-integrated-verification.sh` → `build-verification-report.py` → `validate-verification.py --strict --require-fuzz` on a clean committed tree; add FR-067/SC-037 rows to `verify/evidence/requirements-traceability.json`; re-certify the touched checklist items.
- [X] T377 Close Phase 43: tick closure gate 8 in `spec.md`, set the 2026-12-18 remediation status to closed, record results for `quickstart.md` scenarios 47–48, and run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`, `scripts/check-doc-comments.sh`, `scripts/check-allowlist.sh`, `scripts/check-panic-allowlist.sh`, `scripts/check-performance-budget.sh`, `python3 scripts/build-reference-symbol-ledger.py --check --bbolt-dir <bbolt>`, and `cargo machete`.

### Phase 43 Dependencies & Execution Order

- **Logger surface first**: T371 defines the trait, `DefaultLogger`, `Options::logger`, and `DB::logger`; T372 (diagnostics) and T373/T374 (hooks that log through the database) depend on it.
- **Single owner on `src/tx.rs`**: T372 (commit/allocate/write sites) lands before T373 (`write_to`); T374's `RawDB::new` change shares `src/db.rs` with T372's open sites — sequence T371 → T372 → T374 or coordinate `src/db.rs` by owner.
- **Oracle evidence after the engine**: T375 depends on T371–T374 (it compares their lines) and extends `tests/go/interop/main.go`, which no other task touches.
- **Evidence last**: T376 depends on T371–T375 and must run on a clean committed tree (CER-005 rule); T377 depends on T376.

### Phase 43 Parallel Execution Example

```text
Lane Logger:   T371
Lane Engine:   T372 (after T371) → T373 → T374
Then:          T375 → T376 → T377
```

**Independent test criteria**: each task's tests are red before the feature and green after; T372 proves Go-equal message text for the standard script and the failure sites through the oracle `log` mode; T373 proves flag 0 is byte-identical and a non-zero flag re-opens through the hook; T374 proves the hook receives the reference flags/mode and the default path is unchanged; T376 proves the ledger (241/0), surface inventory, feature map, docs, and evidence agree; T377 runs the full gate.

**MVP scope**: T371–T374 deliver the four features; T375–T377 are the required oracle evidence, surface/evidence propagation, and closure steps.

## Phase 44: Parity Matrix Completion — CLI Example, Surgery Feature, Fault Injection (2026-12-18, CD-15, FR-068/SC-038)

**Purpose**: execute `plan.md` "Parity Completion Architecture": map every one of the 282 reference entry points to a Rust port so `parity-matrix.md` has zero `Excluded` rows — the `cmd/bbolt` commands as `examples/bbolt.rs` with oracle-compared `tests/cli_parity.rs`, `internal/surgeon` as the opt-in `surgery` feature with `tests/surgery.rs`, the `gofail` failpoints as `tests/failpoint.rs` through the debug fault hooks, the dmflakey/robustness rigs as `tests/powerfailure.rs` through `open_file` fault injection, and the two internal helper tests as unit tests. The crate stays a library (no shipped binary); raw page access exists only under `surgery`. Rust follows the repo conventions (`Result<T, Error>`, rustdoc per FR-063, checked byte decoding in `src/surgery.rs` with no `unsafe` page casts/allowlist entries, no new crate dependencies).

**Tests**: REQUIRED and red-first per task: each port is written from the pinned Go test body and fails before the port exists. Evidence comes from the Go oracle (`cmd/bbolt` built from the pinned revision; `check` on every produced file).

- [X] T378 [CD-15] FR-068a CLI example: add `examples/bbolt.rs` (std `env::args` parsing, no dependency) implementing the reference `cmd/bbolt` subcommands over the public library — `info`, `stats`, `dump`, `page`, `page-item`, `buckets`, `keys`, `get`, `pages`, `bench` (bounded iterations by default), `compact`, `check` (exit 1 with the reference error output on a corrupt file), `inspect` (the `BucketStructure` tree as JSON like `command_inspect.go`), `version`, and the `surgery` group (`freelist abandon|rebuild`, `meta validate|update`, `revert-meta`, `copy-page`, `clear-page`) guarded by `#[cfg(feature = "surgery")]` with reference usage text and required-flag errors; mark `required-features = ["surgery"]` only if the surgery subcommands cannot be feature-gated inside the file. Tests in `tests/cli_parity.rs` (builds the example with `cargo build --example bbolt --features surgery`, builds the Go CLI with `go build ./cmd/bbolt` from `BBOLT_ROOT`, and normalizes paths): `info_command_run`, `stats_command_run_empty_database`, `stats_command_run`, `dump_command_run`, `page_command_run`, `page_item_command_run`, `buckets_command_run`, `keys_command_run`, `get_command_run`, `pages_command_run`, `bench_command_run`, `compact_command_run` (compacted output Go-`check` clean), `check_command_run` (clean and corrupt inputs), `inspect_command_run`, `commands_run_no_args`, `surgery_required_flags` — each comparing stdout/stderr and the exit code with the Go CLI on `tests/data` fixtures; rustdoc per FR-063; `api-contract.md` §12.
- [X] T379 [CD-15] FR-068b surgery feature: add `surgery = []` to `[features]` (off by default) and `src/surgery.rs` under `#[cfg(feature = "surgery")]` exporting `boltdb::surgery::{revert_meta_page(path), copy_page(path, src, target), clear_page(path, page, abandon_freelist), clear_page_elements(path, page, start, end, abandon_freelist), freelist_abandon(path), freelist_rebuild(path), meta_validate(path), meta_validate_reasons(path), meta_update(path, meta_page, updates)}` and `boltdb::surgery::xray::{find_paths_to_key(path, bucket_path, key) -> Result<Vec<Vec<u64>>>, find_paths_to_key_bucket(path, bucket_path) -> Result<Vec<Vec<u64>>>, dump_page(image, page_size, id) -> String}` following `internal/surgeon/surgeon.go`, `xray.go`, and `command_surgery*.go`; raw page reads/writes are confined to this module with checked byte decoding (no unsafe page casts or allowlist entries) and operate on files owned by the exclusive surgery workflow; `dump_page` reproduces `internal/common/page.go` `Page.dump` (the `TestPage_dump` table); the hashmap-freelist init test `hashmap_init_rejects_invalid_release` asserts `Error::Invalid` on the `TestFreelistHashmap_init_panics` input (bounded deviation, FR-015). Tests in `tests/surgery.rs` (`#![cfg(feature = "surgery")]`): `revert_meta_page`, `find_paths_to_key`, `find_paths_to_key_bucket`, `freelist_abandon`, `freelist_rebuild`, `meta_validate`, `meta_update`, `copy_page`, `clear_page`, `clear_page_elements_without_overflow`, `clear_page_elements_with_overflow`, `dump_page_matches_reference_table` — each produced file passes the Go `check`; rustdoc per FR-063; `api-contract.md` §1/§9.
- [X] T380 [CD-15] FR-068c failpoints: inventory the `cfg(any(test, debug_assertions))` hooks in `src/db.rs`/`src/tx.rs` (`set_io_failure_for_test`, mapping construction failure, resize, sync) and add the missing ones (`munmap` failure at close where `memmap2` allows observing it, `mlock` failure at open and remap, ENOSPC on data write); add `tests/failpoint.rs` porting `tests/failpoint/db_failpoint_test.go`: `map_fail` (`TestFailpoint_MapFail`: open returns `Error::Io`, no panic), `unmap_fail_db_close` (`_UnmapFail_DbClose`), `mlock_fail` (`_mLockFail`), `mlock_fail_when_remap` (`_mLockFail_When_remap`), `resize_file_fail` (`_ResizeFileFail`: commit fails, reopen recovers the prior generation), `lack_of_disk_space` (`_LackOfDiskSpace`: ENOSPC surfaces as `Error::Io`, the file stays Go-`check` clean), `issue72` (`TestIssue72`: the fault during the first commit leaves an openable database); every hook is reset after each test; rustdoc per FR-063.
- [X] T381 [CD-15] FR-068d power loss: add `tests/common/powerfailure.rs` with `FaultyFile` (an open-hook harness recording the flags/mode and `Schedule` metadata supplied to `Options::open_file` — Phase 43; because the public hook returns a concrete `std::fs::File`, deterministic drop-write/error-write/fsync faults are applied through the `cfg(any(test, debug_assertions))` hooks in child processes, a recorded bounded adaptation), `with_faulty_file(path, schedule, |db| …)`, and schedule families `drop_writes` and `error_writes`; add `tests/powerfailure.rs` porting `tests/dmflakey/dmflakey_test.go` and `tests/robustness/powerfailure_test.go`: `basic_reopens_after_faults` (`TestBasic`), `drop_writes_schedule_preserves_committed_state` (`TestDropWritesExt4`), `error_writes_schedule_preserves_committed_state` (`TestErrorWritesExt4`), `restart_from_power_failure_drop_writes` (`TestRestartFromPowerFailureExt4`), `restart_from_power_failure_error_writes` (`_XFS`) — each runs a bounded commit sequence under the schedule, then asserts the database reopens without the hook, is one of the committed generations (bucket/record snapshot compared), and passes `Tx::check`; the ext4/xfs pair maps to the two schedule families (recorded adaptation, no device-mapper); rustdoc per FR-063.
- [X] T382 [CD-15] Internal helper ports: `src/common/page.rs` unit test `page_dump_matches_reference_table` (the `TestPage_dump` expected hexdump table, through `surgery::xray::dump_page` under the feature) and `src/freelist.rs` unit test `hashmap_init_rejects_invalid_release` (the `TestFreelistHashmap_init_panics` input returns `Error::Invalid`; bounded deviation recorded in the parity row); no production change beyond T379.
- [X] T383 [CD-15] FR-068e parity contract and matrix closure: add `tests/parity_contract.rs` parsing `parity-matrix.md` (282 rows; no decision starting with `Excluded`; every mapping cites at least one existing Rust artifact in the `path:symbol` form accepted by `scripts/build-conversion-ledger.py`, where the symbol exists in the file; header counts `282 / 238 / 44 → 282 mapped / 0 excluded` agree); rewrite the 44 `Port planned — Phase 44` rows to `Existing` with the canonical `path:symbol` mappings delivered by T378–T382; update the header paragraph and decision summary (282 mapped / 0 excluded); regenerate `verify/evidence/conversion-ledger.json` with `scripts/build-conversion-ledger.py` (282 mapped rows) and `verify/evidence/requirements-traceability.json` with FR-068/SC-038 rows; update `api-contract.md` §10 (no excluded surface: library symbols by Phase 43, non-library packages by Phase 44) and §12 acceptance (`tests/cli_parity.rs`, `tests/surgery.rs`, `tests/failpoint.rs`, `tests/powerfailure.rs`, `tests/parity_contract.rs`); update `contracts/engine-feature-map.md` (CLI/surgery/failpoint/power-loss rows ✅ with evidence), `contracts/main-scope-gap-analysis.md`, `docs/arch.md` "CLI example, surgery feature, fault injection", `docs/getting-started.md`, `README.md` boundary paragraph, `quickstart.md` scenarios 49–50, `CHANGELOG.md`; add the `--features surgery` test run to the CI matrix entry in `tests/verification_contract.rs` (coordinate the shared CI workflow with its owner); regenerate `verify/evidence/*` through the integrated pipeline on a clean committed tree; re-certify the touched checklist items.
- [X] T384 Close Phase 44: tick closure gate 9 in `spec.md`, set the 2026-12-18 remediation status to closed for Phase 44, record results for `quickstart.md` scenarios 49–50, and run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo clippy --all-targets --features surgery -- -D warnings`, `cargo nextest run`, `cargo nextest run --features surgery`, `cargo test --doc`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --features surgery`, `scripts/check-doc-comments.sh`, `scripts/check-allowlist.sh`, `scripts/check-panic-allowlist.sh`, `scripts/check-performance-budget.sh`, `python3 scripts/build-conversion-ledger.py`, and `cargo machete`.

### Phase 44 Dependencies & Execution Order

- **Surgery before the CLI's surgery subcommands**: T379 defines `boltdb::surgery`; T378's `surgery` subcommands call it, so T379 lands first or T378 ships without the `surgery` group and a follow-up commit adds it (same task).
- **`open_file` before power loss**: T381 uses the Phase 43 hook (`T374`); Phase 43 must land first.
- **Hooks before failpoints**: T380 extends the debug fault hooks in `src/db.rs`/`src/tx.rs` (single owner; sequence after Phase 43's `T372` which edits the same files).
- **Contract last**: T383 depends on T378–T382 and must run on a clean committed tree (CER-005 rule); T384 depends on T383.

### Phase 44 Parallel Execution Example

```text
Lane Surgery:  T379
Lane CLI:      T378 (after T379)
Lane Faults:   T380 → T381 (after Phase 43 T374)
Then:          T382 → T383 → T384
```

**Independent test criteria**: each task's tests are red before the port and green after; T378 proves output equality with the Go CLI; T379 proves Go-`check`-clean results on every surgery product; T380/T381 prove the reference fault outcomes (error or recovery, never a panic, always a committed generation); T383 proves the matrix, ledger, docs, and evidence agree (282 mapped / 0 excluded); T384 runs the full gate with and without the `surgery` feature.

**MVP scope**: T378–T382 deliver the five port families; T383–T384 are the required contract/evidence and closure steps.

## Phase 45: Concurrency Hardening — Shared-Lock, Cursor, Close-Race, and Batch-Mix Tests (2026-12-20, CRF-001–CRF-009)

**Purpose**: close the concurrency test-coverage gaps found by the 2026-12-20 concurrency safety review (spec.md "Concurrency Safety Review Findings"). The engine is sound — no production-code change is expected. All tasks add integration tests that prove the already-implemented concurrency contract under scenarios the current suite does not reach: shared read-lock + writer rejection, multi-thread cursor traversal, close racing in-flight transactions, batch mixed with update/view, and a failed writer racing readers. INFO findings (CRF-006 through CRF-009) are recorded as documentation/boundary notes.

**Tests**: REQUIRED and red-first per task: each test fails (or does not exist) before the task and passes after. No engine source file is touched; all changes are in `tests/` and documentation.

- [X] T385 CRF-001 Shared read-lock + writer rejection: add `writer_open_rejected_while_shared_read_locks_held` to `tests/concurrency.rs` — create a database, open two read-only `DB::open` handles from separate threads (both must succeed under the shared `fs4` lock), then attempt a read-write `DB::open_with` with a short timeout (50 ms) from a third thread and assert `Error::Timeout`; drop both read-only handles and retry the writer open, asserting success; assert no corruption on reopen.
- [X] T386 CRF-002 Multi-thread cursor traversal: add `concurrent_cursors_iterate_consistent_snapshots` to `tests/concurrency.rs` — seed 256 records, spawn 16 threads each opening a read transaction and iterating a full `cursor()` sweep (`first` → `next`) plus a `seek`+`prev` reverse sweep, while one writer thread commits growth churn (adding 64 new keys); each reader must observe a consistent snapshot (either exactly the seed set or the seed set plus a prefix of new keys, never partial or missing seed records).
- [X] T387 CRF-003 Close-wait and idempotent-close tests: add `close_racing_in_flight_view_and_update` to `tests/concurrency.rs` — hold manual `begin()`/`begin_writable()` transactions while a clone calls `close()`; assert `close()` waits for active transactions (Constitution V / FR-039), subsequent `view`/`update` calls return `Error::DatabaseNotOpen`, no panic or deadlock occurs, and the file reopens cleanly; add `concurrent_close_from_multiple_clones` — two clones each calling `close()` from separate threads, assert idempotent success and lock release. (The actual in-flight `view`/`update`/`batch` race coverage is supplied by T392's `close_races_in_flight_view_update_batch`; T387 records the manual-transaction close-wait and idempotent-close coverage.)
- [X] T388 CRF-004 + CRF-005 Batch mixing and failed-writer racing readers: add `batch_mixes_with_concurrent_update_and_view` to `tests/batch.rs` — 4 threads call `db.batch()`, 4 threads call `db.update()`, 4 threads call `db.view()` concurrently; assert all 12 callers return Ok, every batch and update write persists, and every view sees a consistent snapshot; add `failed_writer_racing_readers_preserves_last_committed_state` to `tests/concurrency.rs` — one writer thread runs `db.update()` with a callback returning `Err` (rollback path), while 8 reader threads loop `view()`; assert readers always see the seed state (no partial write leaks) and the database reopens cleanly.
- [X] T389 CRF-006 through CRF-009 Documentation and boundary recording: update `docs/arch.md` lock-order section to explicitly note the structural divergence (plain `Mutex<()>` writer lock vs Go bbolt's `RWMutex`; readers coordinate via `meta_lock` + mapping snapshots + freelist pins, not a DB-wide read lock); update `parity-matrix.md` header note to record that Go reference tests contain no concurrency coverage and Rust's own concurrency suite substitutes as the oracle; no engine or test change.
- [X] T390 Close Phase 45: set the 2026-12-20 concurrency review remediation status to closed in `spec.md`, run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run --test concurrency --test batch`, `cargo nextest run`, and `cargo test --doc`; confirm the six new tests are green.

### Phase 45 Dependencies & Execution Order

- All test tasks (T385–T388) are independent of each other and may run in parallel ([P]); they touch disjoint test functions.
- T389 is independent (documentation only).
- T390 depends on T385–T389.

### Phase 45 Parallel Execution Example

```text
Lane A:  T385 [P]
Lane B:  T386 [P]
Lane C:  T387 [P]
Lane D:  T388 [P]
Lane E:  T389 [P]
Then:    T390
```

**Independent test criteria**: T385 proves shared/exclusive lock interplay; T386 proves cursor snapshot consistency under churn; T387 proves `close()` waits for active manual `begin()`/`begin_writable()` transactions and is idempotent across clones (the in-flight `view`/`update`/`batch` race is T392); T388 proves batch/update/view mixing and failed-writer isolation; T389 records the structural divergence and reference-coverage boundary.

**MVP scope**: T385–T388 deliver the six concurrency tests; T389–T390 are documentation and closure.

## Phase 46: Engineering Review Remediation — Script Argument Contract, Close-Race Coverage, Release Contract Tests and Recovery (2026-12-20, ERF-024–ERF-029)

**Purpose**: close the four findings and two factual corrections from the 2026-12-20 engineering review (`spec.md` "Engineering Review Findings (2026-12-20)"). The changes stay in scripts, tests, and documentation except for one conditional engine fix in T392 when the new close-race test exposes the begin/close window. Nothing in this phase changes the public API, file format, or transaction semantics.

**Tests**: REQUIRED and red-first per task where a test is named: each new test fails (or does not exist) before implementation and passes after. T391 and T395 have no behavior-changing test; T392 and T393 add the tests that prove the fixes, and T394 is verified by the contract tests from T393.

- [X] T391 ERF-024 [P] Reject trailing arguments in `scripts/verify.sh` — accept `-h`/`--help` only as the sole argument (stdout help, exit 0); any argument after a subcommand prints `error: unexpected argument: <arg>` to stderr and exits 2 without running `run_verus`, `run_tla`, or `run_kani`. Verify: `bash -n scripts/verify.sh`; `scripts/verify.sh --help` exits 0; `scripts/verify.sh verus --help` and `scripts/verify.sh kani extra` exit 2.
- [X] T392 ERF-025 [P] Race `close()` against in-flight `view()`, `update()`, and `batch()` — add a test (for example `close_races_in_flight_view_update_batch`) to `tests/concurrency.rs` spawning threads looping `view()`, `update()`, and `batch()` while another clone calls `close()`; assert no panic or hang, every call returns `Ok` or an error, post-close calls return `Error::DatabaseNotOpen`, and the file reopens cleanly with committed state only. If the race returns `Error::InvalidMapping` or retains a freelist pin, fix the begin/close path in `src/db.rs` or `src/tx.rs` so a racing helper fails closed with `DatabaseNotOpen` and releases the pin; record any engine change in the `spec.md` ERF-025 status. Verify: `cargo nextest run --test concurrency`; `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`.
- [X] T393 ERF-026 [P] Add offline release contract tests for `scripts/release.sh` — add `tests/release_contract.rs` (or extend `tests/verification_contract.rs`) to copy the version-bearing files and `CHANGELOG.md` into a temporary git repository and run `scripts/release.sh` with a stubbed `gh`, stubbed `cargo` where needed, and `CARGO_REGISTRY_TOKEN=dummy`; assert `--help` exits 0, missing/conflicting/malformed arguments exit 2, `--version patch|minor|major --dry-run` reports `0.0.2`/`0.1.0`/`1.0.0` and changes no files, a stubbed `--bump patch` run creates the `chore(release): v0.0.2` commit, the evidence-refresh commit, annotated tag `v0.0.2`, and non-empty notes from the new CHANGELOG section, and every old-version occurrence in tracked docs is replaced. Verify: `cargo nextest run --test release_contract` (or `--test verification_contract`).
- [X] T394 ERF-027 Fail closed on the remote-tag preflight and add `--finish` resume mode in `scripts/release.sh` — make a failing `git ls-remote --tags origin refs/tags/v$VERSION` exit 1 with a clear message instead of being swallowed by `|| true`; add a resume switch (for example `--finish vX.Y.Z`) that verifies the release commits and tag state and continues from the failed stage (`git push`, `cargo publish --locked`, `gh release create`) without redoing the bump or the evidence refresh; document both in `scripts/release.sh --help` and `scripts/README.md`. Verify: the T393 contract tests cover the fail-closed preflight and the resume path with a stubbed failure; `bash -n scripts/release.sh`; `scripts/release.sh --help`.
- [X] T395 ERF-028 + ERF-029 [P] Fix stale review-doc facts — update `docs/specs/001-bolt-foundation/tasks.md` T377 to use `--bbolt-dir <bbolt>` instead of the retired oracle flag; correct `docs/specs/001-bolt-foundation/plan.md` "five integration tests" → "six integration tests" (T390 says six). Verify: `grep -n -- '--ora[c]le' docs/specs/001-bolt-foundation/tasks.md` shows only the SUPERSEDED T358 entry; `grep -n 'five integration tests' docs/specs/001-bolt-foundation/plan.md` is empty.
- [X] T396 Close Phase 46 — mark the 2026-12-20 engineering review findings remediated in `spec.md`; run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, and `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`; refresh the evidence bundle (`python3 scripts/make-verification-datasets.py`, update `verify/evidence/verification-report.json` `package.revision` and `inputs.manifest_sha256`, commit `chore: refresh verification evidence`); then run `python3 scripts/validate-verification.py --strict --require-fuzz` and `cargo nextest run --test verification_contract`. If T392 touched `src/`, rerun the affected concurrency suites and the `cargo nextest run --features surgery` gate.

### Phase 46 Dependencies & Execution Order

- T391, T392, T393, and T395 are independent and may run in parallel ([P]); T392 is the only lane that may touch `src/db.rs` or `src/tx.rs`.
- T394 depends on T393 (its contract tests cover the fail-closed preflight and the resume path) and owns the shared `scripts/release.sh`.
- T396 depends on T391–T395 and runs after all lanes merge.

### Phase 46 Parallel Execution Example

```text
Lane A:  T391 [P]
Lane B:  T392 [P]
Lane C:  T393 → T394
Lane D:  T395 [P]
Then:    T396
```

**Independent test criteria**: T391 proves `scripts/verify.sh` rejects trailing arguments and never starts a formal run from a help or typo query; T393 proves `scripts/release.sh` deterministic behavior offline (help and usage exits, semver bump math, CHANGELOG roll, version replacement, bump and evidence commits, annotated tag, notes); T392 proves `close()` racing in-flight `view`/`update`/`batch` never panics, hangs, leaks partial state, or leaves an inconsistent file; T394 proves the preflight fails closed and `--finish` resumes from the failed stage; T395 removes the two stale doc facts; T396 proves the full gates and evidence contract pass on the committed tree.

**MVP scope**: T391–T394 deliver the code and test fixes for ERF-024–ERF-027; T395 corrects ERF-028–ERF-029; T396 is the closure and evidence step.

## Phase 47: Convergence

**Purpose**: close the gaps found by the 2026-12-20 convergence audit comparing `spec.md`, `plan.md`, `tasks.md`, the constitution, and the current implementation/evidence/CI surfaces. No public API, file-format, or transaction-semantics defect was found; the work is compliance/evidence enforcement, missing tests, and artifact-documentation synchronization.

- [X] T397 CF-09 Restore ED10 Shape A constant single-source compliance: define/reference `PageFlags` bits, `META_PAGE_FLAG`, reserved-page thresholds (`FIRST_DATA_PGID` instead of `<= 1`/`< 2`), mmap floor/page-size candidates, and `surgery` constants from `src/common/types.rs`, remove duplicate/unnamed layout literals, and add checksum-valid `root`/`freelist` 0/1 rejection tests in `tests/recovery.rs` per FR-002 (partial).
- [X] T398 CF-10 Extend the panic-source gate: deny `clippy::indexing_slicing` (or equivalent fallible-slice lint) for the library, extend `scripts/check-panic-allowlist.sh` and `tests/verification_contract.rs:panic_source_gate_is_fail_closed` to inventory unwrap/expect/unreachable/todo/unimplemented and unchecked indexing sites, replace the unchecked `&value[BUCKET_HEADER_SIZE..]` slice at `src/node.rs:1219` with fallible slice APIs, and audit remaining production indexing sites per FR-015 (partial).
- [X] T399 CF-11 Add a mechanic-level fanout-bound multi-level depth test: inspect branch pages to assert element counts stay within the configured branch capacity and depth >2 on a >=10,000-key single-bucket tree (beyond the existing `depth >= 3` check) per FR-026 (partial).
- [X] T400 CF-12 Make transaction begin lazy/zero-copy: stop `RawTx::load_root_headers` from walking and copying every top-level bucket at begin (materialize buckets on demand and avoid copying inline payloads for read transactions), borrow inline payload slices directly in `Cursor::mapped_root` instead of `alloc_bytes`, add multi-top-level/inline-bucket allocation and node-count tests, and correct the lazy-materialization claim in `docs/arch.md` per FR-033 (contradicts).
- [X] T401 CF-13 Record real profiling measurements: add a commit-path allocation probe and lock-hold timing instrumentation for read/scan/commit paths, and make `scripts/run-performance-profile.sh` write actual allocation counts and lock-hold timings (not probe names) to `verify/evidence/performance/last-run.json`, pinned by the contract per FR-044 (partial).
- [X] T402 CF-14 Strengthen differential fuzz targets: add sequence operations (`next_sequence`/`set_sequence`) coverage, run full structural invariants (`Tx::check`/page-graph/freelist/model) after every operation in `nested_bucket_model`, `regime_model`, `meta_semantic_constraints`, `malformed_file_recovery`, and `writer_serialization`, assert results in the meta target, add structure-aware mutators for page/inode/bucket/freelist structures as required, and commit/restore a persistent seed corpus per FR-052 (partial).
- [X] T403 CF-15 Add fuzz counterexample minimization and regression workflow: create the `fuzz/regressions` persistence directory expected by `scripts/run-fuzz.sh`, add a minimization-to-Rust-regression step/runner with deterministic regression tests, and document the procedure per FR-052 (missing).
- [X] T404 CF-16 Harden the fuzz evidence contract: require all 10 targets (`minItems: 10`), non-empty seed, instrumentation/coverage metadata, and target/seed scope; make `scripts/validate-verification.py` fail when evidence is stale or lacks a declared run-limit budget; make the release gate consume the extended fuzz evidence (add fuzz evidence to the release artifact) and exercise extended seeds/corpus on the weekly schedule per FR-053 (partial).
- [X] T405 CF-17 Pin Shuttle seeds and restore per-scenario schedule budgets: use `check_random_with_seed`/`SHUTTLE_RANDOM_SEED` in `tests/deterministic_simulation.rs` and CI, give each concurrent scenario thousands of schedules on PRs (instead of splitting 4096 across 12 scenario/scheduler pairs), and add cursor/bucket/teardown interleavings per FR-055 (partial).
- [X] T406 CF-18 Mine the represented corpus datasets: replace the 272 `reference-case` placeholders generated by `scripts/make-verification-datasets.py` with concrete source inputs, operation sequences, fixtures, expected visible state/errors, and invariants derived from the pinned Go corpus, and validate field completeness per FR-056 (partial).
- [X] T407 CF-19 Link formal evidence and enforce the assertion-class rule: populate `verification.formal` in conversion-ledger rows where formal/property/model evidence applies (remove the hardcoded `null`), add an assertion-class schema field with validator/contract checks rejecting constant-only or adjacent mappings per FR-058 (partial).
- [X] T408 CF-20 Preserve verification failure evidence and compare real outputs: keep `scripts/run-verification.sh` running through failures so the report is emitted, parse actual Go/Rust results and logs in `build-verification-report.py` instead of hardcoding Go PASS or comparing the dataset hash to itself, and retain both outputs plus reproduction input per FR-059 (contradicts).
- [X] T409 CF-21 Make the integrated/release Kani gate fail closed: reject or ignore `BOLTDB_KANI_ALLOW_SKIP=1` in `scripts/run-integrated-verification.sh`/release invocations (or fail when set in release mode) and record a skip-free evidence marker while keeping local-only skip semantics per FR-062 (partial).
- [X] T410 CF-22 Expand the doc-comment audit to all exported API: extend export discovery in `scripts/check-doc-comments.sh` to public-module members (`pub mod surgery`/`xray`, re-exported `open_flags` constants) and cfg-split items, add fixture tests proving missing docs fail, and align `contracts/documentation-coverage.md` with FR-063 per FR-063/SC-033 (partial).
- [X] T411 CF-23 Complete FR-067c engine diagnostics: add/align missing reference log sites (`starting readwrite transaction failed`, `getting map size failed`, `both meta pages are invalid`, `munlock failed`, `allocating failed`, tx page-write `writeAt failed, offset: %d: %w`, init `writeAt failed`/`fdatasync`, and the actual-open `failed to map db file` wrapper), fix injected-path punctuation, and add recording-logger assertions for every catalog row claiming recording/failpoint evidence per FR-067c (partial).
- [X] T412 CF-24 Enforce CLI parity in CI: make `tests/cli_parity.rs` fail rather than silently skip when the oracle is absent in gated CI, set `BBOLT_ROOT`/build the Go CLI from the pinned oracle in CI and release gates, port the nine `cmd/bbolt` surgery CLI tests (rows 56–64) to CLI output comparisons, and cover `version` parity with a recorded deviation for the Go runtime string per FR-068a (partial).
- [X] T413 CF-25 Implement schedule-driven power-loss harness: add a short-write schedule to `tests/common/powerfailure.rs`, make its `Options::open_file` hook actually inject drop/short/error write faults rather than relying on env-gated child hooks, remove the vacuous schedule application in `basic_reopens_after_faults`, and exercise each schedule through the hook per FR-068d (contradicts).
- [X] T414 CF-26 Record schema-validated mutation baseline evidence: generate/commit `verify/evidence/mutation/last-run.json` (or update CD-5/docs if intentionally untracked), validate it against `mutation-evidence.schema.json` in `scripts/mutation-budget.py`/`validate-verification.py`, and pin existence/schema checks in `tests/verification_contract.rs:mutation_budget_evidence_is_recorded_and_enforced` per plan: CD-5 mutation baseline (missing).
- [X] T415 CF-27 Gate the surgery feature fully in CI/release: run Clippy, rustdoc `-D warnings`, and doctests with `--features surgery`/`--all-features` in `.github/workflows/ci.yml`, `scripts/release.sh`, Makefile/justfile, and `docs/verification.md`; add surgery doctest coverage or a recorded deviation and update `docs/arch.md`/closure-gate wording per plan: T384 closure gate 9 (partial).
- [X] T416 CF-28 Reconcile FR-031/btree-engine contract with the arena API: update `spec.md` FR-031 and `contracts/btree-engine.md:58` to the implemented `release`/`merge_into`/`remove_node`/`collapse_root`/`split`/`rebalance`/`spill` surface (or restore the named operation if literal) per FR-031 (contradicts).
- [X] T417 CF-29 Resolve the FR-034 public-dyn conflict: change `DefaultLogger::with_writer` to a non-public-dyn generic sink (`W: Write + Send + 'static`) with updated signature pins, or amend the FR-034/CD-13 exception and `api-contract.md` to explicitly include the `with_writer` sink parameter per FR-034 (contradicts).
- [X] T418 CF-30 Detect same-file copy destinations by identity: reject hard links and path aliases resolving to the source database (Unix dev/ino, Windows file identity) in `Tx::copy_file` and add Unix/Windows hard-link regression tests alongside the exact-path test per FR-036 (partial).
- [X] T419 CF-31 Sync hidden-state lifecycle docs and validator: correct `hidden-state-inventory.md` HS-01 (`TxState`), HS-04 (`spilled`/`is_dirty` semantics), and HS-07 (cursor stack not cleared at tx close), fix the `data-model.md` ElemRef lifecycle claim, update stale `research.md` §8/§13 logging/open-hook statements, and extend `tests/hidden_state_inventory.rs` to reject nonexistent owners/whitelisted `TxState` per FR-039/FR-047 (contradicts).
- [X] T420 CF-32 Add mapping-snapshot release evidence: decide and document/test whether `RawTx::close` clears `mapping_snapshot` so stale handles release the old `Arc<Mmap>`, and add an executable test proving old snapshot storage drops with the last owner (e.g. Weak/drop counter or platform unmap probe) per FR-043 (partial).
- [X] T421 CF-33 Correct the unsafe inventory and allowlist: update `docs/unsafe.md` site lines/functions to actual `src/tx.rs:243`, `src/db.rs:124`, `src/db.rs:734`, `src/db.rs:1256` (`RawDB::build_mapping`), add the alignment/truncation-remap/aliasing invariants required by FR-045, make `tests/verification_contract.rs` resolve real sites, extend `scripts/check-allowlist.sh` to ban `bytemuck::try_pod_read_unaligned` and bind allowed sites to the four category functions/lines per FR-045 (partial).
- [X] T422 CF-34 Sync verification-stack docs: update `verify/README.md` to the coupled `BoltCommon`/`BoltCommit`/`BoltBtree` models and full Verus module list (`freelist_verify`, `node_arena_verify`, `unsafe_boundary_verify`), and update `contracts/industrial-verification.md` to remove `Bolt.tla`/skip-on-missing-jar claims and reflect fail-closed TLA+/Kani behavior per FR-048/FR-049/FR-062 (contradicts).
- [X] T423 CF-35 Fix the ERF-004 counterexample regression citation: replace the absent `removed_node_pages_are_returned_once` in `verify/specs/outcomes.json` with an existing regression test (or add the test) and validate all regression citations by contract test per FR-049 (contradicts).
- [X] T424 CF-36 Complete the formal verification ledger: derive/check `proof_count` (currently stale at 92 versus 62 `proof fn` declarations) from `verify/formal/src`, replace prose `dynamic_tests` for FR-045-cat3/cat4 with resolvable test symbols and check symbols, add/record Kani linkage where required, and add `sampled_properties` plus `fuzz_seed_scope` entries per FR-050/FR-051 (partial).
- [X] T425 CF-37 Extend provenance recording: add provenance metadata (origin/model/tool/reviewer/date/evidence) for formal/Kani/fuzz generated validation artifacts in the verification ledger/schemas/tests, or explicitly document and pin the conversion-ledger-only provenance scope per FR-060 (partial).
- [X] T426 CF-38 Install the lazily loaded freelist during check: make `Tx::check` install the loaded freelist on `RawDB` like Go `loadFreelist` so post-check `Tx::page`/`DB::stats` see it on read-only no-preload databases, and add a regression test for that flow per FR-066f (partial).
- [X] T427 CF-39 Broaden the SC-027 audit: extend the forbidden-import scan in `tests/examples_contract.rs` to public `docs/**/*.md` (`docs/src`, migration/verification/layout/unsafe), recursive `tests/`/`examples/`/`benches/` (including `tests/common`), and source rustdoc examples, with synthetic fixture tests per SC-027 (partial).
- [X] T428 CF-40 Complete the verification-ladder guide: add `scripts/check-allowlist.sh` (FR-045), `scripts/run-examples.sh`, and `cargo machete` gates with invariant ownership to `docs/verification.md`, and update stale reference-surface "compile-fails excluded receivers" wording to the current non-library path probes per FR-022/FR-045 (partial).
- [X] T429 CF-41 Fix stale user-facing docs: change the README "optional Kani harnesses" wording to required registered/fail-closed harnesses, update `TODO.md` to 10 fuzz targets and 29 harnesses/7 features, and add `examples/bbolt.rs` to the `docs/project-layout.md` examples line per FR-068/SC-032 (contradicts).
- [X] T430 CF-42 Align `justfile` release with Makefile: support the optional version plus `BUMP` path (or document the accepted divergence) so `make release BUMP=patch` has a `just` equivalent and the facade-parity claim stays true per plan: DX facade (partial).
- [X] T431 CF-43 Fix the T387 task record: annotate or rename T387 and the Phase 45 plan text to state that `close_racing_in_flight_view_and_update` uses manual transactions while T392 supplies the in-flight `view`/`update`/`batch` race, eliminating the duplicate coverage claim per FR-039/CRF-003 (partial).

## Phase 48: Convergence

- [X] T432 CF-44 Persist and enforce the skip-free Kani gate evidence marker: generate and commit `verify/evidence/kani/last-run.json` from the canonical integrated gate, make `scripts/validate-verification.py --strict --require-fuzz` fail when the marker is missing, stale, non-PASS, or records `skip != false`, validate it after the Kani stage in `scripts/run-integrated-verification.sh`, include it in the release-gate artifact and `verify/evidence/README.md`, and pin existence/schema in the verification/evidence contract tests per FR-062/SC-032 (missing).
- [X] T433 CF-45 Recover and disposition the six DX friction findings that `plan.md` mis-recorded as a 2026-12-17 `/plan-devex-review` (average 7.1/10) with `ISSUES OPEN` and no task IDs — the verified review is 2026-12-11 (scorecard average 7.25/10 across eight dimensions) with its findings already mapped to T285/T286: correct the GSTACK DX Review row and verdict so no untracked open status remains per plan: DX Review (partial).
- [X] T434 CF-46 Correct `docs/project-layout.md:67-68` to state that only deterministic `fuzz/corpus/*/seed-*` files are tracked while other corpus, artifact, and coverage state is ignored, matching `.gitignore` and the 69 tracked persistent seeds per FR-052 (contradicts).
- [X] T435 CF-47 Synchronize stale logging-surface documentation: update `docs/specs/001-bolt-foundation/contracts/file-format.md:166` so `logger.calldepth` no longer says the logging surface is excluded, and correct `docs/src/api.md:323` to the implemented generic `DefaultLogger::with_writer<W: Write + Send + 'static>(W)` signature instead of a `Box<dyn Write + Send>` public parameter per FR-067a/FR-034 (contradicts).
- [X] T436 CF-48 Remove deferred `ffs` from the current verification-owner lists in `docs/specs/001-bolt-foundation/contracts/kani-coverage.md:15` and `docs/specs/001-bolt-foundation/research.md:362`, stating that Shuttle is required and fork-based `ffs` is deferred and not retained per FR-055/SC-025 (contradicts).
- [X] T437 CF-49 Update the Requirements Traceability Appendix in `docs/specs/001-bolt-foundation/spec.md` to list the Phase 40–44 rows `FR-063`–`FR-068` and `SC-033`–`SC-038` (the original task text named only the Phase 43–44 subset `FR-067`, `SC-037`, `FR-068`, `SC-038`) already required by `verify/evidence/requirements-traceability.json`, `scripts/validate-verification.py`, and `tests/verification_contract.rs` per FR-067/FR-068 (partial).

## Phase 49: Review Follow-up

- [X] T438 CF-50 Close the outside-review coverage gap: run an independent second-opinion review (`/claude-code` or `/codex`) over the Phase 48 working-tree diff, record the verdict and any new findings in the plan review ledger, and replace the `unavailable` Outside Review row with the recorded outcome or an explicit tracked disposition per plan: Outside Review (missing). Resolved 2026-12-20: claude-code failed (403 model denied); codex via deepseek-v4-pro completed the scoped review (VERDICT: FINDINGS) and its four findings were fixed under T441/T442.
- [X] T439 CF-51 Correct the completed T433 record in `tasks.md`: annotate or rewrite the disproven "2026-12-17 … average 7.1/10" premise to the verified 2026-12-11 review (scorecard average 7.25/10 across eight dimensions) mapped to T285/T286 per plan: DX Review (contradicts).
- [X] T440 CF-52 Correct the completed T437 record in `tasks.md`: replace the narrow "Phase 43–44 rows `FR-067`, `SC-037`, `FR-068`, `SC-038`" wording with the implemented Phase 40–44 appendix list per spec.md Requirements Traceability Appendix (contradicts).
- [X] T441 CF-53 Split the Kani gate validator message in `scripts/validate-verification.py` so a manifest-count mismatch reports a `harness_count` mismatch instead of "is stale", and pin the corrected wording in `tests/evidence_contract_ext.rs` per FR-062/SC-032 (contradicts). Follow-up (codex P1): Kani freshness is now enforced only under `--strict`, matching the fuzz-evidence gating, so plain pre-flight validation cannot fail on an aging marker.
- [X] T442 CF-54 Resolve the `run_digest` semantics in the Kani gate evidence contract: either rename the field to `config_digest` across `verify/evidence/schemas/kani-gate.schema.json`, the integrated runner's marker writer, the committed marker, and both contract tests, or additionally record a run-output digest, documenting the decision per FR-062/SC-032 (partial). Resolved by renaming to `config_digest`; follow-up (codex P1/P2): the schema now requires `config_digest`+`provenance`, the validator recomputes and enforces the digest against the pinned toolchain and harness manifest, the marker records and `--strict` checks the implementation revision against Kani-relevant sources, and the integrated runner derives `result` from the recorded Kani stage status instead of hardcoding PASS.
- [X] T443 CF-55 Remove the unused `import subprocess` from the Kani marker-writer heredoc in `scripts/run-integrated-verification.sh` (pre-existing dead import) per repo hygiene (partial).

## Phase 50: Pre-Landing Evidence Binding (2026-12-22, EVR-001/EVR-002, EVR-D1/EVR-D2, FR-069/SC-039)

**Purpose**: close the 2026-12-22 pre-landing review: land the Phase 49 implementation (the `SpillSink::allocate` harness fix plus the validator/runner/contract-test changes) as an implementation commit without evidence files, make the Kani marker writer refuse a dirty guard tree and the validator reject dirty-recorded markers, then regenerate the evidence bundle on the clean tree at that revision and land it as an evidence-only commit.

**Tests**: REQUIRED and red-first: the dirty-tree refusal and validator rejection probes are written first and fail before the writer/validator change.

- [X] T444 [EVR-001/EVR-002] Implementation commit (no evidence files): land the `SpillSink::allocate` harness fix in `verify/formal/kani/node_arena.rs` (the Kani gate compiles again — no `E0053`) with the related validator/runner/contract-test changes; factor the Kani marker writer out of `scripts/run-integrated-verification.sh` into `scripts/write-kani-evidence.py`, which refuses to write `verify/evidence/kani/last-run.json` (non-zero exit, message naming the dirty paths) when `git status --porcelain -- src verify/formal/kani scripts/verify.sh Cargo.toml Cargo.lock` is non-empty and has no override; make `scripts/validate-verification.py::_git_revision_fresh` apply the contract test's dirty-tree guard whenever `recorded == HEAD` for the Kani and fuzz markers; extend `tests/verification_contract.rs` with `kani_marker_writer_refuses_dirty_guard_tree` (temporary git repository fixture with one dirty guard file → `write-kani-evidence.py` exits non-zero and writes nothing) and `validator_rejects_marker_recorded_at_head_with_dirty_guard_tree`, and extend `tests/evidence_contract_ext.rs` for the validator message; rustdoc not applicable (scripts). Commit as `fix(kani): …` without touching `verify/evidence/*`.
- [X] T445 [EVR-001] Evidence-only commit: on the clean tree at the T444 revision run `FUZZ_SEED=<pinned seed> scripts/run-integrated-verification.sh` (rewrites `verify/evidence/manifest.json`, `verification-report.json`, and the `fuzz`/`kani`/`performance` markers at HEAD), then `python3 scripts/build-verification-report.py` and `python3 scripts/validate-verification.py --strict --require-fuzz`; confirm `cargo nextest run --test verification_contract --test evidence_contract_ext --test release_contract` pass on the committed tree; commit only evidence files as `chore: bind verification evidence to implementation revision`; add `FR-069`/`SC-039` rows to `verify/evidence/requirements-traceability.json`.
- [X] T446 [EVR-001/EVR-002] Documentation: state the mandatory two-commit sequence and the dirty-tree refusal in `verify/evidence/README.md`, `scripts/README.md`, `docs/verification.md`, and `contracts/kani-coverage.md`; record the 2026-12-22 pre-landing review in the `plan.md` review ledger; add the `CHANGELOG.md` `[Unreleased]` entry.
- [X] T447 Close Phase 50: tick closure gate 10 in `spec.md`, set the 2026-12-22 status to closed, and run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`, `scripts/check-doc-comments.sh`, `scripts/check-allowlist.sh`, `scripts/check-panic-allowlist.sh`, `scripts/check-performance-budget.sh`, `python3 scripts/validate-verification.py --strict --require-fuzz`, and `cargo machete`.

### Phase 50 Dependencies & Execution Order

- **T444 before T445**: the evidence must be regenerated at the revision that contains the harness fix and the writer/validator change (both are guarded sources); T445 must run on a clean tree (CER-005 rule) and commit evidence files only.
- **T446 after T445** (docs describe the landed sequence); **T447** last.
- The Phase 49 working-tree diff must not land as a single commit; the implementation commit excludes `verify/evidence/*` and the evidence commit excludes guarded sources.

## Phase 51: Post-Closure Verification Follow-up (2026-12-25, PCV-001/PCV-002)

**Purpose**: close the 2026-12-25 post-closure verification findings: the ported `bbolt inspect` must render bucket names exactly like the reference CLI's `json.MarshalIndent`, and the release skip-push contract must name its failing stage instead of misreporting an earlier exit as the simulated publish failure.

**Tests**: REQUIRED and red-first: `tests/cli_parity.rs::inspect_command_escapes_names_like_go_json` (oracle-compared fixture with HTML characters, U+2028/U+2029, control characters, invalid UTF-8, and a genuine U+FFFD) fails before the fix; `src/common/types.rs::tests::go_lossy_utf8_replaces_every_invalid_byte` pins the per-byte rule; `tests/release_contract.rs::release_finish_skips_push_when_remote_tag_already_exists` asserts the simulated `cargo publish --locked` failure before the commit count.

- [X] T448 [PCV-001] Red-first parity probe, then fix: add `inspect_command_escapes_names_like_go_json` to `tests/cli_parity.rs` and confirm it fails against the Go CLI; encode `inspect` names from the raw bucket keys in `examples/bbolt.rs` (`RawStructure`/`inspect_walk` over `Tx::cursor()`/`Tx::bucket()`/`Bucket::cursor()`/`Bucket::bucket()`; `json_escape(&[u8])` with `\b`/`\f`, `<`/`>`/`&`, U+2028/U+2029, `\u00xx` controls, and one `\ufffd` per invalid byte, with `INVARIANT(indexing)` markers); decode `BucketStructure::name` through `go_lossy_utf8` in `src/common/types.rs` next to `go_quote_bytes` (one U+FFFD per invalid byte, `INVARIANT(indexing)` marker); cite the new test in `parity-matrix.md` row 55 and the rule in `api-contract.md` §5. Commit as `fix(inspect): …` without `verify/evidence/*`.
- [X] T449 [PCV-002] `tests/release_contract.rs`: in `release_finish_skips_push_when_remote_tag_already_exists` assert exactly one `cargo publish --locked` entry in the stub log before the commit-count assertions, with stdout, stderr, and the log in the failure message. Commit as `test(release): …` without `verify/evidence/*`.
- [X] T450 [PCV-001/PCV-002, PCV-D1] Land with the FR-069 sequence: on the clean tree at the T452 revision run `scripts/verify.sh kani` + `python3 scripts/write-kani-evidence.py`, `scripts/run-fuzz.sh`, and `scripts/run-performance-profile.sh` (the Kani, fuzz, and performance guard paths changed), then `python3 scripts/make-verification-datasets.py` and the release-script revision rebind for `verify/evidence/manifest.json` and `verification-report.json`; `python3 scripts/validate-verification.py --strict --require-fuzz` and `cargo nextest run --test verification_contract --test evidence_contract_ext --test release_contract` pass on the committed tree; commit evidence files only as `chore: bind verification evidence to implementation revision`; add T448/T449 to the FR-059/FR-068/SC-038 traceability rows; tick closure gate 11, set the status to closed, and run the full gate list.
- [X] T451 [PCV-003] `src/common/types.rs`: add the missing blank line before the `go_lossy_utf8` doc comment (PCV-004 was withdrawn on re-inspection: the function already follows the `go_quote_bytes` single-marker form); `cargo clippy --all-targets -- -D warnings` and `scripts/check-panic-allowlist.sh` stay green. Commit as `style(types): …` without `verify/evidence/*`.
- [X] T452 [PCV-005] `tests/cli_parity.rs`: add `inspect_cli_json_agrees_with_tx_inspect` — run the Rust example's `inspect` on the escaping fixture (and the shared ASCII fixture), parse the JSON with `serde_json`, and assert the parsed `name`/`keyN`/`buckets` tree equals `Tx::inspect()` on the same (closed, reopened read-only) file, so the example's raw-key walk and the library walk cannot drift apart. Commit as `test(cli): …` without `verify/evidence/*`.

### Phase 51 Dependencies & Execution Order

- **T451 and T452** have disjoint write sets (`src/common/types.rs` versus `tests/cli_parity.rs`) and land as separate commits after the in-flight Kani run at `aa9123e` completes; that run's marker is never written because its revision is superseded (PCV-D1). **T450 is last**, at the T452 revision.
 (`src/bucket.rs`, `src/common/types.rs`, `examples/bbolt.rs`, `tests/cli_parity.rs` versus `tests/release_contract.rs`) and may land in either order as separate commits; **T450 is last** and must run on the clean tree at the final implementation commit.
- Neither implementation commit may carry `verify/evidence/*`; the evidence commit may not carry guarded sources (EVR-D1).

## Phase 52: Release blockers (2026-12-26)

See the [local review and remaining blockers](phase52-review.md).

- [x] T453 Reproduce D6–D9 and D14 in compile-fail, transaction, recovery and namespace tests before fixing them (FR-008/019/033/039/045).
- [x] T454 Bind zero-copy views and pins to live storage and document migration (D6).
- [x] T455 Unify abort cleanup, cache rebuild and managed completion authority (D7–D9).
- [x] T456 Traverse current nested namespace on release and check reopened files with Go (D14).
- [X] T457 Add missing comparator and release recovery regressions, then enforce D3–D5.
- [x] T458 Check D10–D13 and D15 with TLC and defect controls (FR-049).
- [x] T459 Measure lock wait, hold and elapsed time separately after safety gates (D16).
- [X] T460 Run default, surgery, docs, lint, formal, differential, fuzz and performance gates. Verify clean-tree evidence separately before closure (FR-069).
- [x] T461 Resolve CopyFile byte mismatch by applying the named-bucket inline rule at depth one, with boundary and differential tests (D17).
- [x] T462 Cover full-batch replacement and capacity changes without losing queued sends (D18).

## Phase 53

Task IDs T475–T534 were assigned retrospectively to Phases 53–84. Existing task references are unchanged.

See the [v0.0.2 release decision](phase53-release.md).

- [x] T475 Verify the 0.0.2 floor and dry-run bump before and after rolling the changelog.
- [x] T476 Capture dual-engine replay, lifecycle, simulation and CLI observations and report missing IDs locally.
- [x] T477 Verify the old and candidate Rust clients and Go can reopen and modify a shared file.
- [x] T478 Regress leaf-local movement, check cached slot bounds with Kani and measure ordered scans.
- [x] T479 Resolve the full-sample commit, remap and concurrent reader/writer budget failures.
- [X] T480 Complete interrupted release and resume checks with fresh candidate evidence.
- [X] T481 Execute both engines on represented inputs and inventory missing and divergent outputs.
- [X] T482 Regenerate clean evidence and verify both unfiltered profiles, formal checks and release recovery.

### Phase 54
- [x] T483 Correct successful read-only check and iteration comparator selection.
- [x] T484 Compare managed callbacks, rollback and namespace observations against bbolt.
- [X] T485 Rebuild isolated evidence and repeat release gates.

### Phase 55

- [x] T486 Verify open and recovery rows on both engines.
- [X] T487 Recheck the full ledger and release gates.

### Phase 56

- [x] T488 Check metadata probing and leaf traversal against positive and negative controls.
- [x] T489 Audit model coverage and document exclusions.

### Phase 57

- [x] T490 Reproduce and fix pending overlap and maximum reader ID handling.
- [x] T491 Execute pinned freelist comparisons, including serialization and large inputs.
- [X] T492 Resolve the release disposition of the bbolt-test-164 cache difference without compromising rollback safety.
- [x] T493 Check bounds and rerun local gates. Record the outstanding release failures in phase53-release.md.
- [X] T494 Regenerate release evidence on a clean revision after resolving the remaining comparator gaps.

### Phase 58

- [x] T495 Compare database gauges, transaction addition, increments and subtraction.

### Phase 59

- [x] T496 Reject incomplete node observations and compare all six pinned cases.

### Phase 60

- [x] T497 Reproduce wrong solo results and panic propagation, then fix both.
- [x] T498 Exercise retry ownership and an intentional misdelivery in TLC.
- [x] T499 Compare grouped updates and the three benchmark workloads.

### Phase 61

- [x] T500 Compare concurrent opening, pinned reader, close and preload cases.

### Phase 62

- [x] T501 Exercise 100 databases with the full reference commit count.
- [x] T502 Check all ten moves and the cross-database and cross-transaction errors.
- [x] T503 Check the complete comparison and repeat both test profiles.

### Phase 63

- [x] T504 Compare metadata reversion and both XRay searches.
- [x] T505 Compare recursive errors, sibling scope and nested-root checks.

### Phase 64

- [x] T506 Reproduce the odd snapshot byte difference and correct export order.
- [x] T507 Check both slot orders in the model and repeat the release checks.

### Phase 65

- [x] T508 Compare both surviving slots and real child process timeout results.

### Phase 66

- [x] T509 Exercise seeded module datasets with independent Go and Rust state observations.

### Phase 67

- [x] T510 Collect allocation, page, reader, bucket and Unix memory-lock observations.

### Phase 68

- [x] T511 Check large inserts, value limits and preallocation.

### Phase 69

- [x] T512 Bound retained split slots and verify order, ownership and large commits.

### Phase 70

- [x] T513 Inject faults on both engines and compare retry data.

### Phase 71

- [x] T514 Verify byte-exact resize recovery and logical snapshot length.

### Phase 72

- [x] T515 Verify mutation recovery and source immutability.

### Phase 73

- [x] T516 Compare raw type names, dump and merge results.

### Phase 74

- [x] T517 Compare concurrent visibility, repeatability and snapshot copies.

### Phase 75

- [x] T518 Compare writeMeta rollback, key ownership and unmap retries.

### Phase 76

- [x] T519 Verify large reopen, freelist overflow and million-bucket lookup.

### Phase 77

- [x] T520 Match chunked large file growth and rerun original volume.

### Phase 78

- [x] T521 Capture quick settings and reader/writer remap scheduling.

### Phase 79

- [x] T522 Verify deep deletion inline conversion, sequence and freelist.

### Phase 80

- [x] T523 Compare actual metadata initialization errors and recovery.

### Phase 81

- [x] T524 Reject incomplete recovery, missing fault injection and false dispatch.
- [x] T525 Compare both Linux TestMain gates and deterministic recovery schedules.
- [x] T526 Report strict and adapted coverage separately for the pinned inventory.

### Phase 82
- [x] T527 Run pinned controls and paired native filesystem probes on a disposable guest.
- [x] T528 Reject missing native subcases and fault-free traces.

### Phase 83
- [x] T529 Check completeness against the pinned tree, including duplicate names across packages.

### Phase 84
- [x] T530 Compile all 241 provided forms, including the public default fill constant.
- [x] T531 Preserve ordinary writes and neighboring files while testing opt-in faults.
- [x] T532 Reject stale Kani results and dirty fuzz runs. Refresh after both gates.
- [x] T533 Exercise both workspace lockfiles in an isolated release bump.
- [X] T534 Rebuild strict evidence on final committed inputs after resolving the remaining parity gaps.

### Phase 85 — open-time fault parity

- [X] T535 Preserve the upstream skip and compare descriptor fault and clean retry separately (row 111).

### Phase 86 — per-engine acceptance

- [X] T536 Keep the two approved engine-specific observations separate from exact matches and reject invalid deviations.

## Phase 87: Convergence

- [X] T463 CRITICAL Reproduce the three failing bump and resume cases in tests/release_contract.rs with BBOLT_SRC_DIR and BBOLT_ROOT unset and an empty source cache. Capture the first failing subprocess, isolate registry stubbing from pinned source acquisition and make the fixture deterministic offline. Retain stale-evidence rejection and push/publish assertions. Regenerate affected evidence on clean inputs and pass strict validation, fmt, clippy and both full nextest profiles with --no-fail-fast per Constitution V, FR-059, FR-069 and Phase 53 (partial)
- [X] T464 Add a missing-revision regression in tests/verification_contract.rs and require scripts/validate-verification.py to verify the historical weekly digest against the recorded revision or fail strict validation. Supply the required historical objects to isolated release fixtures and clean verification environments without rewriting weekly records per spec Phase 86 and SC-024 (contradicts)
- [X] T465 Add negative tests for missing and v1 digest_version on current fuzz evidence and enforce v2 in scripts/validate-verification.py. Preserve valid legacy weekly verification and cover new weekly generation in scripts/run-fuzz.sh per spec Phase 86 and FR-053 (partial)

## Phases 88–96

### Phase 88

- [X] T466 FR-036 isolate simultaneous backups and temporary aliases

### Phase 89

- [X] T467 FR-036 export read-only snapshots with absent freelist

### Phase 90

- [X] T468 FR-036 bound default snapshot writes

### Phase 91

- [X] T469 FR-066i stream compaction and test transaction boundaries

### Phase 92

- [X] T470 FR-068a verify actual bench workloads and flags

### Phase 93

- [X] T471 FR-043/046 retain mapping options and validate generations

### Phase 94

- [X] T472 FR-065 document API classifications and exercise combinations

### Phase 95

- [X] T473 SC-036 check four TLC models and counterexamples

### Phase 96

- [X] T474 SC-036 run final gates and refresh bound evidence

## Phases 97–99
- [X] T537 FR-002 Reproduce damaged element and page ID in public scan and check APIs.
- [X] T538 FR-066i Require errors in both compaction modes and exact intact contents.
- [X] T539 FR-049 Check premature success and unread suffix with TLC.
- [X] T540 FR-069 Refresh guarded release evidence and verify both feature suites.

## Phase 100

- [X] T541 FR-066i Check three silent-omission defects against named Rust assertions in release CI.
- [X] T542 FR-060 Verify clean controls, strict evidence and release preflight separately from human acceptance.

## Phase 101

- [X] T543 FR-053 Run the weekly evidence rejection test before cargo-mutants and preserve baseline failures.
- [X] T544 SC-032 Verify Gamma checkout contracts before instrumentation and exercise both runners in tests.

## Phase 102

- [X] T545 SC-032 Reject missing or duplicate outcomes and failed baselines, and check measured timeouts on a real shard.
- [X] T546 FR-052 Isolate generated seeds, verify read-only corpus replay and refresh guarded fuzz evidence.

## Phase 103

- [X] T547 FR-002 Exercise malformed scans, open boundaries and mapped statistics directly.
- [X] T548 SC-032 Add bounded Gamma module runs with persistent scheduling hints and dated equivalence review.
- [X] T549 FR-052 Recheck the survivors and refresh affected guarded evidence.

## Phase 104

- [X] T550 SC-032 Reject changed assumptions and mutated report identities.
- [X] T551 SC-032 Verify the eleven cases and distinguish equivalent survivors from kills.

## Phase 105

- [X] T552 SC-032 Exercise six storage modules using focused mutation witnesses.
- [X] T553 SC-032 Reject incomplete or surviving results and measure the combined run.

## Phase 106

- [X] T554 SC-032 Check local worker limits and measure an isolated full-test shard.

## Phase 107

- [X] T555 SC-032 Test live status and preserve final completeness checks.
- [X] T556 SC-032 Verify both constructor controls against passing baselines.

## Phase 108

- [X] T557 SC-032 Replay both constructor replacements with opposite test defaults and require named failures.

## Phases 109–118 — production qualification backlog

- [ ] T558 Phase 109. Reject missing and orphaned reference, API, test and evidence links with deletion controls.
- [X] T559 Phase 110. Add strict raw mutation scoring and exercise timeout, duplicate, exclusion and incomplete-shard controls.
- [X] T560 Phase 111. Bind INV-01 through INV-15 to owners, independent checks, proof limits and failing controls.
- [X] T561 Phase 112. Replay and minimize identical traces across Go, Rust and the independent snapshot model.
- [ ] T562 Phase 113. Replay model counterexamples and trace implementation defects back to model coverage.
- [ ] T563 Phase 114. Exercise the recovery fault matrix with two reopens and ownership checks.
- [ ] T564 Phase 115. Capture sustained target-platform load, sanitizer, recovery and resource budgets.
- [ ] T565 Phase 116. Validate representative round-trip migration, restore and rollback on copies.
- [X] T566 Phase 117. Test event routing, artifact provenance, missing dependencies and stale candidate rejection. Wire required checks into CI.
- [ ] T567 Phase 118. Enforce pre-publication and production decisions separately with negative controls and canary evidence.
- [ ] T568 Phase 117. Reproduce and resolve Windows paired_example_observations, boundaries::process_lock and backup_isolation_preserves_unowned_siblings from run 52053554504. Require green Windows evidence on the candidate.
- [ ] T569 Phase 119. Gate the verified Cargo archive, external consumer, MSRV, API compatibility and clean candidate publish dry run.
- [X] T570 Phase 119. Wire locked default and all-feature MSRV checks, verified packaging and two external consumer runs into existing required jobs. Validate locally.

#### Local qualification scope

- T558 checks 241 Go symbols, 282 Go cases, 17 additional boundaries
  and workflows, and documented Rust names in both feature configurations.
  The supplemental Rust table links grouped witnesses. Per-item positive
  and adverse behavior, hidden hooks and target-specific surfaces still
  need separate review.
- T559 implements the strict scorer. An actual eight-shard candidate run
  remains mandatory. The focused sample is only a development test.
- T560 uses invariants.csv and check-invariants.py. Each row references a
  clean and defective TLC run, a real Rust case, a regression or adverse
  case and an independent engine observation. See plan.md for bounds.
- T561 minimizes whole transactions on the nested-bucket seeds. Coverage
  does not extend to every legal operation interleaving.
- T562 replays CloneCommit and CloneRollback. Further model transitions
  and reverse mappings from Rust failures remain open.
- T563 checks two reopens after sync failure for both freelists, plus
  existing process and device fault cases. The full boundary, fault and
  backend cross-product remains open.
- T564, T565 and T567 require real site inputs. The synthetic migration
  probe and the decision tests cannot replace a representative snapshot,
  target filesystem soak, independent monitoring and reversible canary.
- T566 adds routing, native platform separation, per-shard source and log
  validation, plus dispatch and tag controls. A successful remote run is
  still required for each candidate.
- T568 requires a fresh Windows x64 run. A cross-build checks types only.
- T569 has an isolated Cargo dry-run and a migration review. The actual
  versioned candidate must pass its own clean dry-run before tagging.

## Phase 120

- [X] T571 Publish only a deterministic gzip archive and decode report data on demand.
- [X] T572 Verify round-trip bytes, corruption rejection, clean checkout, refresh and release contracts.

## Phase 121

- [X] T573 Verify exact focused mutation selection with forced CI colors.
- [X] T574 Audit both lockfiles in required CI and verify local results.
- [ ] T575 Qualify the final pre-bump commit including native recovery and mutation shards.

## Phase 122

- [X] T576 Bound repeated dirty path cloning and verify deep commits and sparse reads.
- [X] T577 Exercise nested rollback and remap with pinned readers under Shuttle.
- [X] T578 Correct leaf mutation offsets and replay deep and cyclic input cases.

## Phase 123: Convergence

- [X] T579 CRITICAL F1 Reproduce the exact malformed_file_recovery/seed-02 failure in fuzz/src/targets.rs and fuzz/src/harness.rs. Locate the first invalid transition before assigning the failure to the engine or oracle. Preserve the original, minimize a copy, add a failing Rust regression and replay it under ASan. Require seedgen and the full existing corpus to pass without suppressing valid findings per Constitution V, FR-053 and SC-024 (contradicts)
- [ ] T580 HIGH F2 Replace the fixed reviewer and review date in scripts/build-conversion-ledger.py with verifiable human review records bound to the reviewed inputs. Reject placeholders and missing or stale attestations in scripts/validate-verification.py with negative tests per FR-060 and SC-030 (contradicts)
- [ ] T581 HIGH F3 Make the malformed and metadata recovery oracles record open, view, check, update and sync outcomes in fuzz/src/targets.rs. Start both probes from identical bytes, distinguish rejection from successful publication and check reopened data and ownership against independent expected outcomes. Exercise both damaged and healthy controls per FR-052 and INV-01/06/12/14 (partial)
- [X] T582 HIGH F4 Bound leaf, branch and freelist mutations to the declared page span and valid slot or payload in fuzz/src/harness.rs. In fuzz/tests/storage_mutations.rs cover malformed counts, position and size overflow, adjacent guard pages, overflow continuations and truncated tables. Assert unchanged bytes outside each intended field per Phase 122 and INV-15 (partial)
- [ ] T583 HIGH F5 Run the relocated library reader-pin test in the nightly workflow and both build profiles. Finish the seeded full Shuttle random and PCT runs on the corrected implementation. Record per-scenario completion including nested rollback, remap, sibling isolation and reopen. Retain a replay schedule for any failure per FR-055, SC-025 and T577 (partial)
- [ ] T584 HIGH F6 Extend scripts/qualification.py and surface checks from grouped links to individual positive and adverse witnesses, invariant IDs and executed observations. Reject deleted and orphaned links, preserve the two per-engine cases and report the derived initialization fault separately per Phase 109 and T558 (partial)
- [ ] T585 HIGH F7 Extend scripts/check-recovery-traces.py beyond CloneCommit and CloneRollback. Map each applicable TLC transition and counterexample to a Rust replay, verify the corrected and defective outcomes and trace Rust failures back to models or reviewed limitations per Phase 113 and T562 (partial)
- [ ] T586 HIGH F8 Complete the tests/commit_order.rs, tests/powerfailure.rs and tests/recovery.rs fault matrix for both freelists across allocation, data, freelist, meta, publication and reclamation. Include overflow pages, nested buckets and pinned readers. Verify two reopens, transaction IDs, contents and page ownership against allowed outcomes per Phase 114 and T563 (partial)
- [X] T587 HIGH F10 Distinguish verified FAIL from BLOCKED in scripts/qualification.py and the candidate workflow. Preserve FAIL when another result is missing, reject stale or incomplete receipts and test both exit codes and skipped dependencies per Phases 117–118 and T567 (partial)
- [X] T588 HIGH F11 Regenerate the guarded verification bundle from the final implementation inputs. Run both suites, all ten fuzz targets, Kani, Verus, TLC, DST, performance budgets and paired reference checks. Validate the gzip report, provenance and weekly evidence with strict validation and retain original run identities per FR-069, SC-024, SC-039 and Phase 121 (local snapshot 753b4dd, Phase 125)
- [ ] T589 HIGH F12 Obtain a successful candidate dispatch on the exact pre-bump revision. Verify Windows x64 copy, backup and process locking, Linux proofs, native guest recovery, complete Miri and ASan jobs, extended fuzz and eight disjoint mutation shards with the strict P0 score. Reject unresolved timeouts and unjustified exclusions per Phases 110/117, T568 and T575 (partial)
- [ ] T590 HIGH F13 Build the verified Cargo archive in a fresh target directory in scripts/check-crate.sh. Exercise independent consumers in both configurations, confirm the reviewed v0.0.1 migration and MSRV and require the exact clean versioned publish dry-run before tagging per plan Phase 119 and T569 (partial)
- [ ] T591 HIGH F14 Collect site-bound workload evidence over at least 24 hours against declared budgets. Verify Go to Rust to Go, backup, restore, recovery time and rollback on approved disposable representative copies. Keep these deployment checks separate from crate publication per Phases 115–116 and T564/T565 (partial)
- [ ] T592 HIGH F15 Run a reversible 24–72 hour monitored canary after site qualification. Bind integrity, resource, latency and rollback results to the approved candidate and retain the independent scripts/production_gate.py decision per Phase 118 and T567 (partial)
- [X] T593 MEDIUM F9 Add weekly sustained workload coverage to .github/workflows/ci.yml with a routing contract test and retained results. Distinguish CI workload evidence from deployment-specific soak evidence per plan Phases 109–118 weekly event matrix (missing)

### v0.0.2 initial release review — 2026-12-27

**BLOCKED** on the local working tree based on `092d13a`. Package version
remains 0.0.1. These results describe local checks only.

| Gate | Observed result |
| --- | --- |
| Formatting, Clippy, allowlists, documentation | PASS. Both Clippy configurations, both rustdoc builds and 5 doctests per configuration passed. |
| Default nextest | FAIL. Run `9df96c0c-e9d8-4d90-804d-5030977fc736` passed 693 of 698 with 5 failures and no skips. Nextest flagged one leaky platform parity test. |
| Surgery nextest | FAIL. Run `8af64c1d-46b5-4869-9309-16d5baaa4ffd` passed 709 of 714 with the same 5 failures and no skips. |
| Commit and recovery | PASS. Commit cost 3/3, commit order 3/3, power failure 10/10 and recovery 19/19. The broader T586 matrix is open. |
| T577 / T583 | Local PASS. Release Shuttle with seed 20261208 completed 1,024 random and 1,024 PCT iterations per scenario in 331.90 s. Both reader-pin scenarios and all ten snapshot scenarios completed. The library reader-pin test passed in debug and release. Nightly commands added. Hosted nightly execution remains unverified. |
| T578 / T579 / T582 | Local PASS. Storage harness 9/9. Seed generation produced 75 inputs outside the checkout. Deterministic replay passed all 1,877 existing inputs across 10 targets. ASan replay passed 12 fixed recovery seeds and the reduced six-page copy. Extended fuzz qualification remains open. |
| T581 | Partial. Seed-02 opens but rejects view and update. The old oracle assumed successful publication. Seed-05 retains existing child damage after a default commit. Strict mode rejects that commit. Controls check both modes and healthy publication. Full independent nested ownership and content comparison remains open. |
| T588 | FAIL. Strict validation with required fuzz evidence rejected uncommitted guarded inputs. The report for `910e086` contains 297 equal rows and 2 per-engine acceptances. It cannot qualify this working tree. |
| T575 / T589 | BLOCKED. The candidate check found no successful qualifying dispatch for `092d13a`. Qualify the final clean pre-bump SHA. |
| T590 | Pending. The versioned archive and locked publish dry-run have not been qualified. |

Shuttle completion covers pinned remap, post-publication reads, churn, distinct
snapshots, export, removal, cursor traversal, bucket create/delete, teardown,
nested rollback and remap, reader pinning and pending release. Nested reopen
verified the committed value, unchanged sibling and empty check findings.

Resolve evidence provenance and refresh on committed inputs before rerunning
both suites. Verify the final candidate dispatch and package before publishing.
T591 and T592 are separate deployment checks.

The historical per-engine rows cover freelist cache reset
(`bbolt-test-164`) and reader/writer remapping
(`module-boundary-reader-writer-remap`). The upstream skipped
`TestOpen_MetaInitWriteError` has a derived fault test, not a direct
upstream execution. Do not claim complete behavioral equivalence.

The default suite flagged
`meta_initialization_io_failure_preserves_parent_and_reports_error`
as leaky. Isolated nextest run `ee9d8250-37bd-451c-8444-054d23f7da64`
passed without that flag. The cause remains unconfirmed.

Both suites failed the current-evidence contract and four release contracts.
Three release fixtures reported a stale tree digest. The bump contract
expected the candidate qualification message after the strict evidence
gate. Recheck that assertion once the earlier evidence gate passes.

### Local candidate validation — 2026-12-27

Guarded implementation `fa50005` remains at crate version 0.0.1. The
following local observations supersede the initial checks where noted.

| Gate | Result |
| --- | --- |
| Formal verification | Verus verified 92 project obligations. Kani completed 30/30 harnesses without skips. TLC matched 75 declared outcomes including 55 expected violations. The clean B+ tree model visited 6,113,148 distinct states. |
| Differential checks | 24 formal pins, 1,024 property cases, two 16-seed Go differential checks and the persisted replay corpus passed. The pinned bbolt v1.4.0 suite and 30 Rust interop tests passed. |
| Fuzz | All ten targets passed the local ASan run with 256 iterations per target and seed 20261208. Historical weekly evidence was preserved. This is a short run. |
| Performance | Six measured rows passed the 5% budget using the original same-host zero-copy-v1 baseline verified against the previous report. A missing baseline initially failed the evidence contract. The Make target now checks the baseline before writing. |
| Mutation | Focused Gamma passed in 19.6 seconds with 46 killed, 11 reviewed equivalents and no timeouts. See mutation-review.md. The full production campaign remains separate. |
| T587 | Local checks distinguish failed jobs (exit 1) from missing decisions, cancelled or skipped jobs and stale dispatches (exit 2). A failed dependency wins over missing results. |
| T590 | An isolated 0.0.1 package build, two external consumer runs, three lockfile audits and Rust 1.85.1 library checks passed. Both API comparisons to v0.0.1 reported exactly the two reviewed changes to Error and DefaultLogger. The 0.0.2 publish dry-run is still pending. |
| T593 | Added Monday-only 30-minute workload and retained logs. Local release-profile workload and concurrency tests passed 19/19 for one cycle. Workflow lint and failure retention controls passed. No hosted soak claimed. |

All 64 Python checks passed. Report generation requires
`BOLTDB_NATIVE_VM=1` and the pinned bbolt checkout for native guest rows.
Generated reviewer labels are not independent human approval under FR-060.
The candidate still requires review and the hosted workflow dispatch.

## Phase 124 — Storage mutation coverage

- [X] T594 Recompute the historical 516 outcomes using actual test detections. Enforce failure for unresolved timeouts even on a first run or above both thresholds. Keep all 37 compiler rejections separate.
- [X] T595 Reproduce the four-leaf tree failure and preserve each branch separator. Exercise exact split capacity, child ownership, root collapse, element-local offsets, inline header bounds, cross-page cursor movement and reader pins. Check both freelist backends.
- [X] T596 Add a single-library storage module and expand the combined operator selection. Run the storage and combined cargo-mutants campaigns and the storage Gamma campaign.
- [ ] T597 Run the complete new assignment on the final revision. Resolve remaining critical misses, timeouts and compiler reviews. Capture eight independently bound shards before production qualification.

Local results on 2026-12-27 were 28/28 cargo-mutants storage (56 s),
36/36 cargo-mutants combined (2 min), 12/12 Gamma storage (23.8 s),
348/348 targeted Rust tests including Go interop and 65/65 Python tests.
These runs overlap. See [mutation review](mutation-review.md#phase-124-storage-replay)
for the separate raw replay and both equivalent operators. The new inventory
contains 470 operators across the same three files. Reusing the 516 old
results or adding these focused results to them would misstate coverage.

The final local default Nextest run completed all 706 tests. 701 passed.
Four release-contract checks stopped at the pre-bump evidence check and
one verification-contract check rejected the dirty guarded tree. Strict
validation with required fuzz evidence remains blocked. The prior clean
snapshot predates these storage edits. Its results cannot qualify this tree.
Formatting, all-target/all-feature Clippy, the panic allowlist and
workflow lint passed. No version bump or publication was performed.

## Phase 125 — Local candidate verification

- [X] T598 Reproduce all 37 reviewed compiler failures at their current locations with cargo-mutants 27.1.0. Verify the baseline and require an exact source, replacement, build status and missing Default diagnostic. Reject duplicate, unrelated and incomplete outcomes.
- [X] T599 Run the default integrated schedule budget on the isolated storage candidate. Seed 20261208, 4096 random and 4096 PCT schedules per scenario. Keep nightly and hosted status distinct.
- [ ] T600 Complete candidate qualification including a clean performance window, the strict report and all eight mutation shards. Do not treat the historical 516-operator score as the new assignment.

The storage snapshot is `753b4dd`. The compiler replay and its new
diagnostic checker are separate local verification tooling. The snapshot
contains the storage sources tested by both campaigns. A later change to
the candidate revision requires fresh release qualification.

All 30 Kani harnesses passed without skips, 75 TLC configurations matched
their expected outcomes (20 clean and 55 declared violations), and the
Verus command and 24 congruence tests passed. All ten address-sanitized
fuzz targets completed the 256-run CI budget. The 1024-case property test,
16-seed Go and replay comparisons, stored differential corpus, and 30
interop tests passed. The report producer ran 695 passing tests with
11 report consumers deferred. One documentation test showed a Nextest
leak indicator and passed separately without it. All five doctests passed.

The 12 Shuttle scenarios completed 98,304 schedules in total. The
snapshot-to-pin barrier also passed debug and release runs. The pinned
bbolt comparison found 297 matches and two per-engine outcomes, zero
missing and zero different. Control, Go and Rust each passed 19 native
recovery checks. These observations do not establish unrestricted
behavioral equivalence.

The first same-host performance run overlapped volume tests. It exceeded
the 5% limit on commit (1.3442, also used for the discard logger label),
remap churn (1.2239) and reader/writer churn (1.2496). The failed
measurement was retained. No baseline change is permitted for a retry.

### Candidate evidence update for T588

The rerun on 753b4dd passed the same-host budget with the original
zero-copy-v1 baseline. Relative means were 0.8854 for point get, 0.6697
for scan, 0.9541 for update commit and its logger alias, 0.7961 for
remap churn and 0.8602 for reader/writer churn. The previously failing
performance contract passed before the complete report was regenerated.

Strict validation with required fuzz evidence passed on the isolated
candidate. The gzip report is PASS with zero failed rows. The default
suite passed 706/706 and surgery passed 722/722. All 15 invariant mappings
were checked against both suites and TLC. Nextest flagged surviving_meta
and error_writes_schedule_preserves_committed_state as leaky in the
respective suites. Neither flag recurred during isolated reruns. The
current CI fuzz marker is distinct from the separately validated historical
weekly campaign. All 340 guarded files were compared byte for byte before
copying the report, manifest, fuzz, Kani and performance records back.

This supersedes the local failure recorded for T588 on the earlier tree.
The dirty development checkout itself still cannot pass the clean-tree
check. The full storage mutation and hosted qualification gates remain
separate from the local evidence result.

### T583 nightly budget on the local candidate

The nightly commands completed locally with 8,192 random and 8,192 PCT
schedules per scenario (196,608 total, 2,872.02 seconds). This run used
the default scenario seed derivation. The separate 4,096 run used the
explicit seed above. All 12 coverage assertions passed. No failing
schedule was observed. Hosted nightly status remains unverified.

| Scenario | Random | PCT |
| --- | --- | --- |
| Pinned reader across remap | PASS | PASS |
| Reader after publication | PASS | PASS |
| Snapshot during churn | PASS | PASS |
| Distinct live snapshots | PASS | PASS |
| Snapshot export during remap | PASS | PASS |
| Removal while snapshot is pinned | PASS | PASS |
| Cursor across publication | PASS | PASS |
| Bucket creation and deletion with reader | PASS | PASS |
| Teardown, publication and reader begin | PASS | PASS |
| Nested rollback, remap, sibling isolation and reopen | PASS | PASS |
| Atomic reader pin and writer release | PASS | PASS |
| Pending release cannot pass an unpinned snapshot | PASS | PASS |

The same run passed 3 commit-order tests, 10 power-failure tests and
the 64-seed differential replay. Both profiles of the library barrier
test passed separately on the same revision.

### T597 and T600 decision after the complete run

All eight shards completed on the isolated candidate. The final 470
operators comprise 431 caught, 37 compiler failures, two misses and zero
timeouts. Named and overall budgets passed. Both production misses
remain open pending independent review. The initial shard, single-worker
diagnostic and full retry are retained separately. See the
[assignment and review inputs](mutation-review.md#full-storage-assignment-on-753b4dd).
The production decision remains blocked. No hosted dispatch, tag, package
publication or version change was made.

After the evidence refresh, the main checkout passed all eight release
tests. Of 44 combined release and verification contracts, only the
dirty-tree guard failed. The clean storage candidate passed that check.
The default mutation status now reads the 470-operator merged output.
The original 516-operator run remains under
`target/qualification-753b4dd/previous-516/`.

## Phase 126 — independent review handoff

- [x] T601 Add a source-bound, exact-commit GitHub approval check for the two NodeArena misses. Preserve historical scores and reject unapproved P0 misses.
- [ ] T602 Obtain an independent decision using the Phase 126 procedure in mutation-review.md on the final pre-bump PR head. Keep T597, T600 and T589 open until that revision passes the eight-shard dispatch. This decision does not satisfy T580 conversion review.

## Phases 127–129 — candidate verification after the first dispatch

- [x] T603 Replay both reported failures from 52416803712, verify sequence wrap and preserve the previously unreadable opposite metadata slot without weakening the published slot checks.
- [x] T604 Pin cargo-fuzz in both hosted jobs, require ASan, retain independent run artifacts and check regression inputs in lint.
- [x] T605 Bound both scan probes, test forward leaf transitions, share the split bound, and let collapse_root own root eligibility. Keep previous misses as historical results.
- [x] T606 Validate styled Rust diagnostic logs against the full original release assignment's compiler failures. Distinguish automated run markers from human reviews.
- [x] T607 Run fresh candidate proofs, paired comparisons, strict evidence validation, both full test configurations and the new eight-shard mutation assignment.
- [ ] T608 Verify hosted qualification on the final pre-bump SHA. Do not reuse results from b2c67ab or treat local runs as GitHub approvals.

## Phase 130 — B+tree branch ownership

- [x] T609 Demonstrate the old orphan child in Verus. Prove matching index removal, ordered merge from input ranges and both minimum split bounds.
- [x] T610 Check branch publication and routing with clean and defective TLC runs and exercise the production arena for all sibling orders.
- [x] T611 Check post-commit routing, rollback and reopen against ordered data and pinned bbolt. Run the proof and executable checks on the same guarded tree.
- [x] T612 Run bounded production split and root-collapse assertions in Kani, including exact thresholds and one-time retirement.
- [x] T613 Tie every BoltBranch defective configuration to a detected implementation edit and rerun the pristine controls.

## Phase 131 — delete thresholds

- [x] T614 Pin the measured Go/Rust page count difference below 0.1, verify both sides of the equality threshold and preserve the existing split clamp checks.
- [x] T615 Use the raw per-bucket fill for rebalance, update the contract, and refresh affected automated proofs and differential checks.
- [x] T616 Replay ClampRebalance as a TLC counterexample and as an isolated Rust source change with a matching Go assertion.

## Phase 132 — native recovery runner

- [x] T617 Preserve the Apple Silicon launcher and add fail-closed, diskless Linux KVM guests with matching pinned inputs, observations and job dependencies.
- [ ] T618 Run all three fresh guests on the selected hosted runner and check both suites and the invariant witnesses on the dispatched revision.

## Phase 133 — proof scope and executable comparison

- [x] T619 Detect the contradictory split bounds in the Kani inventory and coverage ledger. Pin the declared bounds and check every point against the production split helper.
- [x] T620 Correct the proof scope, link each check to its implementation, and rerun the gated harnesses and both complete suites with the corrected inventory.

## Phase 134 — timing reproducibility

- [x] T621 Reproduce the serial minima failure and demonstrate that a fast sample can hide sustained extra cost.
- [x] T622 Alternate durable edits, check each pair's page count and writes, enforce the same wall-time budget and run both complete suites.

## Phase 135 — second hosted dispatch (52789214471) follow-up

Reference: etcd-io/bbolt v1.4.0 at `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`, candidate `0549062`.
- [x] T623 Bound every strict-mode page read by the real file before allocating (the span comes from an untrusted overflow field; ASan reported a 1 TiB request) and wrap the untrusted meta txid like Go's `txid += 1` instead of panicking. Persist both crash inputs as regressions and replay every regression under an allocator that refuses buffers above 1 GiB.
- [x] T624 Accept any retained meta header after a recovery commit: bbolt validates the meta body, never the inactive page header, so a branch-flagged page 0 opens, commits and reopens identically in Go v1.4.0. Require exactly one rewritten slot, keep the retained slot byte-identical, and model the reopen vote for wrapped txids. Persist the ASan crash as a regression.
- [x] T625 Drop the rust-cache-restored `target/mutants` output before the fresh-shard receipt, and bound both hosted fuzz jobs with a per-target wall-clock cap (`FUZZ_MAX_TOTAL_TIME`, recorded as `budget.max_total_time`) plus explicit job timeouts, so a growing corpus cannot exceed the six-hour runner limit.
- [x] T626 Surface the recovery guest consoles when `capture_native` fails; the hosted Linux job lost them in a temporary directory and the report build then failed with only a stale-manifest symptom.
- [x] T627 Add `release.sh --local` (and `qualification.py --release --local`): an explicit operator decision that skips only the workflow_dispatch receipt, keeps the tag/diff verification, the strict evidence validation and every local gate, and is covered by release contract tests. The default path is unchanged.
- [ ] T628 Re-dispatch the hosted qualification on the revision that contains T623–T627, read the surfaced guest consoles for T618, and either record the receipt or publish through the documented local path by decision.

### Local B+tree review, 2026-12-30

Reference: etcd-io/bbolt v1.4.0 at `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`.
The local release and integrated runs used `7ad56d1`. The disposable
fault edits ran at `c95b82c` with identical implementation, proof and
witness inputs. Only the independent timing test and its specification
changed. Kani was repeated on the final inputs.

| Obligation | Result and limit |
|---|---|
| Parent deletion | A two-key example exposed an orphan in the old Verus model. The corrected model preserves each remaining key and page pair, including the absent-key case. The 24 node-order lemmas contribute to 65 declared proofs. Verus reported 95 verified obligations for the crate. |
| Split and collapse | All 30 Kani harnesses passed without skips. The split test also enumerated 2,048 uniform leaf cases in ordinary Rust and Miri. The collapse harness preserved the symbolic value, invalidated the child handle and freed its page once. |
| Publication and routing | TLC reached 6,113,148 distinct BoltBtree states and 2,448 BoltBranch states. All 82 outcomes matched, comprising 17 clean runs, four inert controls and 61 expected violations. The arena test exercised six cache orders by 64 deletion masks. |
| bbolt deletion policy | With fill 0.05 and 21 deletions the old Rust tree had 25 leaves against Go's 26. Both had 579 visible records. The fixed comparison passed at 0.05, on both sides of the byte threshold and at 0.1. A separate fixture covered rollback, merge, collapse, point lookups, reverse traversal, reopen and Go consistency checks on both freelists. |
| Detection controls | Each of the five BoltBranch edits, the premature rebalance clamp and three incomplete-scan edits caused the designated assertion to fail. All six unmodified controls passed before and after those edits. These outcomes are separate from the full mutation campaign. |

Reproduce using the B+tree review instructions in `verify/README.md`.
The sequence proofs, finite models and executable checks have different
scopes. Arbitrary sequences of durable tree operations and deployment
workloads remain outside these proofs. Human review and hosted candidate
qualification are separate decisions.

### Local release gates for the same inputs

| Check | Observed result |
|---|---|
| Release profile | 714 default and 730 surgery tests passed with zero skips. The release-resume and evidence freshness regressions passed in both. The invariant checker resolved all 16 entries against both suites and TLC. |
| bbolt observations | 297 matching pairs, two per-engine decisions, zero missing and zero unexplained differences. The separate decisions cover freelist cache reset and writer remapping with an older reader. The upstream skipped TestOpen_MetaInitWriteError has a derived permission and retry test. |
| Recovery and concurrency | Three local diskless guests passed 19 cases each. Shuttle ran 4,096 random and 4,096 PCT schedules for each of 12 scenarios with seed 20261208. The reader-pin unit test passed in debug and release. |
| Bounded checks | The integrated run passed Verus, 24 congruence pins, 1,024 property cases, both differential suites at 16 seeds, TLC, Kani and ten ASan fuzz targets at 256 runs each. Local Miri checked 57 cases, including the split domain and branch publication test. |
| Performance | Six budgets passed at `8cb3fb7` with byte-identical performance inputs. Two failures in the previous single-edit timing method are preserved in the local logs. A synthetic sustained slowdown escaped that method and fails the new control. The interleaved edit comparison passed both suites with unchanged thresholds. |
| Packaging | In a disposable archive the release transformation prepared 0.0.2. Both Rust 1.85 checks, the two consumer configurations, the verified Cargo package and the publish dry run passed. The working package remains 0.0.1. |

Both runners passed strict evidence validation with fuzz required. The
integrated refresh retained the contents of all 299 report rows after
decoding. The original timing baseline was left in place. A local pass
does not supply a GitHub dispatch, a human review of the implementation
and conversion ledger, a site qualification or a deployment canary.
Track those independently in T580, T589, T591, T592, T608 and T618.

### Local follow-up on 2026-12-30

- T583 local nightly budget passed on `7ad56d1` with seed 20261208. All
  twelve scenarios completed 8,192 random and 8,192 PCT schedules each.
  Both reader-pin profiles, commit ordering, power failure and the
  64-seed differential replay passed. Hosted nightly execution remains open.
- T607 local checks passed. The new eight-shard assignment on `c95b82c`
  caught 428 of 428 viable operators, including 90 of 90 named operators.
  All 37 compiler failures passed individual source and diagnostic checks.
  See `mutation-review.md` for the eight receipts and their revision scope.
- T608 remains open. The complete default and surgery suites, strict
  validator and 16 invariant mappings passed again at `8742d25`. No
  hosted decision or human approval is inferred from those results.
