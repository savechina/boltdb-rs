# Changelog

All notable changes to this project are documented in this file. The format is
based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Breaking changes

- Starting with 0.0.2, values borrow the bucket and entries borrow the cursor.
  Bind the handle before reading, or copy bytes before dropping it or moving
  the cursor. Account for `Error::TxManaged` in exhaustive matches and return
  from managed callbacks instead of closing their transactions manually.
  Existing database files need no conversion. See the [migration guide](docs/unsafe.md#migrating-borrowed-reads-002).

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
- Verification evidence binding (FR-069/SC-039, Phase 50): the mandatory
  implementation-then-evidence commit sequence, the Kani marker writer's
  refusal on a dirty guard tree, and validator rejection of HEAD-recorded Kani
  and fuzz evidence on a dirty guard tree.
- Per-artifact guarded-tree digest binding: `scripts/evidence_guard.py` owns
  narrowed guard path sets and SHA-256 tree digests, so commits that do not
  change an artifact's guarded inputs (docs, CI, developer tooling, package
  version bumps, rebases) keep evidence fresh; release rebinding verifies
  digests instead of rewriting them, and the parity matrix is a manifest input.
- Central evidence refresh and stricter freshness contract:
  `scripts/refresh-verification-evidence.py` aligns revisions and cross-file
  hashes after gates rerun while refusing dirty guard trees or stale digests;
  the validator rejects dirty guard trees regardless of recorded revision, and
  weekly extended fuzz evidence records and validates its tree digest.

### Fixed

- Bulk inserts now partition entries without retaining a copy of every
  remaining suffix on each completed page.
- Growth reserves one page beyond a rising high-water mark and follows
  bbolt's allocation chunks for large files, including after a resize retry.
- Deleting all records from a deep bucket now processes moved descendants
  before choosing inline storage. The bucket retains its sequence.

- `Tx::write_to` and `Tx::copy_file` now place the current transaction on
  metadata page zero for either transaction parity, matching bbolt v1.4.0.
- A failed batch callback now retries on the submitting thread. Its caller
  receives the solo result or panic, and other submissions can still commit.

- GitHub Actions workflows start again: a job-level env value referenced the
  runner context, which GitHub rejects, so every run died at startup before
  any job began; the value moved onto the step that consumes it.
- The scheduled mutation campaign runs eight cargo-mutants shards in parallel
  under a 300-minute job timeout and a follow-up job that merges the shard
  outcomes, so the full 516-mutant campaign over `src/node.rs`, `src/cursor.rs`,
  and `src/freelist.rs` can finish instead of being cut off at the original
  120-minute single-job budget.
- The weekly mutation-budget campaign no longer aborts its baseline run in
  cargo-mutants' git-less scratch copy: the evidence-freshness, release
  fixture, CLI parity, and commit-cost timing gate suites are excluded there
  (they need the outer checkout, the pinned bbolt oracle, or stable timing)
  and still run in the normal test, lint, and release-gate jobs.
- The integrated verification gate passes standalone again: its fuzz step
  regenerates the tracked fuzz evidence, so the report's pinned hash is
  refreshed before the strict bundle validation.
- Evidence regeneration records the implementation revision it verified
  instead of the evidence-commit HEAD, so the external release verification
  passes on a committed bundle.
- The `bbolt inspect` example now encodes bucket names exactly like the
  reference CLI's `json.MarshalIndent`: HTML-safe `<`, `>`, `&` and U+2028/
  U+2029 escapes, control-character shorthands, and one `\ufffd` per invalid
  UTF-8 byte (a genuine U+FFFD stays raw). `Tx::inspect`/`Bucket::inspect`
  names decode non-UTF-8 keys with one U+FFFD per invalid byte.
- The mutation budget's named-function ratio excludes unviable mutants the
  same way the overall ratio does, and the budget job keeps the budget
  script's exit status through its summary pipe so a sub-budget run fails the
  job.
- The release skip-push contract test names the failing release stage and
  attaches its stdout, stderr, and stub log instead of misreporting an earlier
  exit as the simulated publish failure.

### Compatibility boundary

- The compatibility claim is limited to the pinned bbolt v1.4.0 library
  surface plus the example CLI and opt-in surgery port outside it. The
  reference CLI (`examples/bbolt.rs`), opt-in surgery feature, and deterministic
  fault-injection tests are delivered by FR-068 (Phase 44); a shipped CLI
  product and repair tooling remain outside the claim.
- Bounded workload deviations and the writable-transaction staged statistics
  boundary are recorded in the parity matrix and API contract.
