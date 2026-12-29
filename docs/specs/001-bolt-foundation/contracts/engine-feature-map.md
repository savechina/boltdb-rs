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
| `Open` creation `mode` (os.FileMode) | `Options::mode(u32)` (new-file creation only; default `0o666`) | FR-064 | `tests/options.rs:creation_mode_is_applied_to_new_files`, `default_creation_mode_is_unchanged`, `creation_mode_leaves_existing_files_untouched`, `read_only_open_never_creates_a_file`, `copy_file_preserves_source_mode_over_options_mode` | ✅ Phase 41 T356 (PCA-001) |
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
| `Options.String` | `core::fmt::Debug` for `Options` | FR-020 | `tests/api_contract.rs` | ✅ |
| `Options.OpenFile` | `Options::open_file(OpenFileHook)` receiving Go-style flags and the creation mode; `open_flags::{O_RDONLY, O_RDWR, O_CREAT}` (CD-13 FR-034 exception) | FR-067e | `tests/options.rs:open_file_hook_receives_reference_flags_and_mode`, `open_file_hook_injects_open_failure`, `open_file_default_path_is_unchanged`, `open_file_hook_wraps_file_to_observe_sync`, `open_file_hook_is_used_by_write_to_reopen` | ✅ Phase 43 T374 |
| `Options.Mlock` | `Options::mlock` | FR-043 | `tests/options.rs` | ✅ |
| `Options.Logger` | `Options::logger(Arc<dyn Logger>)` (discard logger when unset) | FR-067a/FR-067b | `tests/logger.rs:installed_logger_receives_open_begin_commit_lines`, `default_open_emits_no_output_and_discards`; `tests/log_facade.rs:installed_logger_suppresses_facade_output` | ✅ Phase 43 T371 |
| `DB.Info` | `DB::info() -> Info { page_size, mapped_bytes }` (CD-11) | FR-066b | `tests/api_contract.rs:info_reports_page_size_and_mapping_length` | ✅ |
| `DB.String` | `Display` for `DB` (`DB<"<path>">`) | FR-066b | `tests/api_contract.rs:db_display_matches_reference_string` | ✅ |
| `DB.GoString` | `Debug` for `DB` (Rust-specific adaptation: same text as `Display`; reference `GoString()` is `bolt.DB{path:"<path>"}`) | FR-066b | `tests/api_contract.rs:db_display_matches_reference_string` | ✅ |
| `DB.Logger` | `DB::logger() -> Arc<dyn Logger>` | FR-067a | `tests/logger.rs:installed_logger_receives_open_begin_commit_lines` | ✅ Phase 43 T371 |
| `Logger` (12 methods) | `pub trait Logger: Send + Sync` — six required `fmt::Arguments` methods, six defaulted `*f` aliases, `is_discard()` (CD-13 FR-034 exception) | FR-067a | `tests/logger.rs:logger_is_send_and_sync`, `engine_log_lines_are_go_equal_for_the_standard_script`; `tests/log_facade.rs:facade_receives_engine_lines_at_target_boltdb` | ✅ Phase 43 T371/T372 |
| `DefaultLogger` (`EnableTimestamps`, `EnableDebug`) | `DefaultLogger::new()`/`with_writer`, `enable_timestamps` (UTC, CD-13), `enable_debug`; `fatal` exits 1, `panic` panics | FR-067a | `tests/logger.rs:default_logger_header_and_debug_gating`, `default_logger_timestamp_shape_is_utc`, `default_logger_fatal_exits_with_status_one`, `default_logger_panic_payload_is_the_message` | ✅ Phase 43 T371 |
| Rust-specific: dispatch to the `log` facade | Unset `Options::logger` → `log::log!(target: "boltdb", …)` with the reference text; `env_logger`, `tracing` via `tracing-log`, `log4rs` integrate without an adapter or a new dependency; installed logger → facade silent (CD-14) | FR-067b | `tests/log_facade.rs:facade_receives_engine_lines_at_target_boltdb`, `facade_is_silent_without_a_backend`, `installed_logger_suppresses_facade_output` | ✅ Phase 43 T371/T372 |
| `cmd/bbolt` commands (non-library) | `examples/bbolt.rs` (`info`, `stats`, `dump`, `page`, `page-item`, `buckets`, `keys`, `get`, `pages`, `bench`, `compact`, `check`, `inspect`, `version`, `surgery …`) over the public library; no shipped binary | FR-068a | `tests/cli_parity.rs` (`info_command_run` … `surgery_required_flags`, compared with the Go CLI) | ✅ Phase 44 T378 |
| `internal/surgeon` (non-library) | opt-in `surgery` feature: `boltdb::surgery::{revert_meta_page, copy_page, clear_page, freelist_abandon, freelist_rebuild, meta_validate, meta_update, xray::{find_paths_to_key, find_paths_to_key_bucket, dump_page}}` | FR-068b | `tests/surgery.rs` (Go `check` clean) | ✅ Phase 44 T379 |
| `tests/failpoint` (`gofail`) | `tests/failpoint.rs` through the `cfg(any(test, debug_assertions))` fault hooks | FR-068c | `tests/failpoint.rs:map_fail` … `issue72` | ✅ Phase 44 T380 |
| `tests/dmflakey`, `tests/robustness` | `tests/common/powerfailure.rs` faulty-file harness via `Options::open_file` + `tests/powerfailure.rs` | FR-068d | `tests/powerfailure.rs:restart_from_power_failure_*` | ✅ Phase 44 T381 |
| `internal/common.Page.Dump`, `TestFreelistHashmap_init_panics` | `surgery::xray::dump_page` + `src/freelist.rs` unit test (`Error::Invalid`, bounded deviation) | FR-068b | `page_dump_matches_reference_table`, `hashmap_init_rejects_invalid_release` | ✅ Phase 44 T379/T382 |
| `Tx.WriteFlag` | `Tx::write_flag()` / `Tx::set_write_flag(i32)`; non-zero flags re-open the path with `O_RDONLY \| flag` through `open_file` | FR-067d | `tests/transaction.rs:write_flag_zero_keeps_snapshot_bytes`, `write_flag_nonzero_reopens_path_with_custom_flags`, `write_flag_nonzero_streams_live_data_pages`, `write_flag_is_per_transaction`, `write_flag_platform_parity` | ✅ Phase 43 T373 |
| `Compact` | `boltdb::compact(dst, src, tx_max_size)` | FR-066i | `tests/transaction.rs:compact_output_is_logically_equal_and_go_readable`, `compact_reclaims_space_after_churn`, `compact_honors_tx_max_size_with_multiple_commits`, `compact_into_non_empty_destination_fails_like_reference`, `compact_preserves_sequences_and_nested_buckets` | ✅ |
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
| `Tx.Check`, `CheckOption`/`WithKVStringer`/`WithPageId`/`KVStringer`/`HexKVStringer`, `DB.StrictMode` | `Tx::check(CheckOptions) -> Vec<CheckError>`, `DB::strict_mode`/`set_strict_mode` (`Error::CheckFailed`, CD-11) | FR-066f, FR-066g | `tests/transaction.rs:check_reports_no_errors_on_every_rust_produced_file`, `check_detects_misplaced_page_and_corrupted_leaf_with_go_messages`, `check_with_page_id_limits_to_subtree`, `check_custom_stringers_render_keys`, `strict_mode_commit_returns_check_failed_and_preserves_prior_state`, `strict_mode_is_inert_on_clean_commits`, `strict_mode_is_inert_for_read_only_databases` | ✅ |
| `Tx.Page`, `ErrFreePagesNotLoaded` | `Tx::page -> Result<Option<PageInfo>>`, `Error::FreePagesNotLoaded` | FR-066e | `tests/transaction.rs:page_info_classifies_meta_leaf_branch_freelist_and_free_pages`, `page_returns_none_beyond_high_water_mark`, `page_requires_loaded_freelist_in_read_only_without_preload`, `page_on_closed_tx_is_tx_closed` | ✅ |
| `Tx.Copy` | `Tx::copy` (`#[deprecated]` alias) | FR-066h | `tests/api_contract.rs:copy_alias_writes_identical_bytes` | ✅ |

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
| `Bucket.MoveBucket` | `Bucket::move_bucket` (receiver form; CD-10 supersedes AF-002) | FR-066c | `tests/transaction.rs:bucket_move_bucket_matches_reference_error_precedence` | ✅ |
| `Bucket.Root` | `Bucket::root` | FR-066c | `tests/transaction.rs:bucket_root_is_zero_for_inline_and_pgid_for_spilled` | ✅ |
| `Bucket.FillPercent`, `DefaultFillPercent` | `Bucket::fill_percent` / `Bucket::set_fill_percent(f64)` | FR-066a | `tests/transaction.rs:fill_percent_defaults_and_clamps_like_the_reference`, `fill_percent_changes_page_count_like_go`, `rebalance_uses_unclamped_fill_like_go`, `fill_percent_does_not_inherit_to_new_buckets` | ✅ |
| `Bucket.Inspect`, `Tx.Inspect`, `BucketStructure` | `Bucket::inspect`, `Tx::inspect` | FR-066d | `tests/transaction.rs:inspect_matches_reference_structure` | ✅ |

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
| `ErrFreePagesNotLoaded` | `Error::FreePagesNotLoaded` returned by `Tx::page` without a loaded freelist | ✅ |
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
| `RawDB.meta_lock` (bbolt `metalock`) | `src/db.rs` | FR-007, FR-043, FR-055 | `src/testing.rs:pending_release_waits_for_an_in_flight_reader_begin`, `tests/deterministic_simulation.rs:reader_pin_is_atomic_with_snapshot_under_writer_release`, TLA+ `PinWithSnapshot` | ✅ |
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

