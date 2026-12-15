# bbolt v1.4.0 Engine Feature Map and Rust Port Coverage

**Status**: Informative coverage inventory (not a parity claim beyond the pinned surface)  
**Reference**: etcd-io/bbolt v1.4.0 @ `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`  
**Spec**: [spec.md](../spec.md)  
**Parity matrix**: [../parity-matrix.md](../parity-matrix.md)  
**Main-branch non-claim**: [main-scope-gap-analysis.md](main-scope-gap-analysis.md)

## 1. Legend

| Mark | Meaning |
|---|---|
| ✅ | Implemented and covered by an executable test/proof in this repository |
| ◐ | Represented by a broader test, a documented bounded deviation, or a partial implementation |
| ⚠ | Open gap with a task in `tasks.md` |
| ✗ | Intentionally excluded by FR-010 |

The map is a navigation aid. `parity-matrix.md` remains the authoritative
282-row Go-entry-point classification; the conversion ledger remains the
authoritative machine-readable evidence.

## 2. Database lifecycle and options

| bbolt v1.4.0 feature | Rust surface | FR/SC | Evidence | Status |
|---|---|---|---|---|
| `Open(path, mode, options)` | `DB::open`, `DB::open_with` | FR-001, FR-002 | `tests/file_format.rs`, `tests/recovery.rs` | ✅ |
| `DB.Close` | `DB::close` | FR-039 | `tests/transaction.rs`, `tests/concurrency.rs` | ✅ waits for active tx and syncs (T259/T288) |
| `DB.Sync` | `DB::sync` | FR-004 | `tests/options.rs` | ✅ |
| `DB.Path` | `DB::path` | FR-010 | `tests/api_contract.rs` | ✅ |
| `DB.IsReadOnly` | `DB::is_read_only` | FR-005 | `tests/options.rs` | ✅ |
| `DB.Stats` | `DB::stats` | FR-038, SC-015 | `tests/api_parity.rs`, `tests/transaction.rs:db_stats_empty_freelist_inuse_is_zero` | ✅ empty freelist matches Go; non-empty `freelist_inuse` estimate remains documented in parity matrix |
| `DB.Batch` | `DB::batch` | FR-037 | `tests/batch.rs` | ✅ |
| `DB.Update` / `DB.View` | `DB::update` / `DB::view` | FR-005, FR-006 | `tests/transaction.rs` | ✅ |
| `DB.Begin(writable)` | `DB::begin` / `DB::begin_writable` | FR-005 | `tests/transaction.rs` | ✅ |
| `Options.Timeout` | `Options::timeout` | FR-014 | `tests/platform_parity.rs` | ✅ |
| `Options.NoGrowSync` | `Options::no_grow_sync` | FR-015 | `tests/options.rs`, `src/db.rs` failure injection | ✅ growth-path failure proof (T260) |
| `Options.NoFreelistSync` | `Options::no_freelist_sync` | FR-016 | `tests/options.rs` | ✅ |
| `Options.PreLoadFreelist` | `Options::pre_load_freelist` | FR-016 | `tests/options.rs` | ✅ |
| `Options.FreelistType` | `Options::freelist_type` | FR-016 | `tests/durability_parity.rs` | ✅ |
| `Options.ReadOnly` | `Options::read_only` | FR-005 | `tests/options.rs` | ✅ |
| `Options.MmapFlags` | `Options::mmap_flags` | FR-046 | `tests/options.rs` | ◐ flag effect only best-effort (T276) |
| `Options.InitialMmapSize` | `Options::initial_mmap_size` | FR-043 | `tests/options.rs`, `tests/zero_copy_read.rs` | ✅ |
| `Options.PageSize` | `Options::page_size` | FR-002 | `tests/file_format.rs` | ✅ |
| `Options.NoSync` | `Options::no_sync`, `DB::set_no_sync` | FR-015 | `tests/options.rs` | ✅ |
| `Options.OpenFile` | not exposed | FR-010 | excluded test hook | ✗ |
| `Options.Mlock` | `Options::mlock` | FR-043 | `tests/options.rs` | ✅ |
| `Options.Logger` | not exposed | FR-010 | excluded pluggable logging | ✗ |
| `DB.Info`, `DB.GoString`, `DB.String`, `DB.Logger` | not exposed | FR-010 | excluded diagnostic surface | ✗ |
| `DB.SetOptions`, `Must*`, `Fill`, `CopyTempFile` | not exposed | FR-010 | excluded test helpers | ✗ |

