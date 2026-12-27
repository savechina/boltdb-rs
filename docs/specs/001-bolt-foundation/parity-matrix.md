# bbolt v1.4.0 → Rust Behavioral Parity Matrix

Reference revision: bbolt `v1.4.0`, commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`.

Audit source command:

```sh
grep -RInE '^func (Test|Example|Benchmark)[A-Za-z0-9_]+\(' /path/to/bbolt --include="*.go" | wc -l
```

The parser found **282** unique entry points across the repository, including library, internal,
CLI, failpoint, device-mapper, and robustness packages. The table maps every entry point to the
Rust test/source unit that proves it: all **282** rows cite existing executable evidence, so the
matrix is **282 mapped / 0 excluded**. CD-15 (2026-12-18, FR-068, Phase 44) ported the 44 former
FR-010 exclusions to `examples/bbolt.rs` + `tests/cli_parity.rs` (CLI commands), the opt-in
`surgery` feature + `tests/surgery.rs`, `tests/failpoint.rs` through the debug fault hooks,
`tests/powerfailure.rs` through the faulty-file schedule harness, and the internal helper unit
tests in `src/common/page.rs` and `src/freelist.rs`; `tests/parity_contract.rs` enforces the
counts and artifact mappings. (Pluggable logging moved in scope 2026-12-18 by CD-12; no Go test
exercises `Logger`, `DefaultLogger`, `Options.OpenFile`, or `Tx.WriteFlag`, so no parity row
exists for them — their evidence is the oracle `log` mode, FR-067f.) The boundary was narrowed
on 2026-12-17 by CD-10 (rows 45, 110, 134, 191, 192, 245, 246, and 248 moved in scope in Phase
42, giving 238 in-scope / 44 excluded before CD-15).

CLI version deviation (FR-068a): `examples/bbolt.rs version` prints the same
`bbolt Version:` and `Go OS/Arch:` lines as the pinned Go command, while the
`Go Version:` line is recorded as `rustc` because this crate has no Go runtime;
`tests/cli_parity.rs:version_command_matches_go_except_go_runtime_deviation`
pins that sole deviation and byte-compares the other two lines. The nine
surgery CLI rows 56–64 are compared against the Go binary through
`tests/cli_parity.rs` in CI and release gates (`BBOLT_ROOT` must name the
pinned checkout; the parity tests fail rather than skip in gated CI).

Concurrency reference boundary (CRF-009): this repository's Go files
(`tests/go/main.go`, `tests/go/interop/`) are demo/interop programs, not Go test
suites, and contain no concurrency tests. Rows for bbolt concurrent tests
therefore map to the Rust concurrency suites (`tests/concurrency.rs`,
`tests/deterministic_simulation.rs`, `tests/batch.rs`, `tests/platform_parity.rs`,
`tests/zero_copy_read.rs`), which are the executable concurrency oracle.

| # | Upstream function | Reference file | Kind | Decision | Rust mapping / evidence |
|--:|---|---|---|---|---|
| 1 | `TestTx_allocatePageStats` | `allocate_test.go` | Test | Existing | transaction.rs:writable_bucket_stats_include_staged_edits |
| 2 | `TestBucket_Get_NonExistent` | `bucket_test.go` | Test | Existing | transaction.rs:update_put_commit_reopen_view_get; transaction.rs:delete_and_replace |
| 3 | `TestBucket_Get_FromNode` | `bucket_test.go` | Test | Existing | src/node.rs:put_get_del_ordered; transaction.rs:single_record_edit_spills_incrementally |
| 4 | `TestBucket_Get_IncompatibleValue` | `bucket_test.go` | Test | Existing | transaction.rs:bucket_get_returns_none_for_nested_bucket_key |
| 5 | `TestBucket_Get_Capacity` | `bucket_test.go` | Test | Existing — represented by the Rust type system: `get` returns `&'tx [u8]` views with no capacity/append hazard (AF-008, T265) | api_contract.rs:get_returns_borrowed_slice_without_capacity_hazard |
| 6 | `TestBucket_Put` | `bucket_test.go` | Test | Existing | transaction.rs:update_put_commit_reopen_view_get |
| 7 | `TestBucket_Put_Repeat` | `bucket_test.go` | Test | Existing | transaction.rs:delete_and_replace; model_test.rs:ordered_model_put_get_delete_order |
| 8 | `TestBucket_Put_Large` | `bucket_test.go` | Test | Existing | transaction.rs:large_bucket_multipage_split_and_reopen |
| 9 | `TestDB_Put_VeryLarge` | `bucket_test.go` | Test | Existing | transaction.rs:large_value_overflow_pages; interop.rs:rust_reads_go_big_value; interop.rs:go_reads_rust_big_value |
| 10 | `TestBucket_Put_IncompatibleValue` | `bucket_test.go` | Test | Existing | transaction.rs:create_bucket_over_record_is_rejected |
| 11 | `TestBucket_Put_Closed` | `bucket_test.go` | Test | Existing | transaction.rs:cloned_writable_handles_are_rejected_after_commit |
| 12 | `TestBucket_Put_ReadOnly` | `bucket_test.go` | Test | Existing | transaction.rs:view_rejects_writes |
| 13 | `TestBucket_Delete` | `bucket_test.go` | Test | Existing | transaction.rs:delete_and_replace |
| 14 | `TestBucket_Delete_Large` | `bucket_test.go` | Test | Existing | transaction.rs:large_bucket_multipage_split_and_reopen |
| 15 | `TestBucket_Delete_FreelistOverflow` | `bucket_test.go` | Test | Existing | transaction.rs:freelist_reuses_pages_across_commits |
| 16 | `TestBucket_Delete_NonExisting` | `bucket_test.go` | Test | Existing | cursor_contract.rs:bucket_delete_rejects_nested_bucket_but_allows_absent_key |
| 17 | `TestBucket_Nested` | `bucket_test.go` | Test | Existing | transaction.rs:nested_buckets_and_sequences; transaction.rs:nested_bucket_isolation |
| 18 | `TestBucket_Delete_Bucket` | `bucket_test.go` | Test | Existing | transaction.rs:delete_nested_bucket_key_is_rejected |
| 19 | `TestBucket_Delete_ReadOnly` | `bucket_test.go` | Test | Existing | transaction.rs:view_rejects_writes |
| 20 | `TestBucket_Delete_Closed` | `bucket_test.go` | Test | Existing | transaction.rs:cloned_writable_handles_are_rejected_after_commit |
| 21 | `TestBucket_DeleteBucket_Nested` | `bucket_test.go` | Test | Existing | transaction.rs:deleting_ancestor_invalidates_descendant_handles |
| 22 | `TestBucket_DeleteBucket_Nested2` | `bucket_test.go` | Test | Existing | transaction.rs:deleting_ancestor_invalidates_descendant_handles |
| 23 | `TestBucket_DeleteBucket_Large` | `bucket_test.go` | Test | Existing | transaction.rs:deleted_bucket_pages_reclaimed |
| 24 | `TestBucket_Bucket_IncompatibleValue` | `bucket_test.go` | Test | Existing | transaction.rs:delete_bucket_matches_reference_kind_errors |
| 25 | `TestBucket_CreateBucket_IncompatibleValue` | `bucket_test.go` | Test | Existing | transaction.rs:create_bucket_over_record_is_rejected |
| 26 | `TestBucket_DeleteBucket_IncompatibleValue` | `bucket_test.go` | Test | Existing | transaction.rs:delete_bucket_matches_reference_kind_errors |
| 27 | `TestBucket_Sequence` | `bucket_test.go` | Test | Existing | transaction.rs:nested_buckets_and_sequences |
| 28 | `TestBucket_NextSequence` | `bucket_test.go` | Test | Existing | transaction.rs:nested_buckets_and_sequences |
| 29 | `TestBucket_NextSequence_Persist` | `bucket_test.go` | Test | Existing | transaction.rs:nested_buckets_and_sequences |
| 30 | `TestBucket_NextSequence_ReadOnly` | `bucket_test.go` | Test | Existing — asserts `Error::TxNotWritable` | api_parity.rs:sequence_errors_and_persistence_match_reference; transaction.rs:view_rejects_writes |
| 31 | `TestBucket_NextSequence_Closed` | `bucket_test.go` | Test | Existing | transaction.rs:cloned_writable_handles_are_rejected_after_commit |
| 32 | `TestBucket_ForEach` | `bucket_test.go` | Test | Existing | transaction.rs:cursor_traversal_and_for_each |
| 33 | `TestBucket_ForEachBucket` | `bucket_test.go` | Test | Existing | transaction.rs:tx_for_each_buckets |
| 34 | `TestBucket_ForEachBucket_NoBuckets` | `bucket_test.go` | Test | Existing | transaction.rs:tx_for_each_buckets |
| 35 | `TestBucket_ForEach_ShortCircuit` | `bucket_test.go` | Test | Existing | api_parity.rs:for_each_errors_short_circuit_at_the_first_callback |
| 36 | `TestBucket_ForEach_Closed` | `bucket_test.go` | Test | Existing | transaction.rs:cloned_writable_handles_are_rejected_after_commit |
| 37 | `TestBucket_Put_EmptyKey` | `bucket_test.go` | Test | Existing | transaction.rs:empty_key_rejected |
| 38 | `TestBucket_Put_KeyTooLarge` | `bucket_test.go` | Test | Existing — asserts `Error::KeyTooLarge` | api_contract.rs:key_value_limits |
| 39 | `TestBucket_Put_ValueTooLarge` | `bucket_test.go` | Test | Existing — asserts `Error::ValueTooLarge` | api_contract.rs:key_value_limits |
| 40 | `TestBucket_Stats` | `bucket_test.go` | Test | Existing — re-certified against the ported reference table (CD-2, T339) | transaction.rs:bucket_stats_match_reference_table; interop.rs:bucket_stats_match_go_on_both_implementations_files |
| 41 | `TestBucket_Stats_RandomFill` | `bucket_test.go` | Test | Existing — bounded workload (5,000 keys; AF-010, T250) with Go↔Rust page-walk differential (T339) | transaction.rs:bucket_stats_random_fill_reports_multipage_tree; transaction.rs:writable_bucket_stats_include_staged_edits; interop.rs:bucket_stats_match_go_on_both_implementations_files |
| 42 | `TestBucket_Stats_Small` | `bucket_test.go` | Test | Existing — re-certified via Go↔Rust page-walk differential (T339) | transaction.rs:bucket_stats_match_reference_table; interop.rs:bucket_stats_match_go_on_both_implementations_files |
| 43 | `TestBucket_Stats_EmptyBucket` | `bucket_test.go` | Test | Existing — re-certified via page-walk differential (T339) | transaction.rs:bucket_stats_subtree; interop.rs:bucket_stats_match_go_on_both_implementations_files |
| 44 | `TestBucket_Stats_Nested` | `bucket_test.go` | Test | Existing — re-certified via nested page-walk differential (T339) | transaction.rs:bucket_stats_subtree; interop.rs:bucket_stats_match_go_on_both_implementations_files |
| 45 | `TestBucket_Inspect` | `bucket_test.go` | Test | Existing | transaction.rs:inspect_matches_reference_structure |
| 46 | `TestBucket_Stats_Large` | `bucket_test.go` | Test | Existing — re-certified via large-bucket page-walk differential (T339) | transaction.rs:bucket_stats_match_reference_table; interop.rs:bucket_stats_match_go_on_both_implementations_files |
| 47 | `TestBucket_Put_Single` | `bucket_test.go` | Test | Existing | transaction.rs:update_put_commit_reopen_view_get |
| 48 | `TestBucket_Put_Multiple` | `bucket_test.go` | Test | Existing | model_test.rs:ordered_model_put_get_delete_order |
| 49 | `TestBucket_Delete_Quick` | `bucket_test.go` | Test | Existing | file_format.rs:deleted_space_is_reused |
| 50 | `BenchmarkBucket_CreateBucketIfNotExists` | `bucket_test.go` | Benchmark | Existing | api_contract.rs:bucket_lifecycle_and_errors; api_contract.rs:create_bucket_rejects_record_key |
| 51 | `ExampleBucket_Put` | `bucket_test.go` | Example | Existing | examples/bucket_put.rs:main; examples/grouped_bucket_workflow.rs:main; transaction.rs:update_put_commit_reopen_view_get |
| 52 | `ExampleBucket_Delete` | `bucket_test.go` | Example | Existing | examples/bucket_delete.rs:main; examples/grouped_bucket_workflow.rs:main; transaction.rs:delete_and_replace |
| 53 | `ExampleBucket_ForEach` | `bucket_test.go` | Example | Existing | examples/bucket_for_each.rs:main; examples/grouped_bucket_workflow.rs:main; transaction.rs:cursor_traversal_and_for_each |
| 54 | `TestCheckCommand_Run` | `cmd/bbolt/command_check_test.go` | Test | Existing | tests/cli_parity.rs:check_command_run |
| 55 | `TestInspect` | `cmd/bbolt/command_inspect_test.go` | Test | Existing | tests/cli_parity.rs:inspect_command_run; tests/cli_parity.rs:inspect_command_escapes_names_like_go_json |
| 56 | `TestSurgery_Freelist_Abandon` | `cmd/bbolt/command_surgery_freelist_test.go` | Test | Existing | tests/cli_parity.rs:surgery_freelist_abandon_matches_go; tests/surgery.rs:freelist_abandon |
| 57 | `TestSurgery_Freelist_Rebuild` | `cmd/bbolt/command_surgery_freelist_test.go` | Test | Existing | tests/cli_parity.rs:surgery_freelist_rebuild_matches_go; tests/surgery.rs:freelist_rebuild |
| 58 | `TestSurgery_Meta_Validate` | `cmd/bbolt/command_surgery_meta_test.go` | Test | Existing | tests/cli_parity.rs:surgery_meta_validate_matches_go; tests/surgery.rs:meta_validate |
| 59 | `TestSurgery_Meta_Update` | `cmd/bbolt/command_surgery_meta_test.go` | Test | Existing | tests/cli_parity.rs:surgery_meta_update_matches_go; tests/surgery.rs:meta_update |
| 60 | `TestSurgery_RevertMetaPage` | `cmd/bbolt/command_surgery_test.go` | Test | Existing | tests/cli_parity.rs:surgery_revert_meta_page_matches_go; tests/surgery.rs:revert_meta_page |
| 61 | `TestSurgery_CopyPage` | `cmd/bbolt/command_surgery_test.go` | Test | Existing | tests/cli_parity.rs:surgery_copy_page_matches_go; tests/surgery.rs:copy_page |
| 62 | `TestSurgery_ClearPage` | `cmd/bbolt/command_surgery_test.go` | Test | Existing | tests/cli_parity.rs:surgery_clear_page_matches_go; tests/surgery.rs:clear_page |
| 63 | `TestSurgery_ClearPageElements_Without_Overflow` | `cmd/bbolt/command_surgery_test.go` | Test | Existing | tests/cli_parity.rs:surgery_clear_page_elements_without_overflow_matches_go; tests/surgery.rs:clear_page_elements_without_overflow |
| 64 | `TestSurgery_ClearPageElements_With_Overflow` | `cmd/bbolt/command_surgery_test.go` | Test | Existing | tests/cli_parity.rs:surgery_clear_page_elements_with_overflow_matches_go; tests/surgery.rs:clear_page_elements_with_overflow |
| 65 | `TestSurgeryRequiredFlags` | `cmd/bbolt/command_surgery_test.go` | Test | Existing | tests/cli_parity.rs:surgery_required_flags |
| 66 | `TestInfoCommand_Run` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:info_command_run |
| 67 | `TestStatsCommand_Run_EmptyDatabase` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:stats_command_run_empty_database |
| 68 | `TestDumpCommand_Run` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:dump_command_run |
| 69 | `TestPageCommand_Run` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:page_command_run |
| 70 | `TestPageItemCommand_Run` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:page_item_command_run |
| 71 | `TestStatsCommand_Run` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:stats_command_run |
| 72 | `TestBucketsCommand_Run` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:buckets_command_run |
| 73 | `TestKeysCommand_Run` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:keys_command_run |
| 74 | `TestGetCommand_Run` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:get_command_run |
| 75 | `TestPagesCommand_Run` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:pages_command_run |
| 76 | `TestBenchCommand_Run` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:bench_command_run |
| 77 | `TestCompactCommand_Run` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:compact_command_run |
| 78 | `TestCommands_Run_NoArgs` | `cmd/bbolt/main_test.go` | Test | Existing | tests/cli_parity.rs:commands_run_no_args |
| 79 | `TestConcurrentGenericReadAndWrite` | `concurrent_test.go` | Test | Existing | concurrency.rs:concurrent_readers_and_serialized_writer |
| 80 | `TestConcurrentRepeatableRead` | `concurrent_test.go` | Test | Existing | concurrency.rs:long_lived_reader_pins_snapshot_during_churn |
| 81 | `TestCursor_RepeatOperations` | `cursor_test.go` | Test | Existing | cursor_contract.rs:cursor_repeat_next_prev_keeps_working_at_boundaries |
| 82 | `TestCursor_Bucket` | `cursor_test.go` | Test | Existing | cursor_contract.rs:cursor_bucket_clone_and_entry_lifetimes |
| 83 | `TestCursor_Seek` | `cursor_test.go` | Test | Existing | btree_model.rs:deterministic_boundaries_and_seek |
| 84 | `TestCursor_Delete` | `cursor_test.go` | Test | Existing — asserts `Error::IncompatibleValue` for a nested-bucket deletion | cursor_contract.rs:cursor_delete_preserves_position_for_next_and_prev; cursor_contract.rs:cursor_delete_rejects_nested_bucket_and_readonly |
| 85 | `TestCursor_Seek_Large` | `cursor_test.go` | Test | Existing | transaction.rs:large_bucket_multipage_split_and_reopen |
| 86 | `TestCursor_EmptyBucket` | `cursor_test.go` | Test | Existing | api_parity.rs:cursor_boundaries_and_reverse_traversal_cover_empty_and_multipage |
| 87 | `TestCursor_EmptyBucketReverse` | `cursor_test.go` | Test | Existing | api_parity.rs:cursor_boundaries_and_reverse_traversal_cover_empty_and_multipage |
| 88 | `TestCursor_Iterate_Leaf` | `cursor_test.go` | Test | Existing | cursor_contract.rs:cursor_interleaves_records_and_nested_buckets |
| 89 | `TestCursor_LeafRootReverse` | `cursor_test.go` | Test | Existing | cursor_contract.rs:cursor_interleaves_records_and_nested_buckets |
| 90 | `TestCursor_Restart` | `cursor_test.go` | Test | Existing | cursor_contract.rs:cursor_delete_does_not_restart_traversal |
| 91 | `TestCursor_First_EmptyPages` | `cursor_test.go` | Test | Existing | cursor_contract.rs:cursor_skips_empty_pages_after_prefix_and_suffix_deletes |
| 92 | `TestCursor_Last_EmptyPages` | `cursor_test.go` | Test | Existing | cursor_contract.rs:cursor_skips_empty_pages_after_prefix_and_suffix_deletes |
| 93 | `TestCursor_QuickCheck` | `cursor_test.go` | Test | Existing | btree_model.rs:random_10k_ops_match_model_and_reopen |
| 94 | `TestCursor_QuickCheck_Reverse` | `cursor_test.go` | Test | Existing | btree_model.rs:random_10k_ops_match_model_and_reopen |
| 95 | `TestCursor_QuickCheck_BucketsOnly` | `cursor_test.go` | Test | Existing | cursor_contract.rs:cursor_buckets_only_forward_and_reverse |
| 96 | `TestCursor_QuickCheck_BucketsOnly_Reverse` | `cursor_test.go` | Test | Existing | cursor_contract.rs:cursor_buckets_only_forward_and_reverse |
| 97 | `ExampleCursor` | `cursor_test.go` | Example | Existing | examples/cursor.rs:main; examples/grouped_cursor_workflow.rs:main; transaction.rs:cursor_traversal_and_for_each |
| 98 | `ExampleCursor_reverse` | `cursor_test.go` | Example | Existing | examples/cursor_reverse.rs:main; examples/grouped_cursor_workflow.rs:main; cursor_contract.rs:cursor_delete_preserves_position_for_next_and_prev |
| 99 | `TestOpen` | `db_test.go` | Test | Existing | file_format.rs:open_creates_new_file_with_four_pages |
| 100 | `TestOpen_MultipleGoroutines` | `db_test.go` | Test | Existing | platform_parity.rs:concurrent_blocking_opens_all_succeed |
| 101 | `TestOpen_ErrPathRequired` | `db_test.go` | Test | Existing | api_parity.rs:open_path_errors_are_actionable_without_partial_database |
| 102 | `TestOpen_ErrNotExists` | `db_test.go` | Test | Existing | api_parity.rs:open_path_errors_are_actionable_without_partial_database; api_parity.rs:read_only_open_does_not_create_missing_database |
| 103 | `TestOpen_ErrInvalid` | `db_test.go` | Test | Existing | file_format.rs:open_rejects_invalid_file_without_mutation; recovery.rs:truncated_and_wrong_magic_rejected |
| 104 | `TestOpen_ErrVersionMismatch` | `db_test.go` | Test | Existing | platform_parity.rs:dual_meta_version_and_checksum_errors_are_reference_exact |
| 105 | `TestOpen_ErrChecksum` | `db_test.go` | Test | Existing | platform_parity.rs:dual_meta_version_and_checksum_errors_are_reference_exact; platform_parity.rs:metadata_corruption_is_rejected_and_preserves_file |
| 106 | `TestOpen_ReadPageSize_FromMeta1_OS` | `db_test.go` | Test | Existing | recovery.rs:existing_file_uses_selected_meta_page_size_not_open_option |
| 107 | `TestOpen_ReadPageSize_FromMeta1_Given` | `db_test.go` | Test | Existing | recovery.rs:existing_file_uses_selected_meta_page_size_not_open_option |
| 108 | `TestOpen_Size` | `db_test.go` | Test | Existing | platform_parity.rs:open_existing_large_file_reuses_space_without_growth |
| 109 | `TestOpen_Size_Large` | `db_test.go` | Test | Existing | platform_parity.rs:open_existing_large_file_reuses_space_without_growth |
| 110 | `TestOpen_Check` | `db_test.go` | Test | Existing | transaction.rs:check_reports_no_errors_on_every_rust_produced_file |
| 111 | `TestOpen_MetaInitWriteError` | `db_test.go` | Test | Existing | platform_parity.rs:meta_initialization_io_failure_preserves_parent_and_reports_error; tests/reference/boundaries.rs:readonly_descriptor_rejects_initial_metadata_write_and_allows_retry |
| 112 | `TestOpen_FileTooSmall` | `db_test.go` | Test | Existing | platform_parity.rs:file_too_small_is_rejected_without_panic |
| 113 | `TestDB_Open_InitialMmapSize` | `db_test.go` | Test | Existing | transaction.rs:initial_mmap_size_pregrows_file; options.rs:alloc_size_drives_remap_growth |
| 114 | `TestDB_Open_ReadOnly` | `db_test.go` | Test | Existing | transaction.rs:read_only_db_rejects_writers |
| 115 | `TestDB_Open_ReadOnly_NoCreate` | `db_test.go` | Test | Existing | api_parity.rs:read_only_open_does_not_create_missing_database |
| 116 | `TestOpen_BigPage` | `db_test.go` | Test | Existing | platform_parity.rs:open_big_page_scales_file_size |
| 117 | `TestOpen_RecoverFreeList` | `db_test.go` | Test | Existing — bounded deviation: approximate free-page counts (AF-010, T251) | options.rs:no_freelist_sync_reopen_reconstructs_free_pages; options.rs:no_freelist_sync_roundtrip_and_reuse; options.rs:pre_load_freelist_gauges |
| 118 | `TestDB_Begin_ErrDatabaseNotOpen` | `db_test.go` | Test | Existing | transaction.rs:operations_are_rejected_after_close |
| 119 | `TestDB_BeginRW` | `db_test.go` | Test | Existing | transaction.rs:manual_begin_writable_commit_reopen |
| 120 | `TestDB_Concurrent_WriteTo_and_ConsistentRead` | `db_test.go` | Test | Existing | transaction.rs:write_to_exports_both_transaction_id_parities; transaction.rs:write_to_stale_read_tx_snapshot; concurrency.rs:long_lived_reader_pins_snapshot_during_churn; deterministic_simulation.rs:dst_reader_snapshot_survives_random_writer_schedules |
| 121 | `TestDB_BeginRW_Closed` | `db_test.go` | Test | Existing — asserts `Error::DatabaseNotOpen` from `begin_writable` after close | transaction.rs:operations_are_rejected_after_close |
| 122 | `TestDB_Close_PendingTx_RW` | `db_test.go` | Test | Existing — close waits for pending writable tx (AF-003/T259) | transaction.rs:close_waits_for_pending_writable_tx; concurrency.rs:close_does_not_deadlock_with_waiting_writer |
| 123 | `TestDB_Close_PendingTx_RO` | `db_test.go` | Test | Existing — close waits for pending read tx (AF-003/T259) | transaction.rs:close_waits_for_pending_read_tx |
| 124 | `TestDB_Update` | `db_test.go` | Test | Existing | transaction.rs:update_put_commit_reopen_view_get |
| 125 | `TestDB_Update_Closed` | `db_test.go` | Test | Existing | transaction.rs:operations_are_rejected_after_close |
| 126 | `TestDB_Update_ManualCommit` | `db_test.go` | Test | Existing | api_parity.rs:managed_closure_tx_handles_are_not_owned_after_callback |
| 127 | `TestDB_Update_ManualRollback` | `db_test.go` | Test | Existing | api_parity.rs:managed_closure_tx_handles_are_not_owned_after_callback |
| 128 | `TestDB_View_ManualCommit` | `db_test.go` | Test | Existing | api_parity.rs:managed_closure_tx_handles_are_not_owned_after_callback |
| 129 | `TestDB_View_ManualRollback` | `db_test.go` | Test | Existing | api_parity.rs:managed_closure_tx_handles_are_not_owned_after_callback |
| 130 | `TestDB_Update_Panic` | `db_test.go` | Test | Existing | api_parity.rs:update_panic_rolls_back_and_releases_writer |
| 131 | `TestDB_View_Error` | `db_test.go` | Test | Existing | api_parity.rs:view_error_and_panic_propagate_without_commit |
| 132 | `TestDB_View_Panic` | `db_test.go` | Test | Existing | api_parity.rs:view_error_and_panic_propagate_without_commit |
| 133 | `TestDB_Stats` | `db_test.go` | Test | Existing | transaction.rs:transaction_gauges_count_only_read_transactions |
| 134 | `TestDB_Consistency` | `db_test.go` | Test | Existing | transaction.rs:page_info_classifies_meta_leaf_branch_freelist_and_free_pages |
| 135 | `TestDBStats_Sub` | `db_test.go` | Test | Existing | api_parity.rs:stats_difference_matches_component_wise_reference_semantics; transaction.rs:transaction_gauges_count_only_read_transactions |
| 136 | `TestDB_Batch` | `db_test.go` | Test | Existing | batch.rs:batch_concurrent_callers_all_persist |
| 137 | `TestDB_Batch_Panic` | `db_test.go` | Test | Existing | batch.rs:batch_panic_unwinds_to_submitting_thread |
| 138 | `TestDB_BatchFull` | `db_test.go` | Test | Existing | batch.rs:batch_full_triggers_before_max_delay; batch.rs:batch_waits_for_delay_or_full_size |
| 139 | `TestDB_BatchTime` | `db_test.go` | Test | Existing | options.rs:batch_reference_defaults; batch.rs:batch_delay_triggers_without_full_size |
| 140 | `TestDBUnmap` | `db_test.go` | Test | Existing | src/db.rs:close_clears_mapping_and_data_size |
| 141 | `ExampleDB_Update` | `db_test.go` | Example | Existing | examples/db_update.rs:main; examples/grouped_db_transaction_workflow.rs:main; transaction.rs:update_put_commit_reopen_view_get |
| 142 | `ExampleDB_View` | `db_test.go` | Example | Existing | examples/db_view.rs:main; examples/grouped_db_transaction_workflow.rs:main; examples/foundation.rs:main |
| 143 | `ExampleDB_Begin` | `db_test.go` | Example | Existing | examples/db_begin.rs:main; examples/grouped_db_transaction_workflow.rs:main; transaction.rs:manual_begin_writable_commit_reopen |
| 144 | `BenchmarkDBBatchAutomatic` | `db_test.go` | Benchmark | Existing | batch.rs:batch_concurrent_callers_all_persist |
| 145 | `BenchmarkDBBatchSingle` | `db_test.go` | Benchmark | Existing | batch.rs:batch_concurrent_callers_all_persist |
| 146 | `BenchmarkDBBatchManual10x100` | `db_test.go` | Benchmark | Existing | batch.rs:batch_concurrent_callers_all_persist |
| 147 | `TestOpenWithPreLoadFreelist` | `db_whitebox_test.go` | Test | Existing | options.rs:pre_load_freelist_gauges |
| 148 | `TestMethodPage` | `db_whitebox_test.go` | Test | Existing — represented: page/meta codec units cover the whitebox format assertions | src/common/page.rs:page_header_round_trips_little_endian_fields; src/common/meta.rs:test_meta |
| 149 | `TestPage_typ` | `internal/common/page_test.go` | Test | Existing | src/common/page.rs:page_typ_names_each_known_flag |
| 150 | `TestPage_dump` | `internal/common/page_test.go` | Test | Existing | src/common/page.rs:page_dump_matches_reference_table; tests/cli_parity.rs:page_command_run |
| 151 | `TestPgids_merge` | `internal/common/page_test.go` | Test | Existing | src/freelist.rs:merge_spans_sorts_dedups_and_coalesces |
| 152 | `TestPgids_merge_quick` | `internal/common/page_test.go` | Test | Existing | src/freelist.rs:merge_spans_quick_matches_sorted_dedup |
| 153 | `TestFreelistArray_allocate` | `internal/freelist/array_test.go` | Test | Existing | src/freelist.rs:array_allocate_contiguous; src/freelist.rs:array_allocate_no_contiguous |
| 154 | `TestInvalidArrayAllocation` | `internal/freelist/array_test.go` | Test | Existing | src/freelist.rs:array_allocate_no_contiguous |
| 155 | `Test_Freelist_Array_Rollback` | `internal/freelist/array_test.go` | Test | Existing | src/freelist.rs:rollback_restores |
| 156 | `TestFreelist_free` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:free_release_roundtrip |
| 157 | `TestFreelist_free_overflow` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:page_write_read_roundtrip_overflow; durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 158 | `TestFreelist_free_double_free_panics` | `internal/freelist/freelist_test.go` | Test | Existing — bounded deviation: Rust returns `Error::Invalid` instead of panicking | src/freelist.rs:free_double_free_errors |
| 159 | `TestFreelist_free_meta_panics` | `internal/freelist/freelist_test.go` | Test | Existing — bounded deviation: Rust returns `Error::Invalid` instead of panicking | src/freelist.rs:free_meta_page_errors |
| 160 | `TestFreelist_free_freelist` | `internal/freelist/freelist_test.go` | Test | Existing | durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 161 | `TestFreelist_free_freelist_alloctx` | `internal/freelist/freelist_test.go` | Test | Existing | transaction.rs:freelist_reuses_pages_across_commits; durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 162 | `TestFreelist_release` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:release_pending_pages_extent_between_readers |
| 163 | `TestFreelist_releaseRange` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:release_pending_pages_extent_between_readers |
| 164 | `TestFreeList_init` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:page_write_read_roundtrip_normal |
| 165 | `TestFreeList_reload` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:restore_recovers_pre_commit_state |
| 166 | `TestTxidSorting` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:release_pending_pages_extent_between_readers |
| 167 | `TestFreelist_read` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:page_write_read_roundtrip_normal |
| 168 | `TestFreelist_read_panics` | `internal/freelist/freelist_test.go` | Test | Existing | src/common/page.rs:freelist_page_decode_rejects_non_freelist_flags |
| 169 | `TestFreelist_write` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:page_write_read_roundtrip_normal; src/freelist.rs:page_write_read_roundtrip_overflow |
| 170 | `TestFreelist_E2E_HappyPath` | `internal/freelist/freelist_test.go` | Test | Existing | transaction.rs:freelist_reuses_pages_across_commits |
| 171 | `TestFreelist_E2E_MultiSpanOverflows` | `internal/freelist/freelist_test.go` | Test | Existing | durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 172 | `TestFreelist_E2E_Rollbacks` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:rollback_restores; durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 173 | `TestFreelist_E2E_RollbackPanics` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:rollback_panics_when_page_allocated_by_same_tx |
| 174 | `TestFreelist_E2E_Reload` | `internal/freelist/freelist_test.go` | Test | Existing | durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 175 | `TestFreelist_E2E_SerDe_HappyPath` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:page_write_read_roundtrip_normal; durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 176 | `TestFreelist_E2E_SerDe_AcrossImplementations` | `internal/freelist/freelist_test.go` | Test | Existing | durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 177 | `Benchmark_FreelistRelease10K` | `internal/freelist/freelist_test.go` | Benchmark | Existing | transaction.rs:freelist_reuses_pages_across_commits; durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 178 | `Benchmark_FreelistRelease100K` | `internal/freelist/freelist_test.go` | Benchmark | Existing | transaction.rs:freelist_reuses_pages_across_commits; durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 179 | `Benchmark_FreelistRelease1000K` | `internal/freelist/freelist_test.go` | Benchmark | Existing | transaction.rs:freelist_reuses_pages_across_commits; durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 180 | `Benchmark_FreelistRelease10000K` | `internal/freelist/freelist_test.go` | Benchmark | Existing | transaction.rs:freelist_reuses_pages_across_commits; durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 181 | `Test_freelist_ReadIDs_and_getFreePageIDs` | `internal/freelist/freelist_test.go` | Test | Existing | src/freelist.rs:hashmap_allocate_exact_and_split; src/freelist.rs:array_allocate_contiguous |
| 182 | `TestFreelistHashmap_init_panics` | `internal/freelist/hashmap_test.go` | Test | Existing | src/freelist.rs:hashmap_init_rejects_invalid_release |
| 183 | `TestFreelistHashmap_allocate` | `internal/freelist/hashmap_test.go` | Test | Existing | src/freelist.rs:hashmap_allocate_exact_and_split |
| 184 | `TestFreelistHashmap_mergeWithExist` | `internal/freelist/hashmap_test.go` | Test | Existing | src/freelist.rs:hashmap_allocate_exact_and_split |
| 185 | `TestFreelistHashmap_GetFreePageIDs` | `internal/freelist/hashmap_test.go` | Test | Existing | src/freelist.rs:hashmap_allocate_exact_and_split |
| 186 | `Test_Freelist_Hashmap_Rollback` | `internal/freelist/hashmap_test.go` | Test | Existing | src/freelist.rs:rollback_restores |
| 187 | `Benchmark_freelist_hashmapGetFreePageIDs` | `internal/freelist/hashmap_test.go` | Benchmark | Existing | src/freelist.rs:hashmap_allocate_exact_and_split |
| 188 | `TestRevertMetaPage` | `internal/surgeon/surgeon_test.go` | Test | Existing | tests/surgery.rs:revert_meta_page |
| 189 | `TestFindPathsToKey` | `internal/surgeon/xray_test.go` | Test | Existing | tests/surgery.rs:find_paths_to_key |
| 190 | `TestFindPathsToKey_Bucket` | `internal/surgeon/xray_test.go` | Test | Existing | tests/surgery.rs:find_paths_to_key_bucket |
| 191 | `TestTx_RecursivelyCheckPages_MisplacedPage` | `internal/tests/tx_check_test.go` | Test | Existing | transaction.rs:check_detects_misplaced_page_and_corrupted_leaf_with_go_messages |
| 192 | `TestTx_RecursivelyCheckPages_CorruptedLeaf` | `internal/tests/tx_check_test.go` | Test | Existing | transaction.rs:check_detects_misplaced_page_and_corrupted_leaf_with_go_messages |
| 193 | `TestManyDBs` | `manydbs_test.go` | Test | Existing — bounded deviation: 100 DBs × 10 commits vs reference 100 × 100 (AF-010, T253) | durability_parity.rs:many_databases_reference_workload_remains_isolated; durability_parity.rs:multiple_simultaneous_databases_remain_isolated |
| 194 | `TestTx_MoveBucket` | `movebucket_test.go` | Test | Existing — asserts `Error::SameBuckets`, `Error::BucketNotFound`, `Error::BucketExists`, and `Error::IncompatibleValue` | transaction.rs:move_bucket_between_namespaces; transaction.rs:move_bucket_errors; transaction.rs:move_bucket_checks_source_before_same_destination; transaction.rs:move_bucket_over_destination_record_is_rejected |
| 195 | `TestBucket_MoveBucket_DiffDB` | `movebucket_test.go` | Test | Existing | transaction.rs:move_bucket_rejects_cross_database_handles |
| 196 | `TestBucket_MoveBucket_DiffTx` | `movebucket_test.go` | Test | Existing | transaction.rs:move_bucket_rejects_cross_transaction_handles |
| 197 | `TestNode_put` | `node_test.go` | Test | Existing | src/node.rs:put_get_del_ordered |
| 198 | `TestNode_read_LeafPage` | `node_test.go` | Test | Existing | src/node.rs:leaf_page_write_read_roundtrip |
| 199 | `TestNode_write_LeafPage` | `node_test.go` | Test | Existing | src/node.rs:leaf_page_write_read_roundtrip |
| 200 | `TestNode_split` | `node_test.go` | Test | Existing | src/node.rs:leaf_split_creates_parent_and_ordered_siblings |
| 201 | `TestNode_split_MinKeys` | `node_test.go` | Test | Existing | src/node.rs:branch_split_moves_children_with_branch_inodes |
| 202 | `TestNode_split_SinglePage` | `node_test.go` | Test | Existing | src/node.rs:single_page_split_returns_one_leaf |
| 203 | `TestMain` | `quick_test.go` | Test | Existing | btree_model.rs:random_10k_ops_match_model_and_reopen; property_verification.rs:put_delete_operations_match_btree_map_across_reopen |
| 204 | `TestSimulateNoFreeListSync_1op_1p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 205 | `TestSimulateNoFreeListSync_10op_1p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 206 | `TestSimulateNoFreeListSync_100op_1p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 207 | `TestSimulateNoFreeListSync_1000op_1p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 208 | `TestSimulateNoFreeListSync_10000op_1p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 209 | `TestSimulateNoFreeListSync_10op_10p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 210 | `TestSimulateNoFreeListSync_100op_10p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 211 | `TestSimulateNoFreeListSync_1000op_10p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 212 | `TestSimulateNoFreeListSync_10000op_10p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 213 | `TestSimulateNoFreeListSync_100op_100p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 214 | `TestSimulateNoFreeListSync_1000op_100p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 215 | `TestSimulateNoFreeListSync_10000op_100p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 216 | `TestSimulateNoFreeListSync_10000op_1000p` | `simulation_no_freelist_sync_test.go` | Test | Existing | durability_parity.rs:no_freelist_sync_simulation_matrix_reopens_and_reuses |
| 217 | `TestSimulate_1op_1p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 218 | `TestSimulate_10op_1p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 219 | `TestSimulate_100op_1p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 220 | `TestSimulate_1000op_1p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 221 | `TestSimulate_10000op_1p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 222 | `TestSimulate_10op_10p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 223 | `TestSimulate_100op_10p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 224 | `TestSimulate_1000op_10p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 225 | `TestSimulate_10000op_10p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 226 | `TestSimulate_100op_100p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 227 | `TestSimulate_1000op_100p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 228 | `TestSimulate_10000op_100p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 229 | `TestSimulate_10000op_1000p` | `simulation_test.go` | Test | Existing | durability_parity.rs:array_simulation_matrix_matches_ordered_model |
| 230 | `TestMain` | `tests/dmflakey/dmflakey_test.go` | Test | Existing | tests/powerfailure.rs:basic_reopens_after_faults |
| 231 | `TestBasic` | `tests/dmflakey/dmflakey_test.go` | Test | Existing | tests/powerfailure.rs:basic_reopens_after_faults |
| 232 | `TestDropWritesExt4` | `tests/dmflakey/dmflakey_test.go` | Test | Existing | tests/powerfailure.rs:drop_writes_schedule_preserves_committed_state |
| 233 | `TestErrorWritesExt4` | `tests/dmflakey/dmflakey_test.go` | Test | Existing | tests/powerfailure.rs:error_writes_schedule_preserves_committed_state |
| 234 | `TestFailpoint_MapFail` | `tests/failpoint/db_failpoint_test.go` | Test | Existing | tests/failpoint.rs:map_fail |
| 235 | `TestFailpoint_UnmapFail_DbClose` | `tests/failpoint/db_failpoint_test.go` | Test | Existing | tests/failpoint.rs:unmap_fail_db_close; tests/reference/storage.rs:ownership |
| 236 | `TestFailpoint_mLockFail` | `tests/failpoint/db_failpoint_test.go` | Test | Existing | tests/failpoint.rs:mlock_fail |
| 237 | `TestFailpoint_mLockFail_When_remap` | `tests/failpoint/db_failpoint_test.go` | Test | Existing | tests/failpoint.rs:mlock_fail_when_remap |
| 238 | `TestFailpoint_ResizeFileFail` | `tests/failpoint/db_failpoint_test.go` | Test | Existing | tests/failpoint.rs:resize_file_fail |
| 239 | `TestFailpoint_LackOfDiskSpace` | `tests/failpoint/db_failpoint_test.go` | Test | Existing | tests/failpoint.rs:lack_of_disk_space |
| 240 | `TestIssue72` | `tests/failpoint/db_failpoint_test.go` | Test | Existing | tests/failpoint.rs:issue72 |
| 241 | `TestTx_Rollback_Freelist` | `tests/failpoint/db_failpoint_test.go` | Test | Existing | src/freelist.rs:restore_recovers_pre_commit_state; transaction.rs:rollback_discards_changes |
| 242 | `TestMain` | `tests/robustness/main_test.go` | Test | Existing | tests/powerfailure.rs:restart_from_power_failure_drop_writes |
| 243 | `TestRestartFromPowerFailureExt4` | `tests/robustness/powerfailure_test.go` | Test | Existing | tests/powerfailure.rs:restart_from_power_failure_drop_writes |
| 244 | `TestRestartFromPowerFailureXFS` | `tests/robustness/powerfailure_test.go` | Test | Existing | tests/powerfailure.rs:restart_from_power_failure_error_writes |
| 245 | `TestTx_Check_CorruptPage` | `tx_check_test.go` | Test | Existing | transaction.rs:check_detects_misplaced_page_and_corrupted_leaf_with_go_messages; transaction.rs:check_with_page_id_limits_to_subtree |
| 246 | `TestTx_Check_WithNestBucket` | `tx_check_test.go` | Test | Existing | transaction.rs:check_reports_no_errors_on_every_rust_produced_file; transaction.rs:check_with_page_id_limits_to_subtree |
| 247 | `TestTxStats_add` | `tx_stats_test.go` | Test | Existing | transaction.rs:stats_snapshot |
| 248 | `TestTx_Check_ReadOnly` | `tx_test.go` | Test | Existing | transaction.rs:check_reports_no_errors_on_every_rust_produced_file |
| 249 | `TestTx_Commit_ErrTxClosed` | `tx_test.go` | Test | Existing | transaction.rs:cloned_writable_handles_are_rejected_after_commit |
| 250 | `TestTx_Rollback_ErrTxClosed` | `tx_test.go` | Test | Existing | transaction.rs:cloned_read_handles_are_rejected_after_rollback |
| 251 | `TestTx_Commit_ErrTxNotWritable` | `tx_test.go` | Test | Existing | transaction.rs:read_only_commit_returns_tx_not_writable |
| 252 | `TestTx_Cursor` | `tx_test.go` | Test | Existing | transaction.rs:cursor_traversal_and_for_each |
| 253 | `TestTx_CreateBucket_ErrTxNotWritable` | `tx_test.go` | Test | Existing | transaction.rs:view_rejects_writes |
| 254 | `TestTx_CreateBucket_ErrTxClosed` | `tx_test.go` | Test | Existing | transaction.rs:cloned_writable_handles_are_rejected_after_commit |
| 255 | `TestTx_Bucket` | `tx_test.go` | Test | Existing | transaction.rs:tx_for_each_buckets |
| 256 | `TestTx_Get_NotFound` | `tx_test.go` | Test | Existing | transaction.rs:update_put_commit_reopen_view_get |
| 257 | `TestTx_CreateBucket` | `tx_test.go` | Test | Existing | api_contract.rs:bucket_lifecycle_and_errors; api_contract.rs:create_bucket_rejects_record_key |
| 258 | `TestTx_CreateBucketIfNotExists` | `tx_test.go` | Test | Existing | api_contract.rs:bucket_lifecycle_and_errors; api_contract.rs:create_bucket_rejects_record_key |
| 259 | `TestTx_CreateBucketIfNotExists_ErrBucketNameRequired` | `tx_test.go` | Test | Existing | api_contract.rs:bucket_lifecycle_and_errors |
| 260 | `TestTx_CreateBucket_ErrBucketExists` | `tx_test.go` | Test | Existing | api_contract.rs:bucket_lifecycle_and_errors; api_contract.rs:create_bucket_rejects_record_key |
| 261 | `TestTx_CreateBucket_ErrBucketNameRequired` | `tx_test.go` | Test | Existing | api_contract.rs:bucket_lifecycle_and_errors |
| 262 | `TestTx_DeleteBucket` | `tx_test.go` | Test | Existing | transaction.rs:deleted_bucket_pages_reclaimed |
| 263 | `TestTx_DeleteBucket_ErrTxClosed` | `tx_test.go` | Test | Existing | transaction.rs:cloned_writable_handles_are_rejected_after_commit |
| 264 | `TestTx_DeleteBucket_ReadOnly` | `tx_test.go` | Test | Existing | transaction.rs:view_rejects_writes |
| 265 | `TestTx_DeleteBucket_NotFound` | `tx_test.go` | Test | Existing | transaction.rs:delete_bucket_matches_reference_kind_errors |
| 266 | `TestTx_ForEach_NoError` | `tx_test.go` | Test | Existing | transaction.rs:tx_for_each_buckets |
| 267 | `TestTx_ForEach_WithError` | `tx_test.go` | Test | Existing | api_parity.rs:for_each_errors_short_circuit_at_the_first_callback |
| 268 | `TestTx_OnCommit` | `tx_test.go` | Test | Existing | transaction.rs:on_commit_handler_runs |
| 269 | `TestTx_OnCommit_Rollback` | `tx_test.go` | Test | Existing | api_parity.rs:on_commit_not_invoked_after_rollback |
| 270 | `TestTx_CopyFile` | `tx_test.go` | Test | Existing | transaction.rs:copy_file_and_same_file_rejection; transaction.rs:copy_file_rejects_final_symlink; interop.rs:go_reads_rust_copy_file |
| 271 | `TestTx_CopyFile_Error_Meta` | `tx_test.go` | Test | Existing | api_parity.rs:write_to_propagates_meta_writer_error |
| 272 | `TestTx_CopyFile_Error_Normal` | `tx_test.go` | Test | Existing | api_parity.rs:write_to_propagates_data_writer_error |
| 273 | `TestTx_Rollback` | `tx_test.go` | Test | Existing | transaction.rs:rollback_discards_changes; transaction.rs:manual_rollback_discards |
| 274 | `TestTx_releaseRange` | `tx_test.go` | Test | Existing | src/freelist.rs:release_pending_pages_extent_between_readers; durability_parity.rs:freelist_modes_share_inline_overflow_and_multipage_file_compatibility |
| 275 | `ExampleTx_Rollback` | `tx_test.go` | Example | Existing | examples/tx_rollback.rs:main; examples/grouped_tx_durability_workflow.rs:main; transaction.rs:manual_rollback_discards |
| 276 | `ExampleTx_CopyFile` | `tx_test.go` | Example | Existing | examples/tx_copy_file.rs:main; examples/grouped_tx_durability_workflow.rs:main; transaction.rs:copy_file_and_same_file_rejection |
| 277 | `TestTxStats_GetAndIncAtomically` | `tx_test.go` | Test | Existing | transaction.rs:transaction_gauges_count_only_read_transactions |
| 278 | `TestTxStats_Sub` | `tx_test.go` | Test | Existing | api_parity.rs:stats_difference_matches_component_wise_reference_semantics |
| 279 | `TestTx_TruncateBeforeWrite` | `tx_test.go` | Test | Existing | transaction.rs:churn_keeps_file_bounded |
| 280 | `TestMlock_DbOpen` | `unix_test.go` | Test | Existing | options.rs:mlock_open_and_write |
| 281 | `TestMlock_DbCanGrow_Small` | `unix_test.go` | Test | Existing | options.rs:mlock_open_and_write; transaction.rs:mmap_growth_past_initial_size |
| 282 | `TestMlock_DbCanGrow_Big` | `unix_test.go` | Test | Existing | options.rs:mlock_open_and_write; options.rs:alloc_size_drives_remap_growth |