## 11. Formerly excluded administrative/diagnostic surface (FR-010; now provided by FR-066–FR-068)

Pluggable logging (`DB.Logger`, `Options.Logger`, `Logger`, `DefaultLogger`),
`Tx.WriteFlag`, and `Options.OpenFile` were excluded by CD-10 and moved in scope
by CD-12 (Phase 43, FR-067; owner instruction 2026-12-18) and are provided by
T371–T374. Since CD-15 (Phase 44, FR-068) the reference CLI is ported as
`examples/bbolt.rs` and surgery as the opt-in `surgery` feature; the Phase 44
ports (CLI, surgery, failpoints, and power-loss schedules) are delivered by
T378–T382 and tested by `tests/cli_parity.rs`, `tests/surgery.rs`,
`tests/failpoint.rs`, and `tests/powerfailure.rs`. `Tx.Check`, `Tx.Page` (FR-066c–e),
`Tx.Inspect`, `Bucket.Inspect`, `Bucket.Root`, `Bucket.FillPercent`,
`DB.Info`, `DB.String`/`GoString`, `Bucket.MoveBucket`, `Tx.Copy`, and
compaction moved in scope by CD-10 (Phase 42, FR-066).

The complete classification of every exported `bbolt` v1.4.0 symbol (241: 241
provided, 0 excluded) is the generated ledger
[reference-symbols.md](reference-symbols.md) (FR-065, `scripts/build-reference-symbol-ledger.py --check`,
`tests/reference_surface.rs`). Every `Provided` symbol is required by the
bidirectional contract test; no library symbol remains `Excluded` after Phase
43 (T376) regenerated the ledger as 241 provided / 0 excluded (CD-12).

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
| `SelectionHighestValid`, `AlternatePublication`, `NoReuseOfPinned` | Highest valid meta, non-active slot, freelist pinning | ✅ |
| `Remap`, `ReleasePending`, `BatchQueue`, `BatchCommit`, `BatchRetry` | Remap, pending release, batch retry | ✅ |
| `FixedLockOrder`, `HandlePinned`, `ClosedHandlesDisabled`, `CloseRequiresIdle` | Lock order, handles, close/reopen | ✅ |
| `PutKey`, `DeleteKey`, `SplitNode`, `MergeNodes`, `RemoveEmptyNode`, `CollapseRoot`, `SpillNode`, `PublishTree` | Coupled B+tree mutation and publication | bounded (2 keys, 4 pages, 3 nodes, 2 levels) |
| `OrderedLeaves`, `SeparatorIsFirstChild`, `ReachableEqualsStaged`, `NoPageZeroReference`, `LiveFreeDisjoint`, `FreedExactlyOnce`, `MergedPairAdjacent` | Tree ordering, reachability, page freeing | ✅ |
| Defect matrix (`SiblingByAccessOrder`, `SurvivorNotRewritten`, `PlaceholderSeparator`, `PagesDroppedOnRemove`, `FreeFromStaleSnapshot`, `NoDataSync`, `PinAfterSnapshot`) | Negative controls for ERF-001–004 and ERF-007–009 | ✅ `outcomes.json` |
| `BoltRecovery` | One managed write, abort, persisted child and pinned generation | bounded |
| `BoltNamespace` | Move a grandchild to root before ancestor deletion | bounded |
| `BoltBatch` | Admission, queue detachment, solo retry ownership and notification across capacity changes | 4 callers, capacities 1 and 2 |
| `BoltGrowth` | Commit capacity, spare page and chunk bound | 18 pages, 8-page chunk |
| `BoltRebalance` | Moved descendants must finish before inline decision | Four leaves, two siblings |
| `BoltSplit` | Bulk partition order and retained slots | 12 entries, all prefix sizes with two entries per side |
| `BoltProbe` | Page discovery, truncation, generation choice and exported metadata order | 16 power-of-two sizes, 7 length classes, 3 ranks per slot |
| `BoltCursor` | ERF-005 and ERF-006, seek and bidirectional traversal across empty leaves | 3 leaves, all subsets of 6 keys, 14 targets |
| `BoltFreelist` | Reload excludes pending pages and release excludes reader pins | All subsets of txids 0–3, two page IDs |
| `AlternatePublication` in both core models | A publication must preserve the previous valid slot regardless of the initial physical slot | `PublishByParity` exposes the two-slot counterexample |