## 3. Transactions

| bbolt v1.4.0 feature | Rust surface | FR/SC | Evidence | Status |
|---|---|---|---|---|
| `Tx.Commit` | `Tx::commit` | FR-008 | `tests/transaction.rs` | ✅ |
| `Tx.Rollback` | `Tx::rollback` | FR-019 | `tests/transaction.rs` | ✅ |
| `Tx.Bucket` | `Tx::bucket` | FR-011 | `tests/api_contract.rs` | ✅ |
| `Tx.CreateBucket` | `Tx::create_bucket` | FR-011 | `tests/api_contract.rs` | ✅ |
| `Tx.CreateBucketIfNotExists` | `Tx::create_bucket_if_not_exists` | FR-011 | `tests/transaction.rs` | ✅ |
| `Tx.DeleteBucket` | `Tx::delete_bucket` | FR-011 | `tests/transaction.rs` | ✅ |
| `Tx.MoveBucket` | `Tx::move_bucket` | FR-035 | `tests/transaction.rs` | ✅ |
| `Tx.ForEach` | `Tx::for_each` | FR-012 | `tests/transaction.rs` | ✅ |
| `Tx.Cursor` | `Tx::cursor` | FR-012 | `tests/cursor_contract.rs` | ✅ |
| `Tx.Stats` | `Tx::stats` | FR-038, SC-015 | `tests/api_parity.rs`, `tests/transaction.rs:tx_stats_count_rebalance_and_split_like_the_reference` | ✅ |
| `Tx.DB`, `Tx.ID` | `Tx::db`, `Tx::id` | FR-010 | `tests/api_contract.rs` | ✅ |
| `Tx.WriteTo` | `Tx::write_to` | FR-036 | `tests/api_parity.rs`, `tests/interop.rs` | ◐ returns `Result<()>` not a count (AF-017) |
| `Tx.CopyFile` | `Tx::copy_file` | FR-036 | `tests/transaction.rs`, `tests/interop.rs` | ◐ no file-mode parameter (AF-017) |
| `Tx.OnCommit` | `Tx::on_commit` | FR-020 | `tests/transaction.rs` | ✅ |
| `Tx.Check`, `Tx.Page`, `Tx.Inspect` | not exposed | FR-010 | excluded diagnostic surface | ✗ |

## 4. Buckets

