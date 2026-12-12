# Hidden-State and Transition Inventory (FR-047 / SC-021)

**Status**: Authoritative inventory of every hidden-state domain in the
boltdb-rs foundation. Satisfies FR-047 (hidden-state enumeration) and SC-021
(100% coverage of every domain by at least one executable test, formal proof,
or TLA+ invariant).

**Scope**: every domain whose state is not directly visible through the public
API but whose transitions affect durability, safety, or compatibility. Each row
names the owning module/type, the legal transitions, the invariants, the
observable public or file-format effect, the compatibility boundary, and the
owning verification artifact (test, formal proof, or TLA+ invariant).

**Maintenance**: any new hidden-state domain MUST be added here before the
slice is accepted. The validation test `tests/hidden_state_inventory.rs`
parses this file and enforces the coverage rules.

---

## Table

| ID | Domain | Owner (module / type) | Legal transitions | Invariants | Observable public / file effect | Compatibility boundary | Owning verification artifact | Source refs |
|---|---|---|---|---|---|---|---|---|
| HS-01 | Transaction open/active/committing/completed state and txid | `src/tx.rs` / `RawTx`, `TxState` | `begin_read → active_readonly`; `begin_write → active_writable`; `active_writable → committing → committed`; `active_* → rolled_back` (rollback/drop); `committing → failed` (pre-meta failure) | txid monotonically increases per writable begin (`meta.inc_txid`); exactly one writer at a time; drop of unclosed tx rolls back (FR-039); closed handles reject further ops (`TxClosed`) | `Tx::id` returns the txid; `commit`/`rollback` consume the handle; stale handles return `TxClosed` | Public API contract (api-contract §4); file-format meta txid parity | `verify/formal/src/tx_state_verify.rs` (Verus lifecycle model); `verify/formal/kani/tx_state.rs` (bounded tx stats); `src/formal_pin.rs` managed/manual lifecycle pins; `tests/transaction.rs` commit/rollback/drop suites; `verify/specs/Bolt.tla` `txActive` variable | `src/tx.rs:RawTx`, `src/tx.rs:TxState`, `src/common/meta.rs:Meta::inc_txid` |
| HS-02 | Writer serialization | `src/db.rs` / `RawDB::rwlock`, `RawTx::writer_guard` | `unlocked → locked` (begin_writable/update/batch); `locked → unlocked` (commit/rollback/drop) | At most one writable tx holds the writer lock; readers never take it; lock is an `Arc<Mutex<()>>` with `ArcMutexGuard` (no transmuted lifetimes) | `begin_writable` blocks until the writer is free; `update` serializes writers; `batch` coalesces under the same lock | Public API concurrency contract (api-contract §5); FR-032 lock ordering | `tests/concurrency.rs:mixed_bucket_lifecycle_and_record_writes_do_not_deadlock`; `fuzz/fuzz_targets/writer_serialization.rs`; `verify/specs/Bolt.tla` `held`/`Resources` writer resource | `src/db.rs:RawDB::rwlock`, `src/tx.rs:RawTx::writer_guard` |
| HS-03 | Node-arena slots and generations | `src/node.rs` / `NodeArena`, `NodeSlot`, `NodeId` | `empty → occupied` (insert); `occupied → empty` (release/remove); generation increments on release | `NodeId` generation detects stale handles after release; out-of-bounds index rejected; free-list reuse bumps generation | Arena node count visible via `NodeArena::len`; stale handle access returns `Error::Invalid` | Internal arena contract; FR-031 arena ownership | `verify/formal/kani/node_arena.rs` (stale_handle_is_rejected_after_release, out_of_bounds_handle_is_rejected); `verify/formal/src/node_arena_verify.rs` (Verus); `src/node.rs` unit tests | `src/node.rs:NodeArena`, `src/node.rs:NodeId`, `src/node.rs:NodeSlot` |
| HS-04 | Dirty/spilled/unbalanced node flags | `src/node.rs` / `Node` | `clean → dirty` (put/delete); `dirty → spilled` (commit spill); `dirty → unbalanced` (delete triggers rebalance); `unbalanced → clean` (rebalance completes) | A node is spilled at most once per commit; unbalanced nodes are rebalanced before spill; children spill before parents | Commit writes dirty nodes to new pages; rebalance changes page layout; spilled nodes become clean | File-format page layout (FR-005); B+tree structure | `tests/btree_engine.rs` split/rebalance/depth tests; `tests/btree_model.rs:random_10k_ops_match_model_and_reopen`; `fuzz/fuzz_targets/kv_model.rs`; `verify/formal/src/node_order_verify.rs` split/merge partition proofs | `src/node.rs:Node::{spilled, unbalanced}`, `src/tx.rs` commit spill path |
| HS-05 | Parent/child NodeId structure | `src/node.rs` / `Node::parent`, `Node::children` | `parent: None → Some(id)` (adopt into tree); `parent: Some(id) → None` (detach/root); `children: [] → [id...]` (split); `children: [id...] → []` (merge) | Parent-child edges form a tree; root has `parent = None`; children list matches parent's separator keys; adopt releases child from old parent | Tree structure determines page layout after spill; root split propagates new bucket root | B+tree structure (FR-011); file-format branch/leaf layout | `verify/formal/src/node_order_verify.rs` (NodeModel split/merge); `verify/formal/kani/node_arena.rs:live_handle_adopt_releases_child`; `tests/btree_engine.rs` | `src/node.rs:Node::{parent, children}`, `src/node.rs:NodeArena::adopt` |
| HS-06 | Bucket path registry, roots, node caches, inline pages, sequences | `src/tx.rs` / `RawBucket`, `RawTx::trees` | `root: 0 → pgid` (first spill of inline bucket); `root: pgid → 0` (delete); `root_node: None → Some(id)` (materialize); `sequence: n → n+1` (next_sequence) | Each bucket path has one `RawBucket`; `root = 0` means inline (no page); `root_node` overrides page-id cache for inline buckets; sequence is monotonic per bucket | `Bucket::root` determines page layout; `next_sequence` returns incrementing u64; inline buckets stored in leaf value | File-format bucket header (FR-011); public API sequence contract | `tests/transaction.rs` sequence tests; `tests/btree_model.rs` nested bucket model; `fuzz/fuzz_targets/nested_bucket_model.rs`; `verify/formal/kani/bucket_header.rs`; `verify/formal/src/bucket_verify.rs` | `src/tx.rs:RawBucket`, `src/tx.rs:RawTx::trees`, `src/common/bucket.rs:InBucket` |
| HS-07 | Cursor stacks and stale handles | `src/cursor.rs` / `RawCursor`, `ElemRef`, `Cursor` | `stack: None → Some(frames)` (first movement); `stack: Some → None` (tx close); `deleted: false → true` (cursor close) | Cursor stack frames are `ElemRef::Node` or `ElemRef::Mapped`; stale cursors (after tx close) return `TxClosed`; cursor clone copies stack | `Cursor::first/last/next/prev` return `Option<Entry>`; stale cursor returns `TxClosed`; nested bucket entries have `value = None` | Public API cursor contract (api-contract §6); FR-039 handle lifetime | `tests/cursor_contract.rs`; `fuzz/fuzz_targets/cursor_order.rs`; `tests/transaction.rs` stale-handle tests | `src/cursor.rs:RawCursor`, `src/cursor.rs:ElemRef`, `src/cursor.rs:Cursor` |
| HS-08 | Freelist allocated/pending/released state and reader pins | `src/freelist.rs` / `Freelist`, `TxPending`, `FreelistSnapshot` | `free → pending[txid]` (commit free); `pending[txid] → released` (next writable begin, older than earliest reader); `free → allocated` (allocate); `allocated → pending[txid]` (free during tx) | `free ∩ pending = {}`; live pages never allocated twice; reader pins block release of pinned generations; `readonly_txids` tracks open read txids | Freelist page encodes free+pending ids; `pending[txid]` visible in freelist page; reader pins delay release | File-format freelist page (FR-004); FR-039 reader pin; T069/T070/T071 release model | `src/freelist.rs:reader_pin_blocks_release`; `src/freelist.rs:restore_recovers_pre_commit_state`; `src/freelist.rs:release_pending_pages_extent_between_readers`; `fuzz/fuzz_targets/freelist_churn.rs`; `verify/formal/src/freelist_verify.rs`; `verify/specs/Bolt.tla` `NoReuseOfPinned`/`FreelistDisjoint` | `src/freelist.rs:Freelist`, `src/freelist.rs:TxPending`, `src/freelist.rs:FreelistSnapshot` |
| HS-09 | Page allocation, old-page release, overflow spans | `src/tx.rs` / `RawTx::alloc`, `src/freelist.rs` | `pgid: free → allocated` (alloc); `pgid: allocated → free` (commit free into pending); overflow spans freed as a unit from on-disk header | Allocation reuses free pages before extending high-water mark; overflow spans come from on-disk header, not recomputed sizes; freed pages are unreachable from live buckets | `datasz` grows when high-water mark extends; old pages become pending; overflow spans are freed atomically | File-format page layout (FR-005); overflow encoding | `tests/file_format.rs`; `tests/recovery.rs`; `fuzz/fuzz_targets/durable_reopen.rs`; `verify/formal/kani/page_format.rs`; `verify/formal/src/page_verify.rs` | `src/tx.rs:RawTx::alloc`, `src/freelist.rs:Freelist::allocate`, `src/common/page.rs` overflow encoding |
| HS-10 | Metadata A/B selection and atomic publication | `src/common/meta.rs` / `Meta`, `src/db.rs` meta0/meta1 | `meta0 valid, meta1 invalid → select meta0`; `meta0 invalid, meta1 valid → select meta1`; `both valid → select max txid`; `both invalid → Error::Invalid` | Selected meta has highest valid txid; txid parity selects slot (`txid % 2 = slot`); checksum validates integrity; magic/version/page-size match | Open selects the current meta; commit writes the alternate meta; torn write leaves one valid meta; recovery selects the valid one | File-format meta layout (FR-003); FR-019 recovery; compatibility with bbolt v1.4.0 | `src/common/meta.rs` selection units; `tests/recovery.rs` one-copy/high-water tests; `tests/platform_parity.rs:dual_meta_version_and_checksum_errors_are_reference_exact`; `verify/formal/kani/meta_format.rs`; `verify/specs/Bolt.tla` `MetaParity`/`CurIsMax` | `src/common/meta.rs:Meta`, `src/db.rs:RawDB::{meta0, meta1}` |
| HS-11 | Current vs transaction-owned mapping snapshots | `src/db.rs` / `MappingSnapshot`, `RawDB::current_mapping`, `RawTx::mapping_snapshot` | `current_mapping: None → Some(snapshot)` (open/remap); `Some(old) → Some(new)` (remap); tx captures clone at begin; tx retains clone for lifetime | Reader tx owns its snapshot for `'tx`; remap constructs replacement before metadata publication; remap failure aborts before publication; old readers retain old snapshot; no per-record allocation from mapping | `get`/cursor reads decode from tx-owned snapshot; remap is non-blocking for readers; mapping failure returns actionable error | Public API zero-copy contract (FR-033/FR-043); FR-045 mapping boundary | `tests/zero_copy_read.rs:mapped_cursor_makes_no_per_record_allocation_after_setup`; `src/db.rs:failed_commit_mapping_preserves_last_committed_state`; `tests/platform_parity.rs:open_mapping_construction_failure_is_actionable_io`; `src/common/page.rs` mapped codec units | `src/db.rs:MappingSnapshot`, `src/db.rs:RawDB::current_mapping`, `src/tx.rs:RawTx::mapping_snapshot` |
| HS-12 | Commit/rollback failure restoration | `src/tx.rs` / `RawTx::commit`, `RawTx::rollback`, `src/freelist.rs` / `FreelistSnapshot` | `pre-commit → commit_in_progress → committed` (success); `pre-commit → commit_in_progress → failed → restored` (pre-meta failure); `active → rolled_back` (rollback/drop) | Pre-commit freelist snapshot enables restoration; failure before meta write restores pre-commit state; after meta sync, new generation is authoritative; rollback discards arena nodes and releases writer | Commit either fully persists or leaves prior generation intact; rollback discards all changes; `TxClosed` after commit/rollback | File-format durability (FR-019); public API commit/rollback contract | `src/freelist.rs:restore_recovers_pre_commit_state`; `tests/transaction.rs` commit/rollback suites; `tests/recovery.rs`; `fuzz/fuzz_targets/malformed_file_recovery.rs`; `verify/formal/src/tx_state_verify.rs` commit/rollback proofs; `verify/specs/Bolt.tla` atomic commit/rollback | `src/tx.rs:RawTx::commit`, `src/tx.rs:RawTx::rollback`, `src/freelist.rs:FreelistSnapshot` |