### Coverage limits

The core bounds are 10 steps for commits and 12 for the tree, with two
readers, one handle and a maximum txid of 3. The models store key sets.
They cannot represent duplicate byte records inside one leaf, torn values,
arbitrary tree depth or all bucket moves. The namespace check covers one
path and three inline sizes. The cursor check models one move on a fixed
layout. The probe check assumes decoded validity and one true page size.
Rust tests and the Go replay independently exercise the codecs and real files.

`FixedLockOrder` checks a prefix of three abstract locks. It cannot establish
deadlock freedom of Rust threads or fairness. `Remap` leaves reader state
unchanged by construction. Real mmap lifetimes, cross-process lock timeout,
sequence and txid wrap, no-sync durability, filesystem faults and statistics
need separate checks. There is no refinement proof from Rust to these models.
See [the model guide](../../../../verify/specs/README.md) for controls and bounds.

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
has no file-mode parameter (the destination keeps the source mode);
`Bucket::get` returns `Option<&[u8]>` (no Go capacity/append hazard);
`Bucket::for_each_bucket` also passes the handle; since CD-7 the reference
`Open` creation mode is `Options::mode(u32)`; since CD-10/CD-11 the former
omissions (`Bucket::move_bucket`, `Bucket::root`, `Bucket::fill_percent`,
`inspect`, `Tx::page`, `Tx::check`, `DB::info`, strict mode, `compact`,
`Tx::copy`) are provided by Phase 42 with recorded deviations (`CheckFailed`
instead of a panic, `Info::mapped_bytes`, function-pointer stringers, a
`Vec<CheckError>` result, `f64` fill percent); pluggable logging,
`Tx.WriteFlag`, and `OpenFile` are provided by Phase 43 (FR-067, CD-12/CD-13);
the CLI and surgery are ported outside the library surface; no CLI product is shipped (Phase 44, FR-068).

### Capability and evidence qualifiers (Phase 94)

Provided in the symbol ledger means a public counterpart exists. Read its
mapping with the following qualifiers. Exact applies only to observations
compared byte-for-byte. Other mappings are Rust equivalents unless qualified
below. Derived describes how a scenario is exercised and is independent of
the capability classification.

| Surface | Class | Boundary |
|---|---|---|
| Tx.WriteTo, Tx.Copy | Adapted | Result without count, bounded snapshot chunks by default |
| Tx.CopyFile | Adapted | Atomic replacement, source permissions, no mode argument |
| Info.Data | Adapted | Mapped length, no raw pointer |
| Options.MmapFlags, DB.MmapFlags | Partial | Linux MAP_POPULATE at open and growth, other raw flags ignored |
| DB.FreelistType, DB.Mlock, DB.NoGrowSync | Adapted | Open-time settings |
| CLI bench workloads | Rust equivalent | Structural comparison, host-dependent timing and random keys |
| CLI Go runtime profile switches | Unsupported | Explicit diagnostic before file creation |
| TestOpen_MetaInitWriteError | Derived | Descriptor fault, upstream skip retained |
| Freelist reset and reader remap | Adapted | Phase 86 per-engine assertions |
