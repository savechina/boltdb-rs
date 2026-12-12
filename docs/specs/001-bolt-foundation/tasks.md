# Tasks: Bolt Foundation Port

**Input**: Design documents from `docs/specs/001-bolt-foundation/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, api-contract.md (§13 reuse inventory)

**Tests**: REQUIRED — the spec (FR-021/023/025/026) and constitution V mandate test-first. Write each test and confirm it FAILS before its implementation task.

**Organization**: Tasks are grouped by user story (US1–US4) so each story is independently implementable and testable. Reuse is selective per `api-contract.md §13` (keep layouts, repair algorithms, replace unsound ownership/surface).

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
- [X] T002 Wire `bytemuck` derive; replace `once_cell`→`std::sync::OnceLock` and `memoffset`→`core::mem::offset_of!` in Cargo.toml, src/common/types.rs, src/common/meta.rs (bytes/log RETAINED and used per user 2026-12-02: BytesMut page buffer + log diagnostics)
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
- [X] T012 [P] Implement `bytemuck` `Pod`/`Zeroable` durable structs (PageHeader/BranchElement/LeafElement/BucketHeader/Meta) with bounds/alignment-checked decode, `pos`-correct key/value, freelist overflow count/ids, and unit tests in src/common/page.rs, src/common/meta.rs, src/common/bucket.rs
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
- [X] T047 [US3] Implement `Tx::move_bucket` as the ONLY public bucket-move operation (internal move logic in src/bucket.rs) with transaction-level validation (same-DB/same-bucket/destination-conflict/wrong-kind errors, `None` root addressing, both-`None` → SameBuckets); do NOT expose `Bucket::move_bucket` (FR-035) in src/tx.rs, src/bucket.rs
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
- [X] T072 FR-033 mmap-backed committed reads: `load_node`/`read_meta`/`read_snapshot` copy from the immutable mapping under the dataref lock (file fallback), remap with bbolt grow/mmapSize rounding when the high-water mark outgrows the mapping, honor `initial_mmap_size`; growth + concurrent reader/writer tests in tests/concurrency.rs (targets src/db.rs)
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
- [X] T104 [US1] (P5b, gated perf) Zero-copy page-borrow read path holding the dataref read-guard for the tx lifetime so remap cannot invalidate borrows in src/db.rs, src/cursor.rs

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

- [X] T248 Reconcile the dependency source of truth for `bytes`, `fnv`, and `bytemuck`: either add concrete production/test use or record an explicit approved retention rationale, then update `Cargo.toml`, `plan.md`, `research.md`, `docs/arch.md`, T221, T236, and the FR-039 feature-to-crate matrix so they match the committed dependency set (contradicts). Resolved by explicit user decision: retain all three as manual-code/future-use dependencies, not active codec paths; `bytemuck` derives remain prohibited.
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
- [X] T271 Amend FR-010/FR-035 and `api-contract.md` to record the intentional `Bucket::move_bucket` omission as a compatibility boundary, keeping `Tx::move_bucket` as the only public move surface per AF-002.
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
- [X] T285 Add a Go→Rust migration guide (`docs/migration.md`) covering the API difference table (`Bucket::move_bucket` omission, `get -> Option<&[u8]>`, `write_to -> Result<()>`, excluded admin surface), `no_sync`/`no_grow_sync` durability semantics, and operation-context error messages; link it from `README.md` and `docs/getting-started.md` per FR-020/FR-028/DX review (PF-02). Added `docs/migration.md` and linked it from README/getting-started/architecture/layout docs.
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