| bbolt v1.4.0 feature | Rust surface | FR/SC | Evidence | Status |
|---|---|---|---|---|
| `Bucket.Bucket` | `Bucket::bucket` | FR-011 | `tests/transaction.rs` | ✅ |
| `Bucket.CreateBucket` | `Bucket::create_bucket` | FR-011 | `tests/transaction.rs` | ✅ |
| `Bucket.CreateBucketIfNotExists` | `Bucket::create_bucket_if_not_exists` | FR-011 | `tests/transaction.rs` | ✅ |
| `Bucket.DeleteBucket` | `Bucket::delete_bucket` | FR-011 | `tests/transaction.rs` | ✅ |
| `Bucket.Get` | `Bucket::get` | FR-009 | `tests/transaction.rs` | ✅ |
| `Bucket.Put` | `Bucket::put` | FR-009 | `tests/transaction.rs` | ✅ |
| `Bucket.Delete` | `Bucket::delete` | FR-009 | `tests/transaction.rs` | ✅ |
| `Bucket.ForEach` | `Bucket::for_each` | FR-012 | `tests/transaction.rs` | ✅ |
| `Bucket.ForEachBucket` | `Bucket::for_each_bucket` | FR-012 | `tests/transaction.rs` | ◐ callback also passes the bucket handle (documented superset) |
| `Bucket.Cursor` | `Bucket::cursor` | FR-012 | `tests/cursor_contract.rs` | ✅ |
| `Bucket.Sequence` / `SetSequence` | `Bucket::sequence` / `set_sequence` | FR-035 | `tests/transaction.rs` | ✅ |
| `Bucket.NextSequence` | `Bucket::next_sequence` | FR-035 | `tests/transaction.rs:next_sequence_wraps_at_u64_max_like_the_reference` | ✅ |
| `Bucket.Stats` | `Bucket::stats` | FR-038, FR-020, SC-015 | `tests/transaction.rs:bucket_stats_match_reference_table`, `tests/interop.rs:bucket_stats_match_go_on_both_implementations_files` | ✅ committed pages match Go `Bucket.Stats`; writable staged edits remain the documented deviation |
| `Bucket.Tx`, `Bucket.Writable` | `Bucket::tx`, `Bucket::is_writable` | FR-010 | `tests/api_contract.rs` | ✅ |
| `Bucket.MoveBucket` | not exposed (single `Tx::move_bucket` surface) | FR-035 | documented intentional omission (AF-002) | ✗ |
| `Bucket.Root` | not exposed | FR-010 | excluded page-level surface | ✗ |
| `Bucket.FillPercent` | not exposed | FR-010 | excluded tuning surface | ✗ |
| `Bucket.Inspect` | not exposed | FR-010 | excluded diagnostic surface | ✗ |

## 5. Cursors

| bbolt v1.4.0 feature | Rust surface | FR/SC | Evidence | Status |
|---|---|---|---|---|
| `Cursor.Bucket` | `Cursor::bucket` | FR-012 | `tests/cursor_contract.rs` | ✅ |
| `Cursor.First` / `Last` | `Cursor::first` / `last` | FR-012 | `tests/cursor_contract.rs` | ✅ |
| `Cursor.Next` / `Prev` | `Cursor::next` / `prev` | FR-012 | `tests/cursor_contract.rs` | ✅ |
| `Cursor.Seek` | `Cursor::seek` | FR-012 | `tests/cursor_contract.rs` | ✅ |
| `Cursor.Delete` | `Cursor::delete` | FR-009 | `tests/cursor_contract.rs` | ✅ |

## 6. Statistics

| bbolt v1.4.0 feature | Rust surface | FR/SC | Evidence | Status |
|---|---|---|---|---|
| `Stats` gauges/counters | `Stats` + `difference` | FR-038 | `tests/api_parity.rs` | ✅ |
| `TxStats` counters | `TxStats` + `difference` | FR-038, SC-015 | `tests/api_parity.rs`, `tests/transaction.rs:tx_stats_count_rebalance_and_split_like_the_reference` | ✅ |
| `TxStats.Rebalance` / `RebalanceTime` / `Split` | counted like `node.rebalance()`/`splitTwo` | FR-038, SC-015 | `tests/transaction.rs:tx_stats_count_rebalance_and_split_like_the_reference` | ✅ D6 exclusion retired by CD-3 |
| `BucketStats` | `BucketStats` + `add` | FR-038 | `tests/transaction.rs` | ✅ |
| `BucketStats.InlineBucketInuse` | `inline_bucket_inuse` | FR-038 | `tests/transaction.rs` | ✅ |

## 7. Error taxonomy

