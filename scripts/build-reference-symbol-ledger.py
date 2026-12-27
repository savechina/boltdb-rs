#!/usr/bin/env python3
"""Build (or check) the bbolt reference public-surface ledger (FR-065).

The ledger enumerates every exported symbol of the pinned bbolt `bbolt`
package and classifies each one as provided by the foundation (with its
Rust form) or excluded (with the reason). The classification lives in this
script so that regeneration is deterministic:

    scripts/build-reference-symbol-ledger.py --bbolt-dir /path/to/bbolt
    scripts/build-reference-symbol-ledger.py --bbolt-dir /path/to/bbolt --check

`--check` exits non-zero when the checked-in ledger differs from a fresh
build, when the oracle is not at the pinned revision, or when a parsed symbol
has no classification (or a classification names no parsed symbol).
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LEDGER = ROOT / "docs/specs/001-bolt-foundation/contracts/reference-symbols.md"
REVISION = "0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb"
VERSION = "v1.4.0"

# Go files of the `bbolt` package that define public API surface.
PACKAGE_FILES = [
    "db.go",
    "tx.go",
    "bucket.go",
    "cursor.go",
    "node.go",
    "errors.go",
    "errors/errors.go",  # the `bbolt/errors` package aliased by errors.go
    "logger.go",
    "compact.go",
    "tx_check.go",
]

# Structs whose exported fields are part of the public surface.
FIELD_STRUCTS = [
    "DB",
    "Tx",
    "Bucket",
    "Options",
    "Stats",
    "Info",
    "TxStats",
    "BucketStats",
    "BucketStructure",
]

# symbol -> (class, foundation form or exclusion reason, contract refs)
# class is "Provided" or "Excluded". "§n" refers to api-contract.md sections.
CLASSIFICATION: dict[str, tuple[str, str, str]] = {
    # --- package-level (db.go) -------------------------------------------
    "pkg:FreelistType": ("Provided", "`FreelistType` enum", "FR-020, §1"),
    "pkg:FreelistArrayType": ("Provided", "`FreelistType::Array`", "FR-020, §1"),
    "pkg:FreelistMapType": ("Provided", "`FreelistType::HashMap`", "FR-020, §1"),
    "pkg:DB": ("Provided", "`DB`", "FR-020, §2"),
    "pkg:Open": (
        "Provided",
        "`DB::open(path)` / `DB::open_with(path, options)`; the creation mode is `Options::mode(u32)` (Phase 41, T356)",
        "FR-001, FR-064, §3",
    ),
    "pkg:Options": ("Provided", "`Options`", "FR-020, §3"),
    "pkg:DefaultOptions": ("Provided", "`Options::default()`", "FR-020, §3"),
    "pkg:Stats": ("Provided", "`Stats`", "FR-038, §7"),
    "pkg:Info": ("Provided", "`Info`", "FR-066b, §3"),
    # --- package-level (tx.go) --------------------------------------------
    "pkg:Tx": ("Provided", "`Tx<'tx>`", "FR-020, §4"),
    "pkg:TxStats": ("Provided", "`TxStats`", "FR-038, §7"),
    # --- package-level (bucket.go) ----------------------------------------
    "pkg:DefaultFillPercent": ("Provided", "`DEFAULT_FILL_PERCENT` (`0.5`, the value of every new bucket handle)", "FR-066a, §1"),
    "pkg:Bucket": ("Provided", "`Bucket<'tx>`", "FR-020, §5"),
    "pkg:BucketStats": ("Provided", "`BucketStats`", "FR-038, §7"),
    "pkg:BucketStructure": ("Provided", "`BucketStructure`", "FR-066d, §5"),
    # --- package-level (cursor.go) ----------------------------------------
    "pkg:Cursor": ("Provided", "`Cursor<'tx>` returning `Option<Entry<'tx>>`", "FR-020, §6"),
    # --- package-level (logger.go) ----------------------------------------
    "pkg:Logger": ("Provided", "`Logger` trait", "FR-067a, §1, §9"),
    "pkg:DefaultLogger": ("Provided", "`DefaultLogger`", "FR-067a, §1, §9"),
    # --- package-level (compact.go) ---------------------------------------
    "pkg:Compact": ("Provided", "`boltdb::compact(dst, src, tx_max_size)`", "FR-066i, §3"),
    # --- errors (errors.go; alias of the bbolt/errors package) -----------
    "pkg:ErrDatabaseNotOpen": ("Provided", "`Error::DatabaseNotOpen`", "FR-015, §8"),
    "pkg:ErrInvalid": ("Provided", "`Error::Invalid`", "FR-015, §8"),
    "pkg:ErrInvalidMapping": ("Provided", "`Error::InvalidMapping`", "FR-015, §8"),
    "pkg:ErrVersionMismatch": ("Provided", "`Error::VersionMismatch`", "FR-015, §8"),
    "pkg:ErrChecksum": ("Provided", "`Error::Checksum`", "FR-015, §8"),
    "pkg:ErrTimeout": ("Provided", "`Error::Timeout`", "FR-015, §8"),
    "pkg:ErrTxNotWritable": ("Provided", "`Error::TxNotWritable`", "FR-015, §8"),
    "pkg:ErrTxClosed": ("Provided", "`Error::TxClosed`", "FR-015, §8"),
    "pkg:ErrDatabaseReadOnly": ("Provided", "`Error::DatabaseReadOnly`", "FR-015, §8"),
    "pkg:ErrFreePagesNotLoaded": ("Provided", "root alias `ErrFreePagesNotLoaded` → `Error::FreePagesNotLoaded`", "FR-066e, §8"),
    "pkg:ErrBucketNotFound": ("Provided", "`Error::BucketNotFound`", "FR-015, §8"),
    "pkg:ErrBucketExists": ("Provided", "`Error::BucketExists`", "FR-015, §8"),
    "pkg:ErrBucketNameRequired": ("Provided", "`Error::BucketNameRequired`", "FR-015, §8"),
    "pkg:ErrKeyRequired": ("Provided", "`Error::KeyRequired`", "FR-015, §8"),
    "pkg:ErrKeyTooLarge": ("Provided", "`Error::KeyTooLarge`", "FR-015, §8"),
    "pkg:ErrValueTooLarge": ("Provided", "`Error::ValueTooLarge`", "FR-015, §8"),
    "pkg:ErrIncompatibleValue": ("Provided", "`Error::IncompatibleValue`", "FR-015, §8"),
    # --- DB fields ---------------------------------------------------------
    "DB.StrictMode": ("Provided", "`DB::strict_mode` / `DB::set_strict_mode` (commit runs `check`; failure is `Error::CheckFailed`)", "FR-066g, §3"),
    "DB.NoSync": ("Provided", "`DB::no_sync` / `DB::set_no_sync`", "FR-004, §3"),
    "DB.NoFreelistSync": ("Provided", "`Options::no_freelist_sync` (open-time)", "FR-004, §3"),
    "DB.FreelistType": ("Provided", "`Options::freelist_type` (open-time)", "FR-039, §3"),
    "DB.NoGrowSync": ("Provided", "`Options::no_grow_sync` (open-time)", "FR-043, §3"),
    "DB.PreLoadFreelist": ("Provided", "`Options::pre_load_freelist` (open-time)", "FR-046, §3"),
    "DB.MmapFlags": ("Provided", "`Options::mmap_flags` (open-time)", "FR-046, §3"),
    "DB.MaxBatchSize": ("Provided", "`DB::max_batch_size` / `DB::set_max_batch_size`", "FR-037, §3"),
    "DB.MaxBatchDelay": ("Provided", "`DB::max_batch_delay` / `DB::set_max_batch_delay`", "FR-037, §3"),
    "DB.AllocSize": ("Provided", "`DB::alloc_size` / `DB::set_alloc_size`", "FR-043, §3"),
    "DB.Mlock": ("Provided", "`Options::mlock` (open-time)", "FR-046, §3"),
    # --- DB methods --------------------------------------------------------
    "DB.Path": ("Provided", "`DB::path`", "FR-010, §3"),
    "DB.GoString": ("Provided", "`Debug` for `DB` (Rust-specific: same text as `Display`; reference `GoString()` is `bolt.DB{path:\"<path>\"}`)", "FR-066b, §3"),
    "DB.String": ("Provided", "`Display` for `DB` (`DB<\"<path>\">`)", "FR-066b, §3"),
    "DB.Close": ("Provided", "`DB::close`", "FR-004, §3"),
    "DB.Begin": ("Provided", "`DB::begin` (read) / `DB::begin_writable`", "FR-005, §3"),
    "DB.Logger": ("Provided", "`DB::logger`", "FR-067a/FR-067b, §3, §9"),
    "DB.Update": ("Provided", "`DB::update`", "FR-020, §3"),
    "DB.View": ("Provided", "`DB::view`", "FR-020, §3"),
    "DB.Batch": ("Provided", "`DB::batch`", "FR-037, §3"),
    "DB.Sync": ("Provided", "`DB::sync`", "FR-004, §3"),
    "DB.Stats": ("Provided", "`DB::stats`", "FR-038, §3"),
    "DB.Info": ("Provided", "`DB::info`", "FR-066b, §3"),
    "DB.IsReadOnly": ("Provided", "`DB::is_read_only`", "FR-005, §3"),
    # --- Options -----------------------------------------------------------
    "Options.Timeout": ("Provided", "`Options::timeout`", "FR-014, §3"),
    "Options.NoGrowSync": ("Provided", "`Options::no_grow_sync`", "FR-043, §3"),
    "Options.NoFreelistSync": ("Provided", "`Options::no_freelist_sync`", "FR-004, §3"),
    "Options.PreLoadFreelist": ("Provided", "`Options::pre_load_freelist`", "FR-046, §3"),
    "Options.FreelistType": ("Provided", "`Options::freelist_type`", "FR-039, §3"),
    "Options.ReadOnly": ("Provided", "`Options::read_only`", "FR-005, §3"),
    "Options.MmapFlags": ("Provided", "`Options::mmap_flags`", "FR-046, §3"),
    "Options.InitialMmapSize": ("Provided", "`Options::initial_mmap_size`", "FR-046, §3"),
    "Options.PageSize": ("Provided", "`Options::page_size`", "FR-001, §3"),
    "Options.NoSync": ("Provided", "`Options::no_sync`", "FR-004, §3"),
    "Options.OpenFile": ("Provided", "`Options::open_file(OpenFileHook)`", "FR-067e, §3, §9"),
    "Options.Mlock": ("Provided", "`Options::mlock`", "FR-046, §3"),
    "Options.Logger": ("Provided", "`Options::logger(Arc<dyn Logger>)`", "FR-067a, §3, §9"),
    "Options.String": ("Provided", "`core::fmt::Debug` for `Options`", "FR-020, §3"),
    # --- Stats -------------------------------------------------------------
    "Stats.TxStats": ("Provided", "`Stats::tx_stats`", "FR-038, §7"),
    "Stats.FreePageN": ("Provided", "`Stats::free_page_n`", "FR-038, §7"),
    "Stats.PendingPageN": ("Provided", "`Stats::pending_page_n`", "FR-038, §7"),
    "Stats.FreeAlloc": ("Provided", "`Stats::free_alloc`", "FR-038, §7"),
    "Stats.FreelistInuse": ("Provided", "`Stats::freelist_inuse`", "FR-038, §7"),
    "Stats.TxN": ("Provided", "`Stats::tx_n`", "FR-038, §7"),
    "Stats.OpenTxN": ("Provided", "`Stats::open_tx_n`", "FR-038, §7"),
    "Stats.Sub": ("Provided", "`Stats::difference` (gauge copy rule in §7)", "FR-038, §7"),
    "Info.Data": ("Provided", "`Info::mapped_bytes` (CD-11: byte length instead of the mmap base address)", "FR-066b, §3"),
    "Info.PageSize": ("Provided", "`Info::page_size`", "FR-066b, §3"),
    # --- Tx ----------------------------------------------------------------
    "Tx.WriteFlag": ("Provided", "`Tx::write_flag` / `Tx::set_write_flag`", "FR-067d, §4, §9"),
    "Tx.ID": ("Provided", "`Tx::id`", "FR-020, §4"),
    "Tx.DB": ("Provided", "`Tx::db`", "FR-020, §4"),
    "Tx.Size": ("Provided", "`Tx::size`", "FR-020, §4"),
    "Tx.Writable": ("Provided", "`Tx::is_writable`", "FR-005, §4"),
    "Tx.Cursor": ("Provided", "`Tx::cursor`", "FR-012, §4"),
    "Tx.Stats": ("Provided", "`Tx::stats`", "FR-038, §4"),
    "Tx.Inspect": ("Provided", "`Tx::inspect`", "FR-066d, §4"),
    "Tx.Bucket": ("Provided", "`Tx::bucket`", "FR-011, §4"),
    "Tx.CreateBucket": ("Provided", "`Tx::create_bucket`", "FR-011, §4"),
    "Tx.CreateBucketIfNotExists": ("Provided", "`Tx::create_bucket_if_not_exists`", "FR-011, §4"),
    "Tx.DeleteBucket": ("Provided", "`Tx::delete_bucket`", "FR-011, §4"),
    "Tx.MoveBucket": ("Provided", "`Tx::move_bucket` with `Option<&Bucket>` handles", "FR-035, §4"),
    "Tx.ForEach": ("Provided", "`Tx::for_each`", "FR-012, §4"),
    "Tx.OnCommit": ("Provided", "`Tx::on_commit`", "FR-008, §4"),
    "Tx.Commit": ("Provided", "`Tx::commit`", "FR-008, §4"),
    "Tx.Rollback": ("Provided", "`Tx::rollback`", "FR-019, §4"),
    "Tx.Copy": ("Provided", "`Tx::copy` (`#[deprecated]` alias of `Tx::write_to`)", "FR-066h, §4"),
    "Tx.WriteTo": ("Provided", "`Tx::write_to` returning `Result<()>` (AF-017)", "FR-036, §4"),
    "Tx.CopyFile": ("Provided", "`Tx::copy_file` preserving the source mode (AF-017)", "FR-036, §4"),
    "Tx.Page": ("Provided", "`Tx::page`", "FR-066e, §4"),
    # --- TxStats -----------------------------------------------------------
    "TxStats.Sub": ("Provided", "`TxStats::difference`", "FR-038, §7"),
    "TxStats.GetPageCount": ("Provided", "`TxStats::page_count`", "FR-038, §7"),
    "TxStats.GetPageAlloc": ("Provided", "`TxStats::page_alloc`", "FR-038, §7"),
    "TxStats.GetCursorCount": ("Provided", "`TxStats::cursor_count`", "FR-038, §7"),
    "TxStats.GetNodeCount": ("Provided", "`TxStats::node_count`", "FR-038, §7"),
    "TxStats.GetNodeDeref": ("Provided", "`TxStats::node_deref`", "FR-038, §7"),
    "TxStats.GetRebalance": ("Provided", "`TxStats::rebalance`", "FR-038, §7"),
    "TxStats.GetRebalanceTime": ("Provided", "`TxStats::rebalance_time_ns`", "FR-038, §7"),
    "TxStats.GetSplit": ("Provided", "`TxStats::split`", "FR-038, §7"),
    "TxStats.GetSpill": ("Provided", "`TxStats::spill`", "FR-038, §7"),
    "TxStats.GetSpillTime": ("Provided", "`TxStats::spill_time_ns`", "FR-038, §7"),
    "TxStats.GetWrite": ("Provided", "`TxStats::write`", "FR-038, §7"),
    "TxStats.GetWriteTime": ("Provided", "`TxStats::write_time_ns`", "FR-038, §7"),
    "TxStats.IncPageCount": ("Provided", "public `page_count` field (engine increments internally)", "FR-038, §7"),
    "TxStats.IncPageAlloc": ("Provided", "public `page_alloc` field (engine increments internally)", "FR-038, §7"),
    "TxStats.IncCursorCount": ("Provided", "public `cursor_count` field (engine increments internally)", "FR-038, §7"),
    "TxStats.IncNodeCount": ("Provided", "public `node_count` field (engine increments internally)", "FR-038, §7"),
    "TxStats.IncNodeDeref": ("Provided", "public `node_deref` field (engine increments internally)", "FR-038, §7"),
    "TxStats.IncRebalance": ("Provided", "public `rebalance` field (engine increments internally)", "FR-038, §7"),
    "TxStats.IncRebalanceTime": ("Provided", "public `rebalance_time_ns` field (engine increments internally)", "FR-038, §7"),
    "TxStats.IncSplit": ("Provided", "public `split` field (engine increments internally)", "FR-038, §7"),
    "TxStats.IncSpill": ("Provided", "public `spill` field (engine increments internally)", "FR-038, §7"),
    "TxStats.IncSpillTime": ("Provided", "public `spill_time_ns` field (engine increments internally)", "FR-038, §7"),
    "TxStats.IncWrite": ("Provided", "public `write` field (engine increments internally)", "FR-038, §7"),
    "TxStats.IncWriteTime": ("Provided", "public `write_time_ns` field (engine increments internally)", "FR-038, §7"),
    # --- Bucket ------------------------------------------------------------
    "Bucket.FillPercent": ("Provided", "`Bucket::fill_percent` / `Bucket::set_fill_percent(f64)`", "FR-066a, §5"),
    "Bucket.Tx": ("Provided", "`Bucket::tx`", "FR-020, §5"),
    "Bucket.Root": ("Provided", "`Bucket::root`", "FR-066c, §5"),
    "Bucket.Writable": ("Provided", "`Bucket::is_writable`", "FR-005, §5"),
    "Bucket.Cursor": ("Provided", "`Bucket::cursor`", "FR-012, §5"),
    "Bucket.Bucket": ("Provided", "`Bucket::bucket`", "FR-011, §5"),
    "Bucket.CreateBucket": ("Provided", "`Bucket::create_bucket`", "FR-011, §5"),
    "Bucket.CreateBucketIfNotExists": ("Provided", "`Bucket::create_bucket_if_not_exists`", "FR-011, §5"),
    "Bucket.DeleteBucket": ("Provided", "`Bucket::delete_bucket`", "FR-011, §5"),
    "Bucket.MoveBucket": ("Provided", "`Bucket::move_bucket` receiver form (CD-10 supersedes the FR-035 omission)", "FR-066c, §5"),
    "Bucket.Inspect": ("Provided", "`Bucket::inspect`", "FR-066d, §5"),
    "Bucket.Get": ("Provided", "`Bucket::get` returning `Option<&'tx [u8]>`", "FR-009, §5"),
    "Bucket.Put": ("Provided", "`Bucket::put`", "FR-009, §5"),
    "Bucket.Delete": ("Provided", "`Bucket::delete`", "FR-009, §5"),
    "Bucket.Sequence": ("Provided", "`Bucket::sequence`", "FR-011, §5"),
    "Bucket.SetSequence": ("Provided", "`Bucket::set_sequence`", "FR-011, §5"),
    "Bucket.NextSequence": ("Provided", "`Bucket::next_sequence`", "FR-011, §5"),
    "Bucket.ForEach": ("Provided", "`Bucket::for_each`", "FR-012, §5"),
    "Bucket.ForEachBucket": ("Provided", "`Bucket::for_each_bucket`", "FR-012, §5"),
    "Bucket.Stats": ("Provided", "`Bucket::stats`", "FR-038, §5"),
    # --- BucketStats -------------------------------------------------------
    "BucketStats.BranchPageN": ("Provided", "`BucketStats::branch_page_n`", "FR-038, §7"),
    "BucketStats.BranchOverflowN": ("Provided", "`BucketStats::branch_overflow_n`", "FR-038, §7"),
    "BucketStats.LeafPageN": ("Provided", "`BucketStats::leaf_page_n`", "FR-038, §7"),
    "BucketStats.LeafOverflowN": ("Provided", "`BucketStats::leaf_overflow_n`", "FR-038, §7"),
    "BucketStats.KeyN": ("Provided", "`BucketStats::key_n`", "FR-038, §7"),
    "BucketStats.Depth": ("Provided", "`BucketStats::depth`", "FR-038, §7"),
    "BucketStats.BranchAlloc": ("Provided", "`BucketStats::branch_alloc`", "FR-038, §7"),
    "BucketStats.BranchInuse": ("Provided", "`BucketStats::branch_inuse`", "FR-038, §7"),
    "BucketStats.LeafAlloc": ("Provided", "`BucketStats::leaf_alloc`", "FR-038, §7"),
    "BucketStats.LeafInuse": ("Provided", "`BucketStats::leaf_inuse`", "FR-038, §7"),
    "BucketStats.BucketN": ("Provided", "`BucketStats::bucket_n`", "FR-038, §7"),
    "BucketStats.InlineBucketN": ("Provided", "`BucketStats::inline_bucket_n`", "FR-038, §7"),
    "BucketStats.InlineBucketInuse": ("Provided", "`BucketStats::inline_bucket_inuse`", "FR-038, §7"),
    "BucketStats.Add": ("Provided", "`BucketStats::add`", "FR-038, §7"),
    "BucketStructure.Name": ("Provided", "`BucketStructure::name`", "FR-066d, §5"),
    "BucketStructure.KeyN": ("Provided", "`BucketStructure::key_n`", "FR-066d, §5"),
    "BucketStructure.Children": ("Provided", "`BucketStructure::children`", "FR-066d, §5"),
    # --- Cursor ------------------------------------------------------------
    "Cursor.Bucket": ("Provided", "`Cursor::bucket`", "FR-020, §6"),
    "Cursor.First": ("Provided", "`Cursor::first`", "FR-012, §6"),
    "Cursor.Last": ("Provided", "`Cursor::last`", "FR-012, §6"),
    "Cursor.Next": ("Provided", "`Cursor::next`", "FR-012, §6"),
    "Cursor.Prev": ("Provided", "`Cursor::prev`", "FR-012, §6"),
    "Cursor.Seek": ("Provided", "`Cursor::seek`", "FR-012, §6"),
    "Cursor.Delete": ("Provided", "`Cursor::delete`", "FR-009, §6"),
    # --- Logger interface (pluggable logging) ------------------------------
    "Logger.Debug": ("Provided", "`Logger::debug`", "FR-067a, §9"),
    "Logger.Debugf": ("Provided", "`Logger::debugf`", "FR-067a, §9"),
    "Logger.Info": ("Provided", "`Logger::info`", "FR-067a, §9"),
    "Logger.Infof": ("Provided", "`Logger::infof`", "FR-067a, §9"),
    "Logger.Error": ("Provided", "`Logger::error`", "FR-067a, §9"),
    "Logger.Errorf": ("Provided", "`Logger::errorf`", "FR-067a, §9"),
    "Logger.Warning": ("Provided", "`Logger::warning`", "FR-067a, §9"),
    "Logger.Warningf": ("Provided", "`Logger::warningf`", "FR-067a, §9"),
    "Logger.Fatal": ("Provided", "`Logger::fatal`", "FR-067a, §9"),
    "Logger.Fatalf": ("Provided", "`Logger::fatalf`", "FR-067a, §9"),
    "Logger.Panic": ("Provided", "`Logger::panic`", "FR-067a, §9"),
    "Logger.Panicf": ("Provided", "`Logger::panicf`", "FR-067a, §9"),
    "DefaultLogger.EnableTimestamps": ("Provided", "`DefaultLogger::enable_timestamps`", "FR-067a, §9"),
    "DefaultLogger.EnableDebug": ("Provided", "`DefaultLogger::enable_debug`", "FR-067a, §9"),
    "DefaultLogger.Debug": ("Provided", "`DefaultLogger::debug`", "FR-067a, §9"),
    "DefaultLogger.Debugf": ("Provided", "`DefaultLogger::debugf`", "FR-067a, §9"),
    "DefaultLogger.Info": ("Provided", "`DefaultLogger::info`", "FR-067a, §9"),
    "DefaultLogger.Infof": ("Provided", "`DefaultLogger::infof`", "FR-067a, §9"),
    "DefaultLogger.Error": ("Provided", "`DefaultLogger::error`", "FR-067a, §9"),
    "DefaultLogger.Errorf": ("Provided", "`DefaultLogger::errorf`", "FR-067a, §9"),
    "DefaultLogger.Warning": ("Provided", "`DefaultLogger::warning`", "FR-067a, §9"),
    "DefaultLogger.Warningf": ("Provided", "`DefaultLogger::warningf`", "FR-067a, §9"),
    "DefaultLogger.Fatal": ("Provided", "`DefaultLogger::fatal`", "FR-067a, §9"),
    "DefaultLogger.Fatalf": ("Provided", "`DefaultLogger::fatalf`", "FR-067a, §9"),
    "DefaultLogger.Panic": ("Provided", "`DefaultLogger::panic`", "FR-067a, §9"),
    "DefaultLogger.Panicf": ("Provided", "`DefaultLogger::panicf`", "FR-067a, §9"),
    # --- limits (bucket.go) ------------------------------------------------
    "pkg:MaxKeySize": ("Provided", "`MAX_KEY_SIZE`", "FR-013, §1"),
    "pkg:MaxValueSize": ("Provided", "`MAX_VALUE_SIZE`", "FR-013, §1"),
    # --- TxStats exported fields (read atomically through Get*) ------------
    "TxStats.PageCount": ("Provided", "`TxStats::page_count`", "FR-038, §7"),
    "TxStats.PageAlloc": ("Provided", "`TxStats::page_alloc`", "FR-038, §7"),
    "TxStats.CursorCount": ("Provided", "`TxStats::cursor_count`", "FR-038, §7"),
    "TxStats.NodeCount": ("Provided", "`TxStats::node_count`", "FR-038, §7"),
    "TxStats.NodeDeref": ("Provided", "`TxStats::node_deref`", "FR-038, §7"),
    "TxStats.Rebalance": ("Provided", "`TxStats::rebalance`", "FR-038, §7"),
    "TxStats.RebalanceTime": ("Provided", "`TxStats::rebalance_time_ns`", "FR-038, §7"),
    "TxStats.Split": ("Provided", "`TxStats::split`", "FR-038, §7"),
    "TxStats.Spill": ("Provided", "`TxStats::spill`", "FR-038, §7"),
    "TxStats.SpillTime": ("Provided", "`TxStats::spill_time_ns`", "FR-038, §7"),
    "TxStats.Write": ("Provided", "`TxStats::write`", "FR-038, §7"),
    "TxStats.WriteTime": ("Provided", "`TxStats::write_time_ns`", "FR-038, §7"),
    # --- bbolt/errors package (aliased by errors.go; reachable from Tx.MoveBucket) ---
    "errors:ErrDatabaseNotOpen": ("Provided", "root alias `ErrDatabaseNotOpen` → `Error::DatabaseNotOpen`", "FR-015, §8"),
    "errors:ErrInvalid": ("Provided", "root alias `ErrInvalid` → `Error::Invalid`", "FR-015, §8"),
    "errors:ErrInvalidMapping": ("Provided", "root alias `ErrInvalidMapping` → `Error::InvalidMapping`", "FR-015, §8"),
    "errors:ErrVersionMismatch": ("Provided", "root alias `ErrVersionMismatch` → `Error::VersionMismatch`", "FR-015, §8"),
    "errors:ErrChecksum": ("Provided", "root alias `ErrChecksum` → `Error::Checksum`", "FR-015, §8"),
    "errors:ErrTimeout": ("Provided", "root alias `ErrTimeout` → `Error::Timeout`", "FR-015, §8"),
    "errors:ErrTxNotWritable": ("Provided", "root alias `ErrTxNotWritable` → `Error::TxNotWritable`", "FR-015, §8"),
    "errors:ErrTxClosed": ("Provided", "root alias `ErrTxClosed` → `Error::TxClosed`", "FR-015, §8"),
    "errors:ErrDatabaseReadOnly": ("Provided", "root alias `ErrDatabaseReadOnly` → `Error::DatabaseReadOnly`", "FR-015, §8"),
    "errors:ErrFreePagesNotLoaded": ("Provided", "`Error::FreePagesNotLoaded` (returned by `Tx::page` without a loaded freelist)", "FR-066e, §8"),
    "errors:ErrBucketNotFound": ("Provided", "root alias `ErrBucketNotFound` → `Error::BucketNotFound`", "FR-015, §8"),
    "errors:ErrBucketExists": ("Provided", "root alias `ErrBucketExists` → `Error::BucketExists`", "FR-015, §8"),
    "errors:ErrBucketNameRequired": ("Provided", "root alias `ErrBucketNameRequired` → `Error::BucketNameRequired`", "FR-015, §8"),
    "errors:ErrKeyRequired": ("Provided", "root alias `ErrKeyRequired` → `Error::KeyRequired`", "FR-015, §8"),
    "errors:ErrKeyTooLarge": ("Provided", "root alias `ErrKeyTooLarge` → `Error::KeyTooLarge`", "FR-015, §8"),
    "errors:ErrValueTooLarge": ("Provided", "root alias `ErrValueTooLarge` → `Error::ValueTooLarge`", "FR-015, §8"),
    "errors:ErrIncompatibleValue": ("Provided", "root alias `ErrIncompatibleValue` → `Error::IncompatibleValue`", "FR-015, §8"),
    "errors:ErrSameBuckets": ("Provided", "`Error::SameBuckets` (returned by `Tx::move_bucket`)", "FR-035, §8"),
    "errors:ErrDifferentDB": ("Provided", "`Error::DifferentDB` (returned by `Tx::move_bucket`)", "FR-035, §8"),    # --- Tx.Check surface (tx_check.go) ------------------------------------
    "Tx.Check": ("Provided", "`Tx::check(CheckOptions) -> Vec<CheckError>` (CD-11: vector instead of a channel)", "FR-066f, §4"),
    "pkg:CheckOption": ("Provided", "`CheckOptions` struct (`page_id`, renderers)", "FR-066f, §4"),
    "pkg:WithKVStringer": ("Provided", "`CheckOptions::key_to_string` / `value_to_string` function pointers (CD-11: no public trait)", "FR-066f, §4"),
    "pkg:WithPageId": ("Provided", "`CheckOptions::page_id` field (`Option<u64>`)", "FR-066f, §4"),
    "pkg:KVStringer": ("Provided", "`fn(&[u8]) -> String` function pointers (CD-11: no public trait)", "FR-066f, §4"),
    "pkg:HexKVStringer": ("Provided", "`hex_kv_stringer()` (default renderer)", "FR-066f, §4"),
    "KVStringer.KeyToString": ("Provided", "`CheckOptions::key_to_string`", "FR-066f, §4"),
    "KVStringer.ValueToString": ("Provided", "`CheckOptions::value_to_string`", "FR-066f, §4"),
}

# Receivers of exported methods on unexported types are not public API.
UNEXPORTED_RECEIVERS = {"nodes", "panicked", "hexKvStringer"}


def parse_symbols(oracle: Path) -> list[tuple[str, str, str]]:
    """Return (symbol key, kind, "file:line") for every exported symbol."""
    symbols: list[tuple[str, str, str]] = []
    for name in PACKAGE_FILES:
        path = oracle / name
        if not path.exists():
            sys.exit(f"oracle file missing: {path}")
        lines = path.read_text().splitlines()
        pkg_prefix = f"{name.split('/')[0]}:" if "/" in name else "pkg:"
        struct: str | None = None
        interface: str | None = None
        for number, line in enumerate(lines, 1):
            stripped = line.strip()
            if struct is not None:
                if stripped.startswith("}"):
                    struct = None
                    continue
                field = re.match(r"^([A-Z]\w*)\s+[\w\.\[\]\*{} ]+", stripped)
                if field and struct in FIELD_STRUCTS:
                    symbols.append((f"{struct}.{field.group(1)}", "field", f"{name}:{number}"))
                continue
            if interface is not None:
                if stripped.startswith("}"):
                    interface = None
                    continue
                method = re.match(r"^([A-Z]\w*)\(", stripped)
                if method:
                    symbols.append((f"{interface}.{method.group(1)}", "method", f"{name}:{number}"))
                continue
            type_match = re.match(r"^type ([A-Z]\w*) struct \{", line)
            if type_match:
                struct = type_match.group(1)
                symbols.append((f"{pkg_prefix}{struct}", "type", f"{name}:{number}"))
                continue
            interface_match = re.match(r"^type ([A-Z]\w+) interface \{", line)
            if interface_match:
                interface = interface_match.group(1)
                symbols.append((f"{pkg_prefix}{interface}", "type", f"{name}:{number}"))
                continue
            package = re.match(r"^(func|type|var|const) ([A-Z]\w*)", line)
            if package:
                symbols.append((f"{pkg_prefix}{package.group(2)}", package.group(1), f"{name}:{number}"))
                continue
            member = re.match(r"^\s*([A-Z]\w*)\s*=", line)
            if member and name in ("db.go", "bucket.go", "errors.go", "errors/errors.go"):
                symbols.append((f"{pkg_prefix}{member.group(1)}", "const/var", f"{name}:{number}"))
                continue
            method = re.match(r"^func \((?:\w+ )?\*?(\w+)\) ([A-Z]\w*)\(", line)
            if method and method.group(1) not in UNEXPORTED_RECEIVERS:
                symbols.append(
                    (f"{method.group(1)}.{method.group(2)}", "method", f"{name}:{number}")
                )
    return symbols


def oracle_revision(oracle: Path) -> str:
    return subprocess.run(
        ["git", "-C", str(oracle), "rev-parse", "HEAD"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()


def render(symbols: list[tuple[str, str, str]]) -> str:
    provided = sum(1 for key, _, _ in symbols if CLASSIFICATION[key][0] == "Provided")
    excluded = len(symbols) - provided
    out = [
        "# bbolt v1.4.0 Reference Public-Surface Ledger (FR-065)",
        "",
        "Reference: etcd-io/bbolt `v1.4.0`, commit",
        f"`{REVISION}`. Generated by `scripts/build-reference-symbol-ledger.py`",
        "from the pinned Go oracle; do not edit rows by hand. Regenerate with",
        "`scripts/build-reference-symbol-ledger.py --bbolt-dir <bbolt>` and verify with",
        "`--check` (`tests/reference_surface.rs` checks the same classification).",
        "",
        "Every exported symbol of the `bbolt` package is classified as `Provided`",
        "(with its `boltdb` foundation form) or `Excluded` (with the reason and the",
        "`api-contract.md` section that records it). Every `Provided` row is required",
        "by `tests/reference_surface.rs`.",
        "",
        f"Symbols: **{len(symbols)}** — {provided} provided, {excluded} excluded.",
        "",
        "| # | Symbol | Kind | Go source | Class | Foundation form / exclusion reason | Contract |",
        "|--:|---|---|---|---|---|---|",
    ]
    for index, (key, kind, source) in enumerate(symbols, 1):
        class_name, form, contract = CLASSIFICATION[key]
        out.append(
            f"| {index} | `{key}` | {kind} | `{source}` | {class_name} | {form} | {contract} |"
        )
    out.append("")
    return "\n".join(out)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bbolt-dir", required=True, type=Path, help="path to the bbolt checkout")
    parser.add_argument("--check", action="store_true", help="compare with the checked-in ledger")
    parser.add_argument("--output", type=Path, default=LEDGER)
    args = parser.parse_args()

    revision = oracle_revision(args.bbolt_dir)
    if revision != REVISION:
        sys.exit(f"oracle revision {revision} is not the pinned {REVISION}")
    describe = subprocess.run(
        ["git", "-C", str(args.bbolt_dir), "describe", "--tags", "--exact-match"],
        capture_output=True,
        text=True,
    )
    if describe.returncode == 0:
        tag = describe.stdout.strip()
        if tag != VERSION:
            sys.exit(f"oracle describe {tag!r} is not {VERSION}")
    # A shallow checkout may not carry tags; the exact pinned commit above is
    # authoritative for those checkouts.

    symbols = parse_symbols(args.bbolt_dir)
    parsed = {key for key, _, _ in symbols}
    if len(parsed) != len(symbols):
        sys.exit("duplicate symbol keys parsed from the oracle")
    unclassified = sorted(parsed - set(CLASSIFICATION))
    stale = sorted(set(CLASSIFICATION) - parsed)
    if unclassified:
        sys.exit(f"unclassified oracle symbols: {unclassified}")
    if stale:
        sys.exit(f"classification entries name no oracle symbol: {stale}")

    text = render(symbols)
    if args.check:
        current = args.output.read_text() if args.output.exists() else ""
        if current != text:
            sys.exit(
                f"{args.output} is stale; regenerate with "
                f"{Path(__file__).name} --bbolt-dir {args.bbolt_dir}"
            )
        print(f"reference ledger up to date ({len(symbols)} symbols)")
        return
    args.output.write_text(text)
    print(f"wrote {args.output} ({len(symbols)} symbols)")


if __name__ == "__main__":
    main()
