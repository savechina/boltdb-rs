# Changelog

All notable changes to this project are documented in this file. The format is
based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- Pre-beta embedded key-value foundation compatible with the pinned etcd-io/bbolt
  v1.4.0 standard-engine surface, including transactions, nested buckets,
  ordered cursors, sequences, statistics, and copy/write-to workflows.
- Byte-compatible persistent format, recovery, and deterministic verification
  harnesses.
- Reference creation-mode control via `Options::mode(u32)` (Unix permission bits
  for newly created files; existing files and `copy_file` modes are preserved).
- Reference inspection and diagnostic surface: `DB::info`, `DB` `Display`/`Debug`,
  `Bucket::root`, `Bucket::move_bucket` receiver form, `Bucket::fill_percent`/
  `set_fill_percent`, `Tx::inspect`/`Bucket::inspect` (`BucketStructure`),
  `Tx::page` (`PageInfo`, `Error::FreePagesNotLoaded`), `Tx::check`
  (`CheckOptions`, `CheckError`, `hex_kv_stringer`), strict mode
  (`DB::strict_mode`/`set_strict_mode`, `Error::CheckFailed`), deprecated
  `Tx::copy`, and `boltdb::compact`.
- Generated reference symbol ledger (`contracts/reference-symbols.md`, 241
  symbols: 209 provided / 32 excluded) with a bidirectional contract test and
  pinned Go-oracle CI check.

### Compatibility boundary

- The compatibility claim is limited to the pinned bbolt v1.4.0 library
  surface; pluggable logging, `Tx.WriteFlag`, custom `OpenFile`, CLI, surgery,
  and repair workflows are intentionally excluded.
- Bounded workload deviations and the writable-transaction staged statistics
  boundary are recorded in the parity matrix and API contract.