| bbolt error | Rust variant | Status |
|---|---|---|
| `ErrBucketNotFound` | `Error::BucketNotFound` | ✅ |
| `ErrBucketExists` | `Error::BucketExists` | ✅ |
| `ErrBucketNameRequired` | `Error::BucketNameRequired` | ✅ |
| `ErrKeyRequired` | `Error::KeyRequired` | ✅ |
| `ErrKeyTooLarge` | `Error::KeyTooLarge` | ✅ |
| `ErrValueTooLarge` | `Error::ValueTooLarge` | ✅ |
| `ErrIncompatibleValue` | `Error::IncompatibleValue` | ✅ |
| `ErrTxClosed` | `Error::TxClosed` | ✅ |
| `ErrTxNotWritable` | `Error::TxNotWritable` | ✅ |
| `ErrDifferentDB` | `Error::DifferentDB` | ✅ |
| `ErrSameBuckets` | `Error::SameBuckets` | ✅ |
| `ErrTimeout` | `Error::Timeout` | ✅ |
| `ErrReadOnly` (database) | `Error::DatabaseReadOnly` | ✅ |
| `ErrDatabaseNotOpen` | `Error::DatabaseNotOpen` | ✅ |
| `ErrInvalid` / `ErrVersionMismatch` / `ErrChecksum` | `Error::Invalid` / `VersionMismatch` / `Checksum` | ✅ |
| `ErrInvalidMapping` | `Error::InvalidMapping` | ✅ |
| `ErrFreePagesNotLoaded` | not exposed; `Tx.Page` surface excluded by FR-010 | ◐ documented exclusion (T275) |
| `ErrUnsupportedPlatform` | `Error::UnsupportedPlatform` | ✅ |

## 8. Durable format and engine internals

| Feature | Rust owner | FR/SC | Evidence | Status |
|---|---|---|---|---|
| Meta pages, magic/version/checksum, dual-slot selection | `src/common/meta.rs`, `src/db.rs` | FR-001..FR-003 | `tests/recovery.rs`, `verify/formal/kani/meta_format.rs` | ✅ |
| Page header, leaf/branch elements, flags, overflow spans | `src/common/page.rs` | FR-002 | `tests/file_format.rs`, Kani `page_format` | ✅ |
| Inline buckets and 16-byte bucket header | `src/common/bucket.rs` | FR-011 | `tests/transaction.rs`, Kani `bucket_header` | ✅ |
| Freelist array/hashmap encodings | `src/freelist.rs` | FR-004, FR-016 | `tests/durability_parity.rs`, Kani `freelist_format` | ✅ |
| Copy-on-write page allocation, pending/free transitions | `src/freelist.rs`, `src/db.rs` | FR-004, FR-019 | `tests/transaction.rs`, TLA+ `ReleasePending` | ✅ |
| Node split/rebalance/spill | `src/node.rs`, `src/tx.rs` | FR-026 | `tests/btree_model.rs`, `tests/btree_engine.rs`, TLA+ split/merge/rebalance/spill | ✅ |
| Cursor search/stack | `src/cursor.rs` | FR-012 | `tests/cursor_contract.rs`, `tests/btree_model.rs` | ✅ |
| Sequence persistence | `src/tx.rs`, `src/bucket.rs` | FR-035 | `tests/transaction.rs` | ✅ |
| `write_to` / `copy_file` output | `src/tx.rs` | FR-036 | `tests/api_parity.rs`, `tests/interop.rs` | ✅ |
| No-freelist-sync scan reconstruction | `src/db.rs`, `src/freelist.rs` | FR-016 | `tests/options.rs` | ✅ |

## 9. Concurrency and locking

| Feature | Rust owner | FR/SC | Evidence | Status |
|---|---|---|---|---|
| Single writer / many readers | `src/db.rs`, `src/tx.rs` | FR-006 | `tests/concurrency.rs` | ✅ |
| Reader mapping snapshots, non-blocking remap | `src/db.rs` | FR-007, FR-043 | `tests/zero_copy_read.rs`, TLA+ `Remap` | ✅ |
| `RawDB.meta_lock` (bbolt `metalock`) | `src/db.rs` | FR-007, FR-043, FR-055 | `tests/deterministic_simulation.rs:pending_release_waits_for_an_in_flight_reader_begin`, `tests/deterministic_simulation.rs:reader_pin_is_atomic_with_snapshot_under_writer_release`, TLA+ `PinWithSnapshot` | ✅ |
| Fixed lock order | `src/db.rs`, `src/tx.rs` | FR-032 | `tests/concurrency.rs`, TLA+ `FixedLockOrder` | ✅ |
| Batch coalescing/retry | `src/db.rs` | FR-037 | `tests/batch.rs` | ✅ |
| Cross-process file lock + timeout | `src/db.rs`, `src/os.rs` | FR-014 | `tests/concurrency.rs:cross_process_lock_is_real` | ✅ child-process flock test (T261) |
| `DB::close` waits for active transactions | `src/db.rs` | FR-039 | `tests/transaction.rs`, `tests/concurrency.rs` | ✅ (T259) |
| Shuttle deterministic schedules | `tests/deterministic_simulation.rs` | FR-055 | inline + integrated gate | ✅ |
| Fork-based ffs | none | FR-055 | amended: deferred, not retained | ✗ |