---

## Coverage statement

Every row in the table above names at least one FR/API/file-format requirement
and at least one existing executable artifact (test, formal proof, or TLA+
invariant). The validation test `tests/hidden_state_inventory.rs` enforces:

- All 12 domains are present (HS-01 through HS-12).
- Every row ID is unique.
- Every required column is non-empty.
- Every row names at least one FR/API/file-format requirement.
- Every row names at least one existing executable/proof/TLA artifact path or
  named test/proof.
- No placeholder text (TODO, TBD, placeholder, etc.).

SC-021 coverage is 100%: every hidden-state domain has at least one owning
verification artifact.

---

## Cross-references

- [`data-model.md`](data-model.md) — durable and runtime state entities.
- [`docs/arch.md`](../../../docs/arch.md) — internal architecture and module
  ownership.
- [`verify/formal/src/`](../../../verify/formal/src/) — Verus proofs.
- [`verify/formal/kani/`](../../../verify/formal/kani/) — Kani bounded harnesses.
- [`verify/specs/Bolt.tla`](../../../verify/specs/Bolt.tla) — TLA+ commit
  protocol model.
- [`tests/`](../../../tests/) — integration and property tests.
- [`fuzz/fuzz_targets/`](../../../fuzz/fuzz_targets/) — structured fuzz targets.
