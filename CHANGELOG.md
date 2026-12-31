# Changelog

All notable changes to this project are documented in this file. The format is
based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [0.0.2] - 2027-01-01

### Breaking changes

Upgrading from [0.0.1 — Pre-beta embedded key-value foundation](https://github.com/savechina/boltdb-rs/releases/tag/v0.0.1)
to 0.0.2 may require Rust source changes. Existing database files need no conversion.

- Values returned by `Bucket::get` borrow the bucket. Cursor entries borrow
  the cursor. Keep the handle alive or copy the bytes if they must outlive it.
  See [Migrating borrowed reads](https://github.com/savechina/boltdb-rs/blob/9f325201160f94675c7dcbfbae7d5d5512463117/docs/unsafe.md#migrating-borrowed-reads-002).
- Managed transactions reject manual commit or rollback through a clone.
  Return the callback result to the transaction manager and handle the new
  `Error::TxManaged` variant in exhaustive matches.
- `DefaultLogger::with_writer` now accepts any owned `Write + Send + 'static`
  sink. Boxed writers still work. Function pointers may need an explicit
  writer type or a closure.

### Changed

- Deleting records now uses the original bucket fill percentage for
  rebalancing, matching bbolt v1.4.0. Splits still clamp it to `[0.1, 1.0]`.
  Existing files need no conversion.

- Snapshot exports and compaction stream data to bound memory use. If a
  source scan fails during compaction, discard the partially committed
  destination before retrying.
- Read transactions keep their original snapshot across file remapping.
  Outstanding handles can retain the file lock after `DB::close`. Drop all
  handles before reopening the file.
- Debug builds require explicit opt-in through `Options::test_write_fault`
  to simulate lost, short or failed writes.

### Security

- Require `memmap2` 0.9.12 or later in the 0.9 series. Update the locked
  `rustix` 1.x dependency to 1.1.7. Applications with their own lockfiles
  should check both dependencies against RustSec.

### Fixed

- `Tx::write_to` and `Tx::copy_file` put the current snapshot on metadata
  page zero for both odd and even transaction IDs, matching bbolt v1.4.0.
  A failed backup preserves the previous destination until replacement
  and leaves unrelated files untouched.
- Compaction and checked scans report traversal errors instead of silently
  omitting records. Recovery keeps both metadata caches usable when only
  one on-disk metadata page is valid.
- Bulk inserts avoid repeatedly copying the remaining entries. File growth
  reserves an extra page and follows bbolt's allocation sizes after retries.
  Emptying a deep bucket preserves its sequence and processes moved children
  before converting the bucket to inline storage.
- Failed batch callbacks retry on the submitting thread, which receives
  the result or panic. Other submissions can still commit.
- On 64-bit Windows, database locks use the same byte range as bbolt,
  allowing snapshot reads without locking the data pages.
- The `bbolt` example escapes bucket names in `inspect` like Go and rejects
  invalid benchmark sizes before creating files.

### Compatibility and verification

- Of 299 comparison cases against bbolt v1.4.0, 297 matched directly.
  Two use engine-specific expectations. Rust clears stale freelist cache
  entries and lets a writer complete a remap while an older reader stays
  open. The skipped upstream `TestOpen_MetaInitWriteError` is covered by
  a derived fault scenario.
- Release checks validate the packaged crate with external consumers,
  compare public APIs and require a successful CI run for the candidate.
  Evidence refresh rejects stale or modified verification inputs.
- The repository stores the full verification report as gzip. Run
  `python3 scripts/verification_report.py` to stream the original JSON.
  The verification runner also writes plain JSON under `target/verification/`.

## [0.0.1] - 2026-12-19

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
  symbols: 241 provided / 0 excluded) with a bidirectional contract test and
  pinned Go-oracle CI check.
- Pluggable diagnostics (`Logger`, `DefaultLogger`, `Options::logger`,
  `DB::logger`) with reference text parity and `log`-facade fallback at target
  `boltdb`, raw `Tx::write_flag` snapshot re-open, and the custom
  `Options::open_file` hook (FR-067).
- Reference CLI example binary (`examples/bbolt.rs`), opt-in `surgery` feature
  with raw-page repair and xray helpers, deterministic failpoint hooks, and
  faulty-file power-loss schedules; the parity matrix now maps all 282
  reference entry points with 0 excluded (FR-068, Phase 44).

### Compatibility boundary

- The compatibility claim is limited to the pinned bbolt v1.4.0 library
  surface plus the example CLI and opt-in surgery port outside it. The
  reference CLI (`examples/bbolt.rs`), opt-in surgery feature, and deterministic
  fault-injection tests are delivered by FR-068 (Phase 44); a shipped CLI
  product and repair tooling remain outside the claim.
- Bounded workload deviations and the writable-transaction staged statistics
  boundary are recorded in the parity matrix and API contract.