## 10. Recovery

| Feature | Rust owner | FR/SC | Evidence | Status |
|---|---|---|---|---|
| Highest-valid meta selection (parity-free) | `src/common/meta.rs` | FR-003 | `tests/recovery.rs`, TLA+ `SelectionHighestValid` | ✅ |
| Single-valid-meta recovery | `src/db.rs` | FR-003 | `tests/recovery.rs` | ✅ |
| Torn/invalid meta rejection | `src/common/meta.rs` | FR-002, FR-015 | `tests/recovery.rs` (checksum-valid invalid root/freelist ids), `src/common/meta.rs` write rejection | ✅ (T295) |
| Freelist reconstruction after no-sync | `src/freelist.rs` | FR-016 | `tests/options.rs` | ✅ |
| Interrupted commit / ENOSPC / fsync failure | `src/db.rs` | FR-015, FR-046 | `tests/api_parity.rs`, `tests/recovery.rs`, `src/db.rs` unit tests | ✅ (T260) |

## 11. Excluded administrative/diagnostic surface (FR-010)

`Tx.Check`, `Tx.Page`, `Tx.Inspect`, `Bucket.Inspect`, `Bucket.Root`,
`Bucket.FillPercent`, `DB.Info`, `DB.Logger`, `Options.Logger`,
`Options.OpenFile`, compaction, CLI, surgery, repair, page dump, and
pluggable logging are intentionally excluded. Every excluded parity-matrix row
cites FR-010; see [main-scope-gap-analysis.md](main-scope-gap-analysis.md) for
the separate `main`-branch non-claim.

## 12. TLA+ model coverage

`verify/specs/BoltCommon.tla`, `BoltCommit.tla`, and `BoltBtree.tla` couple the
commit protocol with B+tree state, free pages, reader pins, and the hidden state
named by FR-049. `verify/specs/outcomes.json` declares the clean/defective
outcome matrix (ERF-001–ERF-009) enforced by `scripts/verify.sh tla`.

| Model action / invariant | Covers | Status |
|---|---|---|
| `BeginRead`, `EndRead`, `PinWithSnapshot` | Reader snapshot and atomic pin | ✅ |
| `CommitSuccess`, `CommitFailure`, `CommitResizeFailure`, `Rollback` | Atomic commit, torn meta, resize failure, rollback | ✅ |
| `MetaNeverAheadOfData`, `DataSyncLost`, `NoDataSync` | Pre-meta data sync ordering | ✅ |
| `SelectionHighestValid`, `MetaSlotFollowsParity`, `NoReuseOfPinned` | Highest valid meta, non-active slot, freelist pinning | ✅ |
| `Remap`, `ReleasePending`, `BatchQueue`, `BatchCommit`, `BatchRetry` | Remap, pending release, batch retry | ✅ |
| `FixedLockOrder`, `HandlePinned`, `ClosedHandlesDisabled`, `CloseRequiresIdle` | Lock order, handles, close/reopen | ✅ |
| `PutKey`, `DeleteKey`, `SplitNode`, `MergeNodes`, `RemoveEmptyNode`, `CollapseRoot`, `SpillNode`, `PublishTree` | Coupled B+tree mutation and publication | ✅ bounded (≤6 keys, ≤12 pages, 2 levels) |
| `OrderedLeaves`, `SeparatorIsFirstChild`, `ReachableEqualsStaged`, `NoPageZeroReference`, `LiveFreeDisjoint`, `FreedExactlyOnce`, `MergedPairAdjacent` | Tree ordering, reachability, page freeing | ✅ |
| Defect matrix (`SiblingByAccessOrder`, `SurvivorNotRewritten`, `PlaceholderSeparator`, `PagesDroppedOnRemove`, `FreeFromStaleSnapshot`, `NoDataSync`, `PinAfterSnapshot`) | Non-vacuity for ERF-001–ERF-009 | ✅ `outcomes.json` |