## Decision summary

- Rust validation coverage: **282** entry points mapped — all **282** with existing executable evidence (10 direct public-example rows, 228 represented test/benchmark rows, and the 44 Phase 44 ports); zero rows are `Excluded` or planned. Zero rows carry the former close-wait gap (AF-003/T259); bounded deviations remain documented on the stats, freelist-recovery, freelist-panic, and many-DB workload rows. These annotations qualify, rather than inflate, the coverage claim.
- Lock timeout polling is a bounded timing deviation: `FLOCK_RETRY_INTERVAL` is 5 ms versus bbolt's 50 ms `flockRetryTimeout`; the `Timeout` outcome and lock semantics are unchanged (D11/T301).
- Rewrite rule deviation (documented): the Rust arena rewrites a node when it is dirty (plus structural survivors), rather than rewriting every node materialized in a writable transaction; this preserves correctness while commit work stays proportional to touched paths.
- Cursor delete-then-next deviation (CT-5): the Rust cursor returns the record occupying the deleted slot on `next`, while bbolt's node-backed leaf path may skip one record; the differential protocol excludes this step by name.
- Move-into-descendant deviation (CT-4): `Tx::move_bucket` rejects moving a bucket into itself or its descendant with `Error::SameBuckets` before any change, whereas bbolt v1.4.0 accepts the move and loses the bucket; the safe rejection is intercepted in `tests/bucket_namespace.rs`.
- Required new compact parity coverage: **0** entry points.
- Direct public-example rows: **10**; grouped companion workflows: **4** (bucket, cursor, DB transaction forms, transaction durability). Grouped workflows supplement rather than replace direct example rows.
- Formerly excluded non-foundation surface: **44** entry points; all are now mapped to existing ports since CD-15 (2026-12-18) and none is `Excluded`: CLI → `examples/bbolt.rs`/`tests/cli_parity.rs`, surgery → the `surgery` feature/`tests/surgery.rs`, failpoints → `tests/failpoint.rs`, dmflakey/robustness → `tests/powerfailure.rs`, internal helpers → unit tests (Phase 44, T378–T383). Phase 42 (T369) flipped rows 45, 110, 134, 191, 192, 245, 246, and 248 to in-scope (238 / 44 before CD-15). Phase 43 (CD-12, FR-067) adds the 32 non-engine library symbols without changing these counts: the Go corpus has no test for them.
- Conversion-ledger reconciliation: **299** rows = 282 reference entries + 13 functional module-boundary rows + 4 grouped workflow rows.
- Total audited entry points: **282**.

## Verification rules

- Every reference function appears once. The generator asserts the parsed count is exactly 282.
- `Existing` mappings name a Rust integration test, source unit, criterion scenario, example, or concrete internal unit. A mapped artifact must exercise the reference entry point's assertion class — the asserted error kind, return shape, or committed state (FR-058, PCA-005); constant-only or adjacent tests are cited as such and never alone. Rows qualified as partial or bounded-deviation keep the same executable mapping and explicitly state the uncovered portion.
- FR-061 example rows are satisfied by distinct runnable Rust examples and retain executable test evidence.
- Representative `Existing` rows may map to compact parameterized Rust suites rather than duplicating parameterized Go tests one-for-one; every in-scope row has passing executable evidence.
- `Excluded` rows are outside the library API/file-format foundation, require no public Rust counterpart, and cite FR-010 in the decision text.
- No `New required` rows remain; all in-scope mappings are executable Rust coverage or explicit FR-010 exclusions.