**Not modeled** (owned by other layers): cross-process lock timeout, sequence
wrap, nested-bucket hierarchy and `move_bucket`, inline↔page bucket
transitions, cursor traversal, txid wrap, `no_sync`/`no_grow_sync` durability
boundaries, and statistics accounting. These are covered by
integration/fuzz/DST/Kani/Verus and the named Phase 38 regressions.

## 13. Performance approach for the compatibility API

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

A representative benchmark suite already covers point reads, range scans,
commits, remap churn, and concurrent readers/writers; the 5% regression budget
is enforced by `scripts/check-performance-budget.sh`.

## 14. Gap summary

Phases 34–37 closed the 2026-12-11 findings (`T258`–`T301`). The 2026-12-14 engineering review and
cross-artifact audit opened Phase 38 (`ERF-001`–`ERF-023`, tasks `T302`–`T337`); affected rows above
were re-certified at closure (`T331`–`T333`).

| Gap | Task |
|---|---|
| `DB::close` waits for active transactions | ✅ T259 |
| Deterministic ENOSPC/meta-write/fsync/resize injection | ✅ T260 |
| Cross-process lock test spawns a child process | ✅ T261 |
| Fuzz evidence emitted/consumed (`last-run.json`) | ✅ T266 (reordered in CI by T337) |
| Rebalance counters excluded and pinned | ✅ T273 |
| FR/SC traceability appendix | ✅ T274 |
| Dead error variants removed | ✅ T275 |
| Test robustness (Go/fixtures/flags/timing) | ✅ T276 |
| TLA+ close-wait/failure/batch gaps | ✅ T281 (reworked with tree coupling in T322–T324) |
| Engine feature-map audit (this document) | ✅ T282 |
| Compatibility-API performance profiling | ✅ T283 |
| Business-logic gap tests (txid wrap, page-size mismatch, freelist-type mismatch, inline transitions, overflow spans) | ✅ T284 |
| Crafted checksum-valid meta/freelist page-id panic path | ✅ T295 |
| B+tree sibling selection, merge-survivor rewrite (ERF-002), page-0 separator (ERF-003), page freeing (ERF-004), thresholds (ERF-011) & `NodeSource` eviction (ERF-023) | ✅ T310–T313 |
| Unified cursor boundary rules & binary search on committed pages (`ERF-005`, `ERF-006`, `ERF-018`) | ✅ T304–T305 |
| Bucket delete/move live-state freeing, root promotion, descendant rejection (`ERF-007`) | ✅ T306 |
| Pre-meta data sync, post-meta `datasz`, reader-pin atomicity, parity-free meta slot preservation, release-build hook gate (`ERF-008`, `ERF-009`, `ERF-019`, `ERF-020`) | ✅ T307, T317, T334 |
| Small-page regimes, independent page-graph checker, replay v2 differential + corpus (`ERF-014`, `ERF-015`) | ✅ T302–T303, T315–T316, T318–T321 |
| Coupled TLA+ models (`BoltCommon`/`BoltCommit`/`BoltBtree` retaining `FR-049`/`B5`), checklist/inventory citation enforcement, Miri/mutation/CI/Kani guards (`ERF-012`, `ERF-013`, `ERF-016`, `ERF-021`, `ERF-023`) | ✅ T309, T322–T324, T326, T328–T329, T337 |
| Shape A common constants (`src/common/types.rs`), verified-crate wiring (`bytes`/`fnv`/`bytemuck`), Rust lint hygiene (`ERF-022`) | ✅ T335–T336 |
| Commit-cost driver replacement (ED8) & final evidence regeneration (`ERF-010`, `ERF-017`) | ✅ T308, T330–T333 |

## 15. Design-pattern parity matrix

The port keeps bbolt's architecture (Constitution IV) with Rust-native ownership.
Each row names the Go design pattern, the Rust mechanism that realizes it, and
the executable proof that the mechanism behaves like the reference.

| bbolt design pattern | Go mechanism | Rust mechanism | Proof |
|---|---|---|---|
| Cross-process file locking | `flock`/`LockFileEx`, shared/exclusive, timeout loop | `fs4::fs_std::FileExt` shared/exclusive + `try_lock` timeout loop in `lock_with_timeout` | `tests/platform_parity.rs`, `tests/concurrency.rs` |
| Memory-mapped file | `mmap`/`munmap`, `mmapSize`, no read fallback | `memmap2::Mmap`, `mmap_size`, `build_mapping`; mapping failure is an error | `tests/zero_copy_read.rs`, `tests/options.rs`, `tests/platform_parity.rs` |
| Dual meta pages | meta0/meta1, `validate`, highest-txid selection, `restoreMetaPages` | `Meta` + `select_meta` parity-free highest-valid; both disk slots cached at open with `active_meta_slot`, `write_meta` to the non-active slot (ERF-020) | `tests/recovery.rs`, Kani `meta_format`, T334 |
| Page allocation | freelist reuse, high-water `pgid` extension | `Freelist::allocate` (array/hashmap), `alloc_pgid` | `tests/transaction.rs`, Kani `freelist_format` |
| Freelist pending/release | `pending` map, release after readers | `pending`/`release_pending_pages`, reader pins | `tests/durability_parity.rs`, TLA+ `ReleasePending`/`NoReuseOfPinned` |
| Copy-on-write commit | new pages, old pages freed at commit | `commit_write` → `spill_bucket` → `write_node`, old roots into pending | `tests/transaction.rs`, `tests/zero_copy_read.rs` |
| B+tree split/rebalance/spill | `node.split/rebalance/spill` | `NodeArena::split/rebalance/spill`, `split_node_index` | `tests/btree_model.rs`, `tests/btree_engine.rs`, TLA+ split/merge/rebalance/spill |
| Nested buckets | `InBucket` inline or root page | `RawBucket` path map, `InBucket` 16-byte header, inline threshold | `tests/transaction.rs`, Kani `bucket_header` |
| Cursors | `Cursor` stack of `elemRef` | `Cursor` stack of `ElemRef::{Node, Mapped}` | `tests/cursor_contract.rs`, `tests/btree_model.rs` |
| Batch coalescing | `Batch`, `maxBatchSize`, `maxBatchDelay` | `DB::batch` coalescing/retry | `tests/batch.rs` |
| Recovery | meta selection, `freepages` scan | `select_meta`, `scan_freepages` reconstruction | `tests/recovery.rs`, `tests/options.rs` |
| Statistics | `Stats`/`TxStats`/`BucketStats` | `Stats`/`TxStats`/`BucketStats` snapshot structs | `tests/api_parity.rs`, `tests/transaction.rs` |
| Error taxonomy | sentinel `Err*` variables | `Error` enum with `thiserror` | `tests/api_contract.rs`, `tests/api_parity.rs` |
| Lock ordering | writer/meta/mmap locks | `writer → trees → node_arena → meta → {freelist, dataref, file, stats}` | `tests/concurrency.rs`, TLA+ `FixedLockOrder` |
| Zero-copy reads | `unsafe` page pointers | mapped `&'tx [u8]` slices with two audited lifetime-branding sites | `tests/zero_copy_read.rs`, `scripts/check-allowlist.sh` |

**Deliberate deviations** (recorded, not silent): `DB::close` syncs the file
even under `no_sync` (durability safety net; bbolt does not sync on close);
`Tx::write_to` returns `Result<()>` instead of a byte count; `Tx::copy_file`
has no file-mode parameter; `Bucket::move_bucket` is omitted (single
`Tx::move_bucket` surface); `Bucket::get` returns `Option<&[u8]>` (no Go
capacity/append hazard); `Bucket::for_each_bucket` also passes the handle;
administrative/diagnostic/CLI/page-level/repair surfaces are excluded.
