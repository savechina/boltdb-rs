# Feature Specification: Bolt Foundation Port

**Feature Branch**: `[001-bolt-foundation]`

**Created**: 2026-11-30

**Status**: Reopened for Phase 52 (2026-12-26). Release blocked pending independent revalidation.

**Input**: User description: "bolt foundation port /Users/weirenyan/CodeRepo/acespace/boltdb/bbolt bblotdb to rust port ,current had implemented part ,support the boltdb to rust version covnert."

## Phase 52 acceptance amendments (D3–D18)

The following clauses refine existing requirements and supersede earlier closure claims.

- D6 (FR-033/039/043/045): safe callers cannot retain a view beyond its owning handle. Closing any clone must preserve storage and page protection for outstanding borrows. Keep zero-copy mapped reads. Treat lifetime narrowing as a breaking safety correction with a major release and migration notes before publication.
- D7–D9 (FR-008/019/039): only the manager finishes a managed transaction, including through clones, bucket handles and batch callbacks. Reject manual termination with an error. On drop, unwind or failed commit restore pre-transaction ownership before unlocking. Both freelist backends maintain cache = free union pending, including empty restores.
- D14 (FR-019/066): moving a subtree and deleting any ancestor in one transaction preserves the moved subtree. Reopen, force page reuse and check with both implementations.
- D17 (FR-019/059): apply the bbolt inline rule to every named bucket including top-level buckets. A leaf without child buckets and serialized size at most one quarter page is inline. The unnamed database root remains paged. Compare full CopyFile bytes for identical initial state and transaction boundaries.
- D18 (FR-037): a queued batch retains its callers when capacity is reached or the configured cap changes. Detach under the queue mutex and run outside it. Notify every admitted caller.
- D10–D13/D15 (FR-049/051): check managed authority, failed attempts, active readers' complete generation page sets, persisted child references and nested ownership. Require reachable negative controls and corresponding production regressions. Report actual bounds and assumptions.
- D3 (FR-059/SC-029): require both outputs for the same input and comparator. Missing, mismatched or unbound observations fail. Suite success and input hashes alone cannot establish equivalence.
- D4/D5 (T394): resume only with matching annotated tag objects. Skip publication only on a trusted matching package digest. Reject uncertain registry state and conflicting versions.
- D16 (FR-044): separate wait, hold and operation durations. Retain the same-host 5% gate after correctness passes.

## Clarifications

### Session 2026-12-17 (bbolt v1.4.0 full-feature compatibility audit)

### Session 2026-12-17b (bbolt features that still need implementing)

Follow-up owner instruction: "analyze bbolt some feature need to implement for boltdb-rs rust ports". Interactive questioning was unavailable; the recommended default is recorded as binding until the owner overrides it.

- Q: Which of the 62 reference symbols that the Rust port does not implement should be implemented now? → A: (default applied, Option A) The engine-adjacent, format-neutral set is implemented in this foundation as Phase 42 (30 symbols): `DB::info`, `Bucket::root`, `Bucket::fill_percent`/`set_fill_percent`, `Bucket::move_bucket`, `Tx::inspect`/`Bucket::inspect` with `BucketStructure`, `Tx::page` with `PageInfo` and `Error::FreePagesNotLoaded`, `Tx::check` with `CheckOptions`/`CheckError` plus `DB::strict_mode`/`set_strict_mode` and `Error::CheckFailed`, `DB` `Display`/`Debug` (`String`/`GoString`), the deprecated `Tx::copy` alias, and `boltdb::compact`. Pluggable logging (`Logger`, `DefaultLogger`, `Options::logger`, `DB::logger`), `Tx.WriteFlag`, and the custom `OpenFile` hook stay excluded and are named as the follow-up specification `002-bolt-admin` candidate (CD-10, CD-11). (Superseded 2026-12-18 by CD-12/FR-067: the owner directed that the complete v1.4.0 library surface be provided; pluggable logging, `Tx::write_flag`, and `Options::open_file` moved in scope as Phase 43, leaving only non-library packages excluded.)
- Q: Where a reference feature conflicts with a foundation principle, which wins? → A: The foundation principle wins and the deviation is recorded in the API contract: `StrictMode` returns `Error::CheckFailed` and rolls back instead of panicking (FR-015 panic-free expected failures); `Info` reports `mapped_bytes` instead of the Go mmap base address; `KVStringer` is a pair of function pointers, not a public trait (FR-034); `Tx::check` returns `Vec<CheckError>` instead of a channel; `Bucket::fill_percent` uses `f64` with the reference clamp `[0.1, 1.0]` for splits only. Rebalance uses the original transaction-local value.

Interactive questioning was unavailable for this session; every answer below
is the recorded recommended default, applied as the binding decision and open
to a later owner override.

- Q: Does "bbolt database all feature compat and repair it" mean a complete v1.4.0 feature-compatibility audit with spec repair, or adding the compaction/surgery/repair workflows? → A: A complete audit of the pinned v1.4.0 public surface and its parity evidence, repairing every gap in this specification. At this point surgery, repair, command-line workflows, and `Compact` remained excluded by FR-010 and "Out of Scope"; the follow-up session 2026-12-17b pulls `Compact` and nine other library features into scope (CD-10), leaving surgery, repair, CLI, pluggable logging, `Tx.WriteFlag`, and `OpenFile` excluded. (Superseded 2026-12-18: CD-12 pulls pluggable logging, `WriteFlag`, and `OpenFile` into scope; only non-library packages remain excluded.)
- Q: How MUST the reference `Open(path, mode os.FileMode, options)` creation mode be provided? → A: An `Options::mode(u32)` builder applied only when a new file is created (Unix permission bits, subject to the process umask; ignored on non-Unix hosts). The default `0o666` preserves today's `OpenOptions` behavior; existing files, read-only opens, and `Tx::copy_file` (which preserves the source mode) are unchanged.
- Q: How are reference public symbols with no Rust counterpart but no listed exclusion (`Tx.WriteFlag`, `Options.String`, `BucketStructure`, `DefaultFillPercent`, `DefaultLogger`, `Bucket.MoveBucket`) classified? → A: Each is recorded in `api-contract.md` §10 as an intentional exclusion with its reason; `Options.String()` is provided by the derived `Debug` implementation and recorded in §9. (Superseded 2026-12-18 for `Tx.WriteFlag` and `DefaultLogger`: both are provided by FR-067.)
- Q: What proves the provided/excluded surface is complete for the pinned reference? → A: A checked-in reference symbol ledger (`contracts/reference-symbols.md`, generated from the pinned Go oracle by `scripts/build-reference-symbol-ledger.py`) and a contract test that fails when any exported `bbolt` package symbol is absent from both §9 and §10, or when the ledger count differs from the oracle.
- Q: How are parity rows whose mapped Rust test exists but does not exercise the reference assertion handled? → A: FR-058 now requires every mapped artifact to exercise the reference entry point's assertion class (error kind, return shape, or committed state); constant-only or adjacent tests do not qualify alone. Rows 4, 30, 38, 39, 84, 121, 194, and 251 are re-cited and two missing behaviors receive direct tests (PCA-003, PCA-004).

### Session 2026-12-18 (remaining non-engine reference surface — complete v1.4.0)

Owner instruction: "bbolt all feature had implemented by boltdb-rs rust ports v1.4.0 all and not in database engine feature, need for database feature". Interactive questioning was unavailable; the instruction is recorded as binding and the design answers below are the recommended defaults, open to a later owner override.

- Q: Does "v1.4.0 all" include the 32 non-engine symbols CD-10 left out for `002-bolt-admin`? → A: Yes. Pluggable logging (`Logger`, `DefaultLogger`, `Options::logger`, `DB::logger`), `Tx::write_flag`, and `Options::open_file` are implemented in this foundation as Phase 43 (FR-067, CD-12). They are database features: the reference reports munlock/mlock, write, sync, open, and commit failures through its logger, `WriteFlag` keeps `write_to` page-cache-friendly for databases larger than RAM, and `OpenFile` is the hermetic opening hook. Only non-library packages (`cmd/bbolt`, `internal/surgeon`) remain excluded.
- Q: How is the Go `Logger` interface mapped given FR-034 (no public traits)? → A: A public `Logger` trait (`Send + Sync`) is the recorded FR-034 exception (CD-13) because Go models this extension point as an interface and any user sink needs dynamic dispatch. Six methods take `fmt::Arguments<'_>` (`debug`, `error`, `info`, `warning`, `fatal`, `panic`); the six `*f` names are defaulted aliases so the surface matches the reference's 12 methods while implementers write six. `DefaultLogger` writes `LEVEL: message` lines to stderr by default (Go `DefaultLogger` header), `enable_timestamps` prepends `YYYY/MM/DD HH:MM:SS` in UTC (CD-13), `enable_debug` gates debug lines, `fatal` exits with status 1, and `panic` panics with the message. Unset logger means the internal discard logger: no output and no formatting on guarded sites (reference `discardLogger`).
- Q: Which engine diagnostics must flow through the logger? → A: Every log site of the pinned oracle (`db.go`, `tx.go`, `bucket.go`): Open start/success/failure and each open step, Begin, Commit and each commit step, CreateBucket/CreateBucketIfNotExists/DeleteBucket/MoveBucket/Put/Delete, allocate, write, writeMeta, mmap, grow, Sync, and the munlock/mlock/writeAt/fdatasync failures—with the reference level and message text (`%q` byte quoting via a Go-compatible helper, `runtime.GOOS`/`GOARCH` rendered with Go's names). Deviations: munmap failure is unobservable through `memmap2`'s infallible drop, and Rust-structural steps without a reference counterpart are not invented (CD-13).
- Q: What does `Tx::write_flag` do in the Rust port? → A: `Tx::write_flag() -> i32` / `Tx::set_write_flag(i32)` store the raw open flag like the reference field. With 0, `write_to` keeps reading the pinned snapshot (byte-identical to today). With a non-zero flag, `write_to` mirrors the reference: it opens the database path read-only with the raw flag (Unix `custom_flags`, through `Options::open_file` when set) and streams the data pages from that descriptor with a bounded heap buffer (on Windows, where mandatory locks reject reads from a newly opened handle, after invoking the opener it streams through the database's locked handle); non-Unix hosts ignore unknown bits like Go's Windows `syscall.Open`. The two meta pages are still synthesized from the transaction's meta.
- Q: What is the `OpenFile` hook shape? → A: `Options::open_file(OpenFileHook)` with `pub type OpenFileHook = Arc<dyn Fn(&Path, i32, u32) -> io::Result<File> + Send + Sync>`; the engine passes Go-style flags (`O_RDONLY` for read-only opens, `O_RDWR | O_CREAT` for writable opens, `O_RDONLY | write_flag` for the `write_to` re-open) and the creation mode, exported as `boltdb::open_flags::{O_RDONLY, O_RDWR, O_CREAT}` mirroring Go's `syscall` values on supported hosts. Unset, the engine keeps today's `OpenOptions` path unchanged; the file lock is still taken on the returned file.
- Q: What proves the diagnostics are reference-equal? → A: The Go oracle gains a `log` mode (`tests/go/interop/main.go`) that runs the standard script and two Open failure sites with a `DefaultLogger`; the Rust recording logger's lines must be equal after path normalization. No Go test exercises these symbols, so `SC-016`'s 238/44 counts are unchanged (FR-067f, SC-037).

### Session 2026-12-18b (reopening the 32 excluded symbols for 100% v1.4.0 compatibility)

Owner instruction: "32 excluded need reopen for boltdb-rs it some feature must for database engine, to arrived 100% compatibility v1.4.0". Interactive questioning was unavailable; Q1 is answered by that instruction and Q2–Q5 record the recommended defaults as binding until the owner overrides them.

- Q: Must all 32 excluded symbols be reopened in this foundation to reach 100% v1.4.0 compatibility, or only the ones the engine needs? → A: All 32, with no exception: the ledger MUST read 241 provided / 0 excluded when Phase 43 (T371–T377, FR-067) closes; only non-library packages (`cmd/bbolt`, `internal/surgeon`, fault-injection harnesses) stay outside the claim (CD-12).
- Q: Which engine diagnostics are mandatory for the database engine when the caller installs no logger? → A: The routes are mandatory, the output is not: every reference error-class site (open, lock, map, mlock/munlock, write, sync, commit steps) and debug site MUST flow through `DB::logger()`, and the default discard logger keeps the database silent exactly like the reference (FR-067b/FR-067c). A missing route is a defect; silent default output is not.
- Q: How is the reference `Opening db file (%s) with mode %s and with options: %s` line reproduced when Go prints a `FileMode` and pointer addresses? → A: Through internal Go-format stringers: `file_mode_string(mode)` renders like Go `os.FileMode.String()` (`-rw-rw-rw-` for `0o666`) and `options_go_string()` renders like Go `Options.String()` (`{Timeout: 0s, NoGrowSync: false, …, PageSize: 4096, …}`) with the `OpenFile:`/`Logger:` pointer fields rendered as `0x0` (unset) or `0x1` (set); the public `Debug`/`Display` output of `Options` is unchanged (the ledger's `Options.String` → `Debug` adaptation stands), and the oracle comparison normalizes only the path and those two pointer fields.
- Q: How are `%v` texts of operating-system errors compared with the oracle when Rust's `Error::Io` is transparent (`No such file or directory (os error 2)`) and Go prints `*PathError` (`open /path: no such file or directory`)? → A: The comparison normalizes the OS-error wrapper only — Go's `open <path>: ` prefix and Rust's ` (os error N)` suffix are stripped — and every other byte of the line MUST be equal; a remaining mismatch is a defect, not a normalization. The transparent `Error::Io` display itself is a recorded deviation outside Phase 43 (follow-up candidate).
- Q: Is `DefaultLogger::fatal` exiting the process and `DefaultLogger::panic` panicking acceptable under Constitution VI? → A: Yes, for parity: both are user-invoked only, the engine never calls them, rustdoc marks `fatal`/`fatalf` with `# Process exit` and `panic`/`panicf` with `# Panics`, and `scripts/check-panic-allowlist.sh` gains exactly one audited entry for `DefaultLogger::panic` (CD-13).

### Session 2026-12-18c (Rust logger crates)

Owner instruction: "pub trait Logger: Send + Sync can need rust logger crates to solve the logger — CD-12: implement all 32 remaining symbols in this foundation (Phase 43); supersedes the CD-10 deferral and it not deferred just in 001-bolt-foundation spec". Interactive questioning was unavailable; the recommended default is recorded as binding until the owner overrides it.

- Q: Should the `Logger` trait be replaced by, or bridged to, a Rust logging crate so Rust-ecosystem loggers work? → A: Bridged, not replaced. The bbolt-parity `Logger` trait stays (the 12 reference methods are the contract); `boltdb::LogCrateLogger` is a Rust-specific adapter implementing `Logger` by forwarding to the `log` crate facade (`log = "0.4"` is already a dependency, so no new crate) with the level mapping `debug`→`Debug`, `info`→`Info`, `warning`→`Warn`, `error`/`fatal`/`panic`→`Error` and the reference `fatal`/`panic` semantics after the write; `env_logger`, `tracing` (through `tracing-log`), `log4rs`, and other facade backends therefore work without a per-crate adapter, and those optional integrations are out of scope. `DefaultLogger` stays dependency-free (stderr, Go-equal format) so oracle line equality never depends on a backend's layout. The engine's single channel remains the per-database logger (FR-067c); the `log` dependency is retained because of the adapter. Nothing is deferred: all 32 symbols are in scope of this spec (CD-12). (Superseded 2026-12-18d by CD-14: the adapter type is dropped — an unset logger routes engine diagnostics to the `log` facade directly, so `env_logger`/`tracing` integrate with no boltdb adapter at all.)

### Session 2026-12-18d (Rust-native logging: `log` facade, `env_logger`, `tracing`)

Owner instruction: "of scope (they integrate through log) should ports rust log, not like go not logger it can is better, review it tracing env_logger, can integrate it for log". Interactive questioning was unavailable; the recommended default is recorded as binding until the owner overrides it.

- Q: Should the engine follow Go's logger-only shape, or Rust's convention of emitting to the `log` facade so `env_logger` and `tracing` work out of the box? → A: Rust's convention (CD-14). The bbolt-parity `Logger` trait, `DefaultLogger`, `Options::logger`, and `DB::logger` stay for API compatibility, but the engine has one dispatch rule: an installed logger (`!is_discard()`) receives the Go-equal lines and nothing goes to the facade; when no logger is installed the engine emits the same text through `log::debug!`/`info!`/`warn!`/`error!` with `target: "boltdb"`, which is silent until the application installs a backend — the reference's silent default, reached the Rust way. The `LogCrateLogger` adapter from Session 2026-12-18c is dropped as a second way to do one task.
- Q: How do `env_logger` and `tracing` integrate, and does boltdb need to depend on them? → A: No backend dependency. `env_logger` is a `log` backend, so `env_logger::init()` (optionally `filter_module("boltdb", LevelFilter::Debug)`) shows engine diagnostics automatically; `log4rs`, `simplelog`, and `femme` likewise. `tracing` is a separate facade: `tracing_subscriber` with `tracing_log::LogTracer::init()` routes the facade records into `tracing` as text events (levels preserved, no spans). Native `tracing` spans (`txid`, `writable`, bucket/key fields) would need an optional `tracing` dependency and a span design across transaction lifetimes; that is not a v1.4.0 compatibility item and stays inside this spec as a documented non-goal rather than being moved to another spec (owner confirmation 2026-12-18e: nothing is deferred; the `tracing` integration itself is the facade path above).
- Q: How is the facade path tested when `log::set_logger` is process-global? → A: In a dedicated integration-test binary (`tests/log_facade.rs`, own process) with a once-installed capturing `log::Log`, explicit `log::set_max_level`, and serial test functions: engine lines arrive at target `boltdb` with the reference levels/text, nothing is recorded without a backend, and an installed logger suppresses facade output.

### Session 2026-12-18f (parity matrix: every reference entry point mapped to a Rust port)

Owner instruction: "fix all parity-matrix.md gaps not parity, full map to rust ports". Interactive questioning was unavailable; the recommended defaults are recorded as binding until the owner overrides them.

- Q: Must every one of the 282 reference entry points map to a Rust artifact, including the 44 rows excluded as non-library surface (CLI, surgery, failpoints, dmflakey/robustness, internal helpers)? → A: Yes (CD-15). After Phase 44 no row is `Excluded`: the 238 existing rows keep their evidence and the 44 former exclusions become Rust ports with the reference assertion class (FR-068, SC-038). `tests/parity_contract.rs` fails on any `Excluded` row or any mapping that does not cite an existing Rust artifact.
- Q: How are the `cmd/bbolt` command tests ported without turning the crate into a CLI product? → A: As the example binary `examples/bbolt.rs` (FR-068a): the reference subcommands (`info`, `stats`, `dump`, `page`, `page-item`, `buckets`, `keys`, `get`, `pages`, `bench`, `compact`, `check`, `inspect`, `version`, `surgery …`) with reference output and exit codes, built on the public library; `tests/cli_parity.rs` runs the built example on shared fixtures and compares output with the Go CLI built from the oracle (`go build ./cmd/bbolt`). The crate stays a library; the example is not shipped or installed.
- Q: How are `internal/surgeon` and the `surgery` commands ported when raw page access is outside the public surface? → A: As the opt-in Cargo feature `surgery` (off by default; FR-068b): `boltdb::surgery` provides `revert_meta_page`, `copy_page`, `clear_page` (with/without overflow), `freelist_abandon`, `freelist_rebuild`, `meta_validate`, `meta_update`, and `xray::{find_paths_to_key, find_paths_to_key_bucket, dump_page}` with the reference semantics; raw page access is confined to that module with safety comments, the example's `surgery` subcommands use it, and `tests/surgery.rs` (feature-gated) ports every surgeon test. `internal/common.Page.Dump` is ported as `surgery::xray::dump_page` with the reference expected-table test.
- Q: How are the `gofail` failpoints and the dmflakey/power-loss rigs ported without device-mapper? → A: Failpoints through the existing `cfg(any(test, debug_assertions))` fault hooks (`set_io_failure_for_test` and the mapping/resize/sync hooks, extended where a reference failpoint has no hook): `tests/failpoint.rs` ports `TestFailpoint_MapFail`, `_UnmapFail_DbClose`, `_mLockFail`, `_mLockFail_When_remap`, `_ResizeFileFail`, `_LackOfDiskSpace`, and `TestIssue72` with the reference outcomes (FR-068c). Power loss through `tests/common/powerfailure.rs`: `FaultyFile` records the Phase 43 `Options::open_file` flags/mode and `Schedule` metadata, while deterministic drop-write, short-write, error-write, and failed-sync faults are applied through the `cfg(any(test, debug_assertions))` hooks in child processes because `OpenFileHook` returns a concrete `std::fs::File` (a recorded bounded adaptation); `tests/powerfailure.rs` ports `TestBasic`, `TestDropWritesExt4`, `TestErrorWritesExt4`, `TestRestartFromPowerFailureExt4`, and `_XFS` (the ext4/xfs pair maps to the drop-writes and error-writes schedule families; no device-mapper) (FR-068d). `TestFreelistHashmap_init_panics` maps to the Rust unit test asserting `Error::Invalid` (bounded deviation: no panic, FR-015).
- Q: What proves the matrix is complete? → A: `tests/parity_contract.rs` (FR-068e) parses `parity-matrix.md`: 282 rows, zero `Excluded`, every mapping cites at least one existing Rust artifact (`src|tests|examples|benches` path with a symbol that exists), and the header counts agree; `scripts/build-conversion-ledger.py` regenerates with 282 mapped rows; `SC-016` becomes 282 mapped / 0 excluded.

### Session 2026-12-15

- Q: Which items must receive documentation comments under this requirement? → A: Every exported public item plus every struct in the crate, including `pub(crate)`/private structs and their fields.
- Q: What minimum information must each required documentation comment explain? → A: Exported items must explain purpose plus observable behavior, errors, and transaction/lifetime/ownership constraints where applicable; every struct and field must explain its role, invariants, units, and ownership/lifetime.
- Q: How must compliance with the documentation-comment requirement be enforced? → A: An automated repository contract test/source audit fails CI for any missing required comment; the existing `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` gate remains separate and also blocks CI.
- Q: Does “every struct in the crate” cover only the library crate’s production source under `src/`, or also structs in tests, examples, benches, fuzz targets, and formal helper crates? → A: Library crate `src/` only, covering all modules and production structs; tests, examples, benches, fuzz targets, and formal-helper crates are excluded from the requirement and audit.

### Session 2026-12-15b (post-Phase-38 convergence and release readiness)

- Q: Is the ERF-009 reader-pin fix complete? → A: No. `RawDB::begin_read` holds the mapping read lock across snapshot and pin, but `load_writable` (`src/tx.rs:1777-1781`) releases pending pages under the writer lock only, so bbolt's `metalock` exclusion between `beginTx` and `ReleasePendingPages` is missing (CER-001). Decision CD-1: add a dedicated `meta_lock` taken by both paths; T338.
- Q: Is `Bucket::stats` reference-equivalent? → A: No. It re-packs live inodes (`NodeData::leaf_groups`) instead of measuring the file's pages; on the same file Go reports `b` LeafPageN=20/LeafAlloc=327680 and Rust 9/147456 (CER-002/CER-003). Decision CD-2: walk the real pages for unmaterialized subtrees; writable-transaction staged statistics remain the documented deviation; T339.
- Q: Are rebalance statistics still excluded from the 100 % claim (D6)? → A: The exclusion is retired: since T330 the engine runs an explicit rebalance pass, so `split`, `rebalance`, and `rebalance_time_ns` are counted like the reference (CER-004). Decision CD-3; T340.
- Q: May release evidence be stamped with HEAD while the implementation is uncommitted? → A: No. The bundle must name a committed revision that contains the verified sources, and fuzz evidence must record a deterministic seed (CER-005/CER-006). Decision CD-4: dirty-tree guard in the staleness test, `FUZZ_SEED` default, regeneration after the implementation lands; T341.
- Q: Is the ED6 mutation budget a gate? → A: Not yet; the job writes a summary only (CER-007). Decision CD-5: fail below ≥90 % named / ≥85 % overall and store the baseline under `verify/evidence/mutation/`; T342.
- Q: What does a pre-beta release require beyond Phase 38? → A: crate metadata and `include`, CHANGELOG and SECURITY files, a passing `cargo package` dry run, and the Phase 38 work landed as lane-scoped green commits (CER-010/CER-011). Decision CD-6; T345, T346. Scope stays bbolt v1.4.0; `DB.StrictMode`, `DB.String`, and `DB.GoString` join the excluded surface (CER-009, T344).

### Session 2026-12-11

- Q: Which bbolt API surface does the compatibility claim cover? → A: Only the pinned bbolt v1.4.0 standard-engine surface at commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`. No compatibility claim is made against bbolt `main`, later releases, or unreleased API; main-only behavior is recorded in `contracts/main-scope-gap-analysis.md` and is out of scope for this foundation.
- Q: Is `Bucket::move_bucket` part of the ported public surface? → A: No. `Tx::move_bucket` remains the single public bucket-move operation (FR-035). The reference `Bucket::move_bucket` duplicate surface is an intentional omission recorded as a compatibility boundary, not an oversight. [SUPERSEDED 2026-12-17 by CD-10: `Bucket::move_bucket` is provided (FR-035, FR-066c, T363); both forms share one implementation.]
- Q: Is fork-based `ffs` deterministic testing a required frontier? → A: No. Shuttle is the required deterministic scheduler. Fork-based `ffs` is deferred and no ffs frontier is retained in this foundation; FR-055 and SC-025 are amended to remove the mandatory frontier.
- Q: Are rebalance statistics and bounded test deviations part of the 100% compatibility claim? → A: The former D6 rebalance exclusion is retired by CD-3: `TxStats::split`, `rebalance`, and `rebalance_time_ns` are counted like the reference (T340). Bounded workloads remain marked as represented with bounded deviation.

### Session 2026-12-11b

- Q: What happens when `next_sequence` exceeds `u64::MAX`? → A: It wraps to 0, matching bbolt's Go integer wrap; the wrapped value is durable and debug/release builds MUST agree.
- Q: What is the observable effect of `no_grow_sync`? → A: It skips the fsync after file growth; commits still publish metadata atomically and remain durable at the meta boundary unless `no_sync` is also set. Growth-time failure MUST be injectable and MUST preserve the last committed state.
- Q: Which option combinations are invalid? → A: `page_size` MUST be 0 (OS default) or a power-of-two size accepted by the pinned reference; a size that cannot round-trip a valid meta page returns `Error::Invalid` instead of writing an unreadable file. `initial_mmap_size` MUST be zero or page-aligned and has no effect when smaller than the existing file. `timeout == 0` waits indefinitely. `read_only` ignores `no_sync`/`no_grow_sync`.
- Q: Which engine features are mapped to the Rust port, and where are the remaining gaps? → A: `contracts/engine-feature-map.md` is the authoritative navigation inventory: every bbolt v1.4.0 lifecycle/option/transaction/bucket/cursor/statistics/error/format/concurrency/recovery feature is mapped to its Rust surface, FR/SC, evidence, and status; open gaps carry a task in `tasks.md`.

### Session 2026-12-06

- Q: Should fully implemented zero-copy reads be default behavior, and how must their mapping lifetime interact with writer remap? → A: Make zero-copy mapped reads the default for every committed read transaction. Each read transaction owns an immutable mapping snapshot for its lifetime, borrowed keys/values remain memory-safe, the writer may replace the database's current mapping without waiting for older readers, and an old mapping remains alive only while a transaction still references it.
- Q: What measurable performance acceptance replaces “solve all bbolt performance”? → A: Correctness gates come first, then release-build benchmarks establish a host-local baseline for point reads, range scans, writes, remap churn, and concurrent readers/writers. The default read path must prove no per-record mapping-byte copies and no old-reader remap blocking; the representative suite must not regress by more than 5% from the recorded baseline.
- Q: What memory-safety completion gate applies to the zero-copy implementation? → A: [SUPERSEDED later in this session by the mmap-dependency decision] The final completion gate is zero crate-level `unsafe` for boltdb-rs source. While migrating, each existing mapping/page boundary must document lifetime, alignment, bounds, and aliasing invariants and be verified by checked decoding and ownership tests; safe mapping abstractions must replace all such code before completion. Unsafe code inside maintained third-party dependencies is allowed, and expected failures remain panic-free.
- Q: Which mmap dependency MUST the foundation use when no sufficiently mature crate provides a safe constructor for a regular writable database file? → A: Keep `memmap2` as the crate-owned mapping boundary. Supply-chain maturity outranks a nominal safe-API claim: `memmap2` has a six-year release history, platform exposure, very large adoption, and a small dependency graph. Reject `memmap3`, `tiverse-mmap`, and comparable first-release wrappers until they establish durable adoption, independent platform validation, a stable API/MSRV policy, and an auditable dependency graph. Until such a dependency exists, retain only minimal private, documented, and tested `unsafe` for regular-file mapping construction and transaction-lifetime arena branding; all page, metadata, freelist, and node codecs remain safe.
- Q: What must happen when creating or replacing the memory mapping fails? → A: Mapping is mandatory with no file-read fallback. Open returns an actionable mapping error when no mapping can be created; commit-time remap failure aborts that transaction while preserving the last committed database state and current mapping; existing readers continue using their old immutable mapping snapshots.
- Q: Which read paths and export paths are governed by committed-read zero-copy acceptance? → A: Every committed read view is governed, including point lookup; ordered, nested, and multipage traversal; and transaction-owned export views backed by committed mapping. Structural evidence or measured allocation/copy instrumentation may establish the no-copy property.
- Q: How is the performance baseline compared without comparing unrelated hosts? → A: The baseline is host-local: the same machine, architecture, operating-system release line, and release-build configuration. A material host or toolchain change requires a new baseline rather than a comparison against the old host.
- Q: When is a mapping resource considered absent after reader teardown? → A: When the database owns no retained resource for that snapshot and only transaction-owned immutable bytes remain reachable through live transaction-derived views. Database close must be idempotent, release database-owned resources, permit reopening, and leave an independent database clone usable.
- Q: How MUST proptest, fuzzing, Kani, Verus, formal verification, and TLA+ be classified in the quality model? → A: They are complementary layers, not synonyms or substitutes. Property tests and fuzzers dynamically exercise real Rust I/O paths and shrink counterexamples but provide sampled evidence only. Kani performs bounded MIR model checking for local panic, overflow, bounds, and UB assertions. Verus performs deductive proof of supported Rust functions and contracts beyond a fixed bound. TLA+/PlusCal formally models hidden-state actions and checks safety (and selected liveness) invariants. Ordinary `tests` remain executable compatibility evidence; formal artifacts do not replace the pinned Go oracle.
- Q: Which hidden state MUST the formal-assurance inventory cover? → A: Every foundational non-public state and transition: transaction open/active/committing/completed state and txid; writer serialization; node-arena slots and generations; dirty/spilled/unbalanced node flags; parent/child `NodeId` structure; bucket path registry, roots, node caches, inline pages, and sequences; cursor stacks and stale handles; freelist allocated/pending/released state and reader pins; page allocation, old-page release, and overflow spans; metadata A/B selection and atomic publication; current versus transaction-owned mapping snapshots; and commit/rollback failure restoration. The inventory MUST record owner, legal transitions, invariants, public observable effect, file/API compatibility boundary, and its owning test or proof.
- Q: How is functional compatibility with bbolt proven without conflating it with formal verification? → A: The pinned v1.4.0 Go corpus and bidirectional fixtures remain the behavioral compatibility oracle. Formal models must be derived from and traced to the same FR/API/file-format contracts and the complete 282-entry reference traceability matrix; a proof validates declared invariants, not an undocumented claim of "same as Go." Foundation completion requires every hidden state and transition to be inventoried and mapped to FR/API/file-format requirements, with zero uncategorized foundational transitions and zero uncategorized reference entry points.
- Q: What conventional dynamic verification MUST supplement formal proof? → A: Differential fuzzing must run random operations through the Rust B+tree and `std::collections::BTreeMap`, compare every observable response, and check structural invariants after every operation. The foundation MUST define eight such fuzz targets, run them in CI before every release, and run a weekly long-run schedule. This validates sampled behavior and counterexample reduction; it is not exhaustive proof.
- Q: How MUST deductive proof and deterministic simulation testing divide responsibility? → A: Verus MUST prove critical pure-code properties on every pull request, including that inline encoded keys order identically to their logical keys. Shuttle MUST run concurrency scenarios under thousands of deterministic thread schedules on every pull request; fork-based `ffs` MUST supplement Shuttle where its fork scheduler reaches schedules Shuttle does not. A race or invariant violation found by either tool becomes a pinned deterministic regression. [SUPERSEDED 2026-12-11: fork-based `ffs` is deferred and not retained; Shuttle is the required deterministic scheduler per FR-055/SC-025/T272.]
- Q: How MUST the full bbolt test/example/benchmark corpus be used as a verification dataset? → A: All 282 entry points are classified and mined for behavior scenarios, inputs, fixtures, expected outputs/errors, benchmark workload shapes, and invariant checkpoints. Go tests and examples drive Rust functional parity; Go benchmarks define workload and data-shape datasets but do not transfer wall-clock thresholds across implementations or hosts. Benchmark-derived inputs must still pass the same correctness/model/compatibility assertions.
- Q: What public package and import identity MUST the project use now that `boltdb` exists on crates.io? → A: Keep the crates.io package name `boltdb-rs`; use `boltdb` as the product/package display name and the importable library-target name. Consumers therefore declare `boltdb-rs = "..."` in Cargo and import `boltdb::{DB, Options, ...}`; `boltdb_rs::DB` MUST NOT appear in public documentation, examples, benches, or tests.
- Q: Must Rust validation be a literal 1:1 port of every Go test or module? → A: No. Use complete traceable equivalence instead: every reference entry point, dataset, fixture, workflow, and Go functional-module boundary must map to executable Rust validation, but one broader Rust differential/model/interop/property artifact may represent several related Go cases when it proves the same contract. The evidence must name the source, extracted contract, Rust artifact, comparator, and coverage class; literal source-file porting is not required.
- Q: How MUST Go examples and usage samples be represented in the Rust port? → A: Each of the ten in-scope bbolt v1.4.0 Go `Example...` functions MUST have its own runnable Rust example under `examples/`, using the public `boltdb::...` import surface and traceable metadata. Tests may additionally prove behavior, but they do not replace these public samples. Related Go examples MUST also be grouped into companion runnable workflows so users can see multi-step usage in context; grouped samples supplement and never replace the ten direct examples.
- Q: How must an external user verify bbolt Go behavior against the Rust conversion? → A: Publish a reproducible external verification bundle pinned to bbolt v1.4.0 and this project revision. The bundle must contain machine-readable dataset manifests, fixture builders, Go/Rust run commands, expected-result schemas, comparator rules, module/entry-point mappings, formal-proof indexes, and generated evidence. A user must be able to run the same datasets through both implementations and obtain a pass/fail equivalence report without reading implementation source.
- Q: Which features MUST receive Kani proofs when the requirement says “all feature” Kani testcases? → A: Every feature behavior that is Kani-eligible MUST receive a bounded Kani harness: page/meta/inode/bucket codecs, element bounds, overflow/truncation handling, freelist accounting, node-arena generation/ownership, and other pure bounded invariants named by the FR-047 inventory. Features that depend on real file I/O, mapping, locking, or thread schedules MUST be explicitly mapped to Verus, TLA+, fuzz, or DST rather than falsely claimed as Kani-covered.
- Q: Where MUST Kani harnesses live? → A: Canonically under `verify/formal/kani/<feature>.rs`, mounted into the root production crate from `src/lib.rs` under `#[cfg(kani)]`. `verify/formal/src/` is reserved for Verus proof mirrors and MUST NOT contain Kani harnesses; `tests/verification_contract.rs`, `verify/README.md`, and `docs/project-layout.md` MUST enforce the canonical path.
- Q: Must Kani be a required verification gate? → A: The release/integrated verification gate MUST run the canonical Kani harness set and MUST fail when Kani is unavailable. Local developer runs and ordinary library consumers MAY remain independent of Kani; a documented local skip is allowed, but it MUST NOT be accepted as release evidence.
- Q: How MUST the verification contract enforce growing Kani coverage? → A: Use a named harness manifest at `verify/formal/kani/harnesses.json`. `tests/verification_contract.rs` MUST assert that every registered feature/harness/path exists exactly once, reject unregistered Kani files and retired harnesses, and MUST NOT depend on a hardcoded total count.
- Q: Should there be a separate Kani samples tree? → A: No. Each `verify/formal/kani/<feature>.rs` harness is the canonical sample and MUST be registered in `harnesses.json`; `verify/formal/kani/README.md` MAY document the reference harness. A separate `samples/` tree MUST NOT be introduced.

### Session 2026-12-05

- Q: How MUST the pinned bbolt Go tests, examples, and benchmarks validate completeness of the Rust foundation? → A: Maintain a complete traceability matrix for all 282 pinned reference entry points (263 tests, 10 examples, 9 benchmarks). Classify each as directly mapped to a Rust test, represented by a broader Rust behavioral/property/simulation/interop test, or explicitly excluded by FR-010. The Go corpus is the behavioral completeness oracle, but 1:1 test-file porting is not required; zero entry points may remain uncategorized, and every in-scope mapping must have passing executable Rust validation.

### Session 2026-12-03

- Q: What naming convention MUST apply to private state structs such as `BucketInner`, `CursorInner`, and `TxInner`? → A: Use the `Raw*` convention: `RawBucket`, `RawCursor`, and `RawTx`; `*Inner` names are prohibited for new internal state. `Raw*` means crate-private storage-backed state behind the public safe handle.
- Q: What canonical struct-name taxonomy governs public handles, private state, B+tree internals, page codecs, and staging types? → A: Public API uses bare bbolt-facing names; private shared state uses `RawDB`, `RawTx`, `RawBucket`, and `RawCursor`. [SUPERSEDED 2026-12-03: preserve bbolt Go names `Inode`/`InBucket`/`ElemRef`, use `NodeData`, and use the later B+tree/raw-field taxonomy below.]
- Q: Which B+tree and page names must preserve bbolt Go semantics? → A: Use `Inode` for one ordered node entry, `InBucket` for the durable bucket header, and `ElemRef` for a cursor stack frame. Use `NodeData` for the whole serialized node payload. Do not introduce `NodeEntry`, `NodeItem`, `NodeElem`, or `RawNode` as substitutes.
- Q: What names govern the live B+tree ownership model? → A: Use `NodeArena` for transaction-scoped ownership of live nodes, `NodeSlot` for one arena slot, `NodeId` for a generational node handle, and `Node` for the live mutable tree node. Avoid `BTreeArena` because `NodeArena` already names the business object precisely.
- Q: How should `RawTx` distinguish its arenas? → A: Use `RawTx.byte_arena` for transaction-lifetime stable byte slices and `RawTx.node_arena` for live B+tree node ownership. Keep `byte_alloc` as the helper for stable byte allocation.
- Q: Should `NodeArena` use a hand-written implementation or an external slab/slotmap container? → A: Keep the hand-written transaction-scoped generational slab for the foundation. Defer `slab`, `slotmap`, and `generational-arena` until there is a concrete need beyond the current transaction lifecycle, such as longer-lived node handles, shared handle domains, measured allocator pressure, or maintenance cost that exceeds the small custom implementation.

### Session 2026-11-30

- Q: Should the foundation's public API preserve the reference Bolt workflows concept-for-concept while using idiomatic ownership and error conventions? → A: Behavioral parity with idiomatic resource/error conventions.
- Q: Which test corpus should define readiness for the core public interface before implementation continues? → A: Convert representative core behavior tests and pair them with cross-implementation file fixtures.
- Q: How detailed should the foundational architecture document be? → A: Document durable layout, page allocation/recovery, transaction flow, free-space model, and the core public workflow contract.
- Q: Which API breadth should this foundation target? → A: Complete standard engine workflows, excluding administrative, diagnostic, surgery, compaction, and command-line workflows.
- Q: Once interface tests expose failures, how should existing partial implementation work be treated? → A: Keep and repair only compatible pieces; replace failing internals around the tested contract.
- Q: Which development and verification order should every foundational slice follow? → A: Define sample API and B+tree behavior tests, implement minimally, then pass format/lint/build, correctness, recovery, compatibility, and documentation gates; benchmark only when a measured performance need exists.
- Q: Which proof should establish that ordered-tree insert, update, delete, split, merge, rebalance, and traversal logic is correct? → A: Consumer samples first, then deterministic edge cases plus at least 10,000 randomized model-compared operations, reopen checks, and post-commit invariant validation.
- Q: Which compatibility reference should the foundation pin for tests and file fixtures? → A: Pin the currently selected reference revision and generate the fixture corpus from that same revision: etcd-io/bbolt v1.4.0, commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`.
- Q: Where should the exact public API contract be defined before implementation starts? → A: In a referenced API compatibility contract containing exact exports, signatures, ownership/lifetime rules, error mapping, and runnable sample shapes.
- Q: Which observability and file-copy capabilities belong in the standard public API foundation? → A: Include database, bucket, and transaction statistics plus copy/write-to-database workflows; exclude inspection, page details, repair, and pluggable logging.
- Q: How much of the existing page and node implementation should the Rust port reuse? → A: Reuse page/inode encoding and tree algorithms, redesign ownership and shared-pointer structures for Rust.
- Q: Should the foundation expose bbolt-style page or FFI-compatible structures as public API? → A: No public FFI/page structs; expose only safe DB, transaction, bucket, cursor, options, stats, and error types.
- Q: Which internal ownership model should replace the existing raw-pointer and shared-cell page/node structure? → A: Transaction-owned node/page arena with stable IDs and generational handles.
- Q: What thread-safety guarantee should transaction-derived handles provide? → A: Separate transactions may run concurrently and writable transactions remain serialized; transaction-derived handles use sound internal synchronization and may be shared across threads.
- Q: Should synchronized shared handles expose mutation through `&self`? → A: Yes; public operations use `&self`, internal synchronization serializes mutation, and lock ordering is documented and tested.
- Q: How should statistics differences preserve bbolt’s signed semantics? → A: Use signed counters and signed nanosecond elapsed-time fields with ordinary subtraction; out-of-order snapshots may produce negative deltas.
- Q: How should the private page representation combine mapped storage with writable B+tree pages? → A: Immutable mapped page view plus owned mutable staged page; unsafe page casting remains private and invariant-checked.
- Q: How should traits be used in the Rust port's design? → A: Concrete public API plus a private generic storage/tree trait layer for future backend evolution.

### Session 2026-12-01

- Q: Should the port reuse all existing implemented content, or only the parts that satisfy the contract? → A: Selective reuse only. Keep the format-pinned durable layouts (16-byte page header, 16-byte branch/leaf elements, 64-byte meta, 16-byte bucket header), the FNV-1a meta checksum, and the tree-algorithm scaffolding after its inverted guards and pointer arithmetic are repaired; replace the raw-pointer/shared-cell ownership layer, the public surface, the page/freelist decode arithmetic, cursor traversal, the freelist placeholder, and the statistics design. The concrete keep/repair/replace inventory is recorded in api-contract.md §13.
- Q: What callback shapes should root and bucket iteration expose? → A: `Tx::for_each` passes `(&[u8], &Bucket)` matching Go `Tx.ForEach(name, *Bucket)`; the redundant `Tx::for_each_bucket` is removed. `Bucket::for_each` passes `(&[u8], Option<&[u8]>)` (None for nested buckets); `Bucket::for_each_bucket` passes `(&[u8], &Bucket)`, a documented intentional superset of the reference key-only callback.
- Q: How should statistics `difference` treat gauge fields versus counters? → A: Counters and nanosecond fields use signed subtraction (may be negative); gauge fields (`free_page_n`, `pending_page_n`, `free_alloc`, `freelist_inuse`, `open_tx_n`) are copied from the newer snapshot. Copying `open_tx_n` is a documented deviation from Go `Stats.Sub`, which zeroes it.

- Q: Should the foundation's engine crates be always-on dependencies, or optional behind Cargo features? → A: Always-on core (bytemuck, memmap2, fs4, parking_lot, thiserror, fnv, page_size, bitflags); no optional Cargo features in the v0 foundation; additive feature gates only via future SemVer-reviewed evolution. [SUPERSEDED 2026-12-06: zero-copy is default, safe little-endian field decoding replaces bytemuck Pod derives, and FR-045 confines crate-owned unsafe to mapping/arena boundaries; memmap2/fs4/parking_lot/thiserror/fnv/page_size/bitflags remain always-on. AMENDED 2026-12-10 (T248): bytemuck and bytes are retained as user-approved manual-code/future-use dependencies, but are not on the active codec path.]
- Q: What ownership and lifecycle model governs the public handles and raw internal structs? → A: Public DB/Tx/Bucket/Cursor are Arc-shared, lifetime-tagged, Send+Sync via parking_lot, with Tx drop-rollback and consuming commit; durable structs are bytemuck Pod+Copy with borrowed immutable read views and owned Vec staged writes; tree state lives in a transaction arena with generational NodeId; freelist is an enum backend. The struct lifecycle table in data-model.md is authoritative. [SUPERSEDED 2026-12-06: read views borrow transaction-owned immutable mapping snapshots; durable fields use safe little-endian decoders rather than Pod trait implementations.]
- Q: Where is the feature-to-dependency-crate support mapping defined and made authoritative? → A: A feature-to-crate support matrix is maintained in research.md §13 and cross-referenced by FR-039; each engine feature names its supporting crate(s); std covers tree/arena/cursor/stats with no extra crate.

- Q: Which documents are the north-star implementation guides, and how do they relate to the spec and API contract? → A: docs/arch.md (internal architecture) and contracts/file-format.md (durable byte layout) are the north-star implementation guides; spec.md defines behavior, api-contract.md the public API, data-model.md the state model; arch.md explains how internals realize them and must not contradict or redefine them.
- Q: What must the north-star architecture guide (docs/arch.md) contain? → A: Module map/responsibilities, durable-layout summary linking file-format.md, storage/mapping, transaction lifecycle + commit ordering, allocation/freelist/recovery, ordered-tree arena ownership, concurrency + lock ordering, crate-backed unsafe boundary + Go-to-Rust port patterns, and verification gates (FR-022/SC-009).
- Q: When must the north-star guides be complete and how are they kept authoritative? → A: arch.md must satisfy FR-022/SC-009 before functional slices are accepted; both guides are living documents kept in sync through the quality gates; file-format changes require byte-level fixtures and explicit compatibility review.

- Q: Should the public API be expressed as trait interfaces with concrete implementations (as in the bbolt-rs reference), or remain concrete structs only? → A: Adopt sealed public traits (DbApi/TxApi/BucketApi/CursorApi plus read-write extension traits) with exported concrete impl types; sealing via private internal traits prevents external implementation and no dyn trait objects are used, so no open compatibility surface is created; one private backend seam and one shipped file backend. Revises FR-034.
- Q: Should read-only and writable access be split at the type level? → A: Yes; separate read traits and read-write extension traits (e.g. BucketApi vs BucketRwApi) make read-only handles unable to mutate at compile time, strengthening read-only enforcement.
- Q: What handle, allocation, and escape-prevention patterns should the internals use? → A: Small Copy handle structs over shared thread-safe cells with controlled read/write access (SplitRef/BCell-style), per-transaction bumpalo arena allocation, and lifetime-plus-sealing escape prevention so transaction-dependent resources cannot outlive the transaction.

- Q: Is the adopted bbolt-rs layered-trait design over-engineered for the foundation, and how should extensibility be traded off? → A: Yes — the full pattern (~26 traits, multiple handle flavors, sealing/cell machinery) is justified only by bbolt-rs's multi-backend/multi-handle scope, not ours (one file backend, one handle per concept). Simplify to concrete public structs + inherent methods, runtime read-only checks, Arc+parking_lot ownership, one private backend seam, std-slab arena, and 'tx lifetime escape prevention; defer bumpalo and compile-time type-state. Revises FR-034/FR-040 (supersedes the elaborate adoption).
- Q: The generational `BTreeArena` [historical name; now `NodeArena`] (FR-031) was implemented but never wired into the live commit chain, which stages buckets in an ordered map and re-spills owned nodes; the 2026-12-02 wiring audit also found missing cursor-contract methods. Keep or remove the unwired arena? → A: Remove the unwired generational slab (Occam, constitution I) and wire the full cursor contract (root cursor, merged record/bucket traversal, Clone, bucket(), 'tx entry views, kind-checked delete). FR-031's mechanism is revised to transaction-scoped owned staging: an ordered bucket-path map plus an append-only byte arena with stable page identifiers; its invariants (no exported raw pointers, public reference cycles, or externally shared mutable cells) are unchanged. Internal shared tx state is named RawTx per the Raw* naming rule. Revises FR-031/FR-039/FR-040 mechanism wording. [SUPERSEDED 2026-12-02b: the ordered-map staging mechanism conflicted with Constitution IV ("node owns in-memory tree changes"); live node-tree ownership restored — see Session 2026-12-02b.]

### Session 2026-12-02b (complete-engine clarification)

- Q: What in-memory engine architecture delivers "complete bbolt functionality"? → A: A live page-oriented B+tree per Constitution IV — a transaction-owned generational node arena; `node` owns put/del/split/rebalance/spill/dereference; a page/node-stack `cursor` owns traversal; `bucket` materializes nodes lazily; recursive multi-level spill with inline buckets and incremental copy-on-write commit. Restores FR-031 node-tree ownership (supersedes the ordered-map staging revision).
- Q: Does "complete functionality" expand beyond the foundation's standard surface? → A: No — complete standard engine (FR-010) plus full storage-format fidelity; administrative, diagnostic, compact, surgery, CLI, and pluggable-logging workflows remain excluded. (Superseded 2026-12-17b: inspection, `Tx.Check`/strict mode, page information, fill percent, `Info`, and `Compact` moved in scope by CD-10/FR-066; surgery, repair, CLI, pluggable logging, `WriteFlag`, and `OpenFile` stay excluded. Superseded again 2026-12-18: pluggable logging, `WriteFlag`, and `OpenFile` moved in scope by CD-12/FR-067; surgery, repair, and CLI stay excluded.)
- Q: How faithful is the read path? → A: Read and write transactions materialize owned nodes lazily from mapped pages (O(touched), sound); a zero-copy page-borrow read cursor is a gated performance phase that holds the mapping read-guard for the transaction lifetime so remap cannot invalidate borrows. [SUPERSEDED 2026-12-06: zero-copy reads are default and use a transaction-owned immutable mapping snapshot that does not block writer remap; see FR-033/FR-043.]
- Q: What ordered-tree mechanics must acceptance prove? → A: FR-026 adds mechanic-level tests for live split/merge/rebalance and fanout-bounded multi-level depth (not only output ordering vs a model) and incremental dirty-node spill.
- Q: Is FillPercent publicly configurable? → A: No — internal default 0.5 (clamp 0.1..1.0); public `fill_percent` stays excluded per FR-010. (Superseded 2026-12-17b: `Bucket::fill_percent`/`set_fill_percent` are provided by FR-066a, CD-10.)

## Review Findings (2026-12-05)

A read-only review of the current implementation against the pinned bbolt v1.4.0 baseline found the following release-blocking or parity-significant defects. These findings do not add public API surface; they restore behavior already required by the FRs cited below. Remediation is tracked in `tasks.md` Phase 18.

### Release-blocking findings

| ID | Severity | Finding | Required remediation | Task |
|---|---|---|---|---|
| RF-001 | P0 | `create_bucket` and `create_bucket_if_not_exists` accept an existing record key and overwrite the record with a bucket header. | Reject with `Error::IncompatibleValue`; add create-over-record regression tests. | T115 |
| RF-002 | P0 | `move_bucket` accepts a destination record key and overwrites the record with a bucket header. | Reject with `Error::IncompatibleValue`; preserve source/destination error order. | T116 |
| RF-003 | P1 | `DB::close` only clears `opened`; `begin`/`view`/`update`/`batch` still succeed, and the file lock/mmap remain until the last clone drops. | Gate every DB entry point with `DatabaseNotOpen`; release mapping/file lock at close; make close idempotent. | T117 |
| RF-004 | P1 | Open reads page size and high-water state from meta0 before validation and ignores the selected valid meta, so a corrupt higher-txid meta can reject a recoverable file. | Select the valid meta first and use it for page-size/high-water checks. | T118 |
| RF-005 | P1 | Page decoding casts unaligned `Vec<u8>` buffers to `&Page`, does not check length/alignment/count/page type, and can panic or invoke UB on corrupt files. | Add checked, alignment-safe page decoding and bounded count/overflow validation. | T119 |
| RF-006 | P1 | `Bucket::delete` on a nested-bucket key returns `Ok(())` and leaves the bucket in place. | Return `Error::IncompatibleValue`. | T120 |
| RF-007 | P1 | After commit/rollback, cloned `Bucket`/`Cursor` handles still return stale data through `for_each`, cursor traversal, and `Tx::bucket`. | Check transaction closure on every handle operation and return an explicit failure/`None`. | T121 |
| RF-008 | P1 | `put`/`delete` take `trees → node_arena → buckets`, while `delete_bucket`/`move_bucket` take `buckets → trees`; concurrent use can deadlock. | Define and enforce one lock order; add a concurrency regression test. | T122 |
| RF-009 | P1 | `unsafe impl Sync for RawTx` is unsound because `get` and `for_each_entry` can allocate from the same `Bump` under different locks. | Remove the unsafe opt-out or serialize all arena access soundly. | T123 |
| RF-010 | P1 | `RawDB`/`RawTx` use `unsafe impl Send/Sync`, and the writer guard is transmuted to `'static`, violating FR-040. | Replace with structural trait proofs and a scoped guard. | T114 |
| RF-011 | P1 | The 282-entry pinned bbolt test/example/benchmark corpus is not yet classified or ported. | Complete the traceability matrix and port in-scope cases. | T110–T113 |

### Parity and performance findings

| ID | Severity | Finding | Required remediation | Task |
|---|---|---|---|---|
| RF-012 | P2 | `write_meta` always fsyncs, so `no_sync` does not affect commit durability. | Honor `no_sync` at the meta publication boundary. | T124 |
| RF-013 | P2 | `alloc_size` is stored but never used by allocation or remap growth. | Implement the reference growth policy or remove the inert control. | T125 |
| RF-014 | P2 | Bucket/transaction stats are not reference-equivalent: staged edits are ignored for existing writable buckets, top-level inline read stats are wrong, and `TxN`/`OpenTxN` count writable transactions. | Derive stats from live state and match reference counter semantics. | T126 |
| RF-015 | P2 | `Cursor::delete` resets the stack, so `next()` returns the first key instead of the key following the deleted entry. | Preserve cursor position after delete. | T127 |
| RF-016 | P2 | `move_bucket`/`delete_bucket` return `BucketNotFound`/`SameBuckets` where the reference returns `IncompatibleValue`, and error order differs. | Match reference kind checks and error order. | T128 |
| RF-017 | P2 | Writable transactions eagerly load all records into `BucketStage`, and commit visits every bucket, violating O(touched) lazy materialization. | Remove staging and use the live node tree exclusively (T107). | T107 |
| RF-018 | P2 | Deleting/moving a bucket leaves descendant `trees` cache entries valid, so old nested handles can read stale data. | Invalidate descendant caches and reject stale handles. | T129 |
| RF-019 | P3 | `Stats` and `BucketStats` lack the `Eq`/`PartialEq` derives required by the API contract. | Add the contracted derives. | T130 |
| RF-020 | P3 | No formal verification or model checking exists for unsafe page decoding, lock ordering, meta recovery, or B+tree invariants. | Add an explicit formal-verification track if required. | T131 |

### Remediation status (2026-12-05)

The first Phase-18 implementation pass closes RF-001, RF-002, RF-003, RF-004,
RF-005, RF-006, RF-007, RF-008, RF-009, RF-010, RF-012, RF-013, RF-014,
RF-015, RF-016, RF-017, RF-018, and RF-019 through T114, T115, T116, T117,
T118, T119, T120, T121, T122, T123, T124, T125, T126, T127, T128, T129,
T130, and T107.
It also aligns a newly
materialized parent tree when a child bucket is created, mitigating part of
RF-018 through T129's descendant cache invalidation.

## Review Findings (2026-12-06)

A second read-only review of the current working tree against the pinned bbolt
v1.4.0 baseline found the following release-blocking and parity-significant
defects. These findings do not add public API surface; they restore behavior
already required by the cited FRs, SCs, and contracts. Remediation is tracked
in `tasks.md` Phase 23.

### Release-blocking findings

| ID | Severity | Finding | Required remediation | Task |
|---|---|---|---|---|
| RF-021 | P0 | `select_meta` requires `txid % 2` to match the physical metadata slot. Go `Tx.WriteTo` / `Tx.CopyFile` writes the current metadata to physical page 0 and `txid - 1` to page 1, so a valid snapshot after an odd commit has page 0 odd and page 1 even. Rust rejects both copies with `Error::Invalid`; bbolt opens the same snapshot. | Select the highest valid metadata by identity/version/checksum without requiring physical-slot parity; add a Go `WriteTo`/`CopyFile` → Rust open regression covering both transaction-id parities. | T194 |
| RF-022 | P0 | Multi-page freelists are not encoded or decoded correctly. `Freelist::write_to_buffer` writes page-header `overflow = 0`; `decode_freelist_page` rejects `overflow != 0`; failed decoding falls back to `scan_freepages`, which treats the old freelist page as free. The next commit calls `Freelist::free` on that page and panics at `page {id} already freed` (`src/freelist.rs:236`). | Encode the real `pages - 1` overflow span; accept valid multi-page freelist spans in the decoder; exclude the active freelist span from scan reconstruction or fail safely; add large-freelist close/reopen/update and Go interop regressions. | T195 |
| RF-023 | P0 | `Tx::move_bucket` only compares bucket paths. It never checks that source and destination buckets belong to the same `RawTx` and database. A cross-database call returns `Ok(())` and moves the current transaction's bucket while ignoring the foreign bucket; bbolt returns `ErrDifferentDB` for different databases or transactions. | Compare owning transaction/database identity before path lookup; return `Error::DifferentDB`; add cross-database and cross-transaction regressions. | T196 |

### Parity and verification findings

| ID | Severity | Finding | Required remediation | Task |
|---|---|---|---|---|
| RF-024 | P1 | `Tx::create_bucket_if_not_exists` and `Bucket::create_bucket_if_not_exists` return `Ok` for an existing bucket in a read-only transaction. bbolt checks writability before existence and returns `ErrTxNotWritable`. | Check writability before the existence shortcut; add read-only existing/missing bucket regressions. | T197 |
| RF-025 | P2 | Inline `BucketStats.inline_bucket_inuse` includes the 16-byte `InBucket` header. Go bbolt reports `34` for a one-key inline bucket where Rust reports `50`; the Rust value is not reference-equivalent. | Subtract the `InBucket` header from inline payload accounting and compare against a Go-generated inline fixture. | T198 |
| RF-026 | P1 | The FR-042 parity matrix contains non-executable mappings: `benches/foundation.rs:update_put` does not exist; `src/common/page.rs:test_page_type` does not exist; `TestMethodPage` maps to the trivial `tests/page_test.rs:test_nodes`; and `TestBucket_MoveBucket_DiffDB` / `DiffTx` map to a test that does not exercise cross-database or cross-transaction behavior. The ledger/report path also marks every in-scope row `PASS` from global `--rust-pass`/`--go-pass` flags without proving the named artifact or test ran. | Correct the matrix mappings; make ledger/report validation reject missing test/benchmark names and require per-row executable evidence rather than global booleans; keep zero unmapped entries per FR-042/SC-016/SC-026/SC-028. | T199 |
| RF-027 | P1 | `tests/interop.rs` returns early with `skip` when `tests/go/bin/interop` is absent. Because the binary is gitignored, a fresh checkout or CI run reports all 11 interop tests as passed with zero bidirectional Go↔Rust execution. | Make a missing interop binary a hard failure or build it automatically; assert that at least one Go→Rust and one Rust→Go case executed; keep the interop gate in the release runner. | T200 |

### Remediation status (2026-12-08)

**Closed.** T194–T200 added failing regressions first, then fixed
metadata selection, multi-page freelist encoding/decoding and scan fallback,
cross-database/cross-transaction `move_bucket` identity, read-only
`create_bucket_if_not_exists`, inline `BucketStats`, parity mappings, and the
interop fail-closed/bidirectional gate. T201 re-ran the Phase 23 gates; Kani
verifies all 29 registered harnesses and the interop suite executes both
directions without skips.

## Specification Analysis Findings (2026-12-11)

A read-only analysis pass compared this specification, `plan.md`, `tasks.md`,
the conversion ledger, the public API, tests, CI, and verification evidence
against the pinned bbolt v1.4.0 oracle at commit
`0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`. The foundation has strong
verification for its declared standard-workflow scope, but the artifacts do not
support a claim of 100% bbolt main-branch API compatibility. The findings below
record every discovered gap and the specification or plan action required
before the compatibility claim is narrowed or expanded. These findings are open
unless a later remediation status explicitly closes them.

### Findings

| ID | Severity | Dimension | Finding | Required specification/plan action |
|---|---|---|---|---|
| AF-001 | HIGH | Scope / API | The specification pins bbolt v1.4.0, not bbolt main. FR-010 and the API contract exclude administrative, diagnostic, surgery, compaction, CLI, inspection, page-level, repair, and pluggable-logging surfaces, including `DB.Info`, `Tx.Check`, `Tx.Page`, `Tx.Inspect`, `Bucket.Root`, `Bucket.FillPercent`, `Bucket.Inspect`, `Logger`, `OpenFile`, and `Compact`. The current evidence therefore proves a declared v1.4.0 standard-engine surface, not “100% of bbolt main.” | Add a scope decision that distinguishes “v1.4.0 standard-engine compatibility” from “bbolt main full API compatibility.” Either create a follow-up specification for full main-branch API parity or restate the downstream compatibility claim and FR-010/SC-014/SC-015 so they cannot be read as all-API coverage. |
| AF-002 | HIGH | API coverage | bbolt v1.4.0 exposes both `Tx.MoveBucket` and `Bucket.MoveBucket`. Rust exposes `Tx::move_bucket`, but FR-035/T047 explicitly require `Bucket::move_bucket` to be absent. This is not covered by FR-010’s exclusion categories and conflicts with FR-010’s “complete standard engine workflow surface … bucket lifecycle.” | Add `Bucket::move_bucket` with the reference cross-database/cross-transaction behavior and tests, or amend FR-010/FR-035 and the API contract to justify the omission. Any omission decision must be recorded as an intentional compatibility boundary. |
| AF-003 | HIGH | Concurrency / close | The parity matrix marks `TestDB_Close_PendingTx_RW` and `TestDB_Close_PendingTx_RO` as existing, but the mapped Rust tests only cover dropping an unclosed writable transaction and rejecting cloned read handles after rollback. Rust `DB::close` clears the mapping/file without waiting for an active read or writable transaction; bbolt’s test requires close to block until the pending transaction completes. | Add a normative close-versus-active-transaction requirement and executable read/write pending-close tests. Make `close` synchronize with active transactions or document the divergence as an explicit non-parity boundary and remove the false matrix mapping. |
| AF-004 | HIGH | Evidence provenance | `verify/evidence/manifest.json` and `verification-report.json` record package revision `e8221b1`, while the current HEAD is `697761e`. The evidence validation does not compare the package revision to the checked-out revision, so stale PASS evidence is accepted. | Regenerate release evidence at the current revision, update `package.revision`, and add a contract/CI check that fails when the evidence revision differs from `git rev-parse HEAD`. |
| AF-005 | HIGH | Platform coverage | `plan.md` targets Linux, macOS, and Windows, but every CI job runs on `ubuntu-latest`. The `#[cfg(windows)]` copy-file permission test is never executed, and FR-036 requires Windows default-permission verification. Cross-process lock coverage is also absent. | Add a Linux/macOS/Windows test matrix for the applicable gates, or narrow the target-platform claim and exclusions. Add platform evidence for locking, mmap, permissions, and page-size behavior. |
| AF-006 | HIGH | Deterministic testing | FR-055 says fork-based `ffs` testing MUST be retained as a supplementary frontier, while SC-025 says only that every retained ffs frontier must be documented. No `ffs` dependency, test, task, or evidence exists; only Shuttle is implemented. The specification is internally contradictory. | Either implement a Rust fork-based frontier with pinned schedules and a regression policy, or amend FR-055 and SC-025 to state that no ffs frontier is retained and why. Record the decision in the verification ledger and tasks. |
| AF-007 | HIGH | Failure-path coverage | Disk-full/resize failure, failpoint injection, device-mapper, and power-loss tests are excluded. `Error::ResizeFail` is never constructed, and there is no deterministic equivalent for ENOSPC, resize failure, or an interrupted commit. The Edge Cases section explicitly includes “storage runs out of space” and “the file is closed unexpectedly.” | Add a failure-injection requirement and tests for meta write, fsync, resize/ENOSPC, and interruption boundaries, or explicitly exclude these cases from the compatibility claim and remove them from the claimed edge-case coverage. |
| AF-008 | MEDIUM | False parity mapping | `TestBucket_Get_Capacity` checks Go’s returned slice capacity and append safety. The Rust matrix maps it to `limits_match_reference` and `large_value_overflow_pages`, which assert limits and large values, not capacity. Rust’s `&[u8]` API removes the append hazard, so a type-system justification may be valid, but the named tests do not prove the row. | Reclassify the row as “represented by the Rust type system” with a compile-fail/append-prevention test, or provide a real behavioral equivalent. Do not retain the unrelated limits/overflow mapping as evidence. |
| AF-009 | MEDIUM | Traceability accounting | The parity-matrix decision summary says 223 existing and 59 excluded, while the table contains 230 existing and 52 excluded. Forty-eight of the 52 excluded rows do not literally cite FR-010, and some exclusions use categories outside FR-010, such as device-mapper and harness-only code. SC-016 requires every excluded entry to cite an FR-010 exclusion. | Regenerate the summary from the table, reconcile all counts to 230/52, add FR-010 citations or a new approved exclusion category, and update SC-016 so its acceptance rule matches the matrix. |
| AF-010 | MEDIUM | Bounded parity | `TestBucket_Stats_RandomFill` uses 5,000 keys and does not assert exact Go page counts; `TestManyDBs` uses 100 databases × 10 commits instead of 100 × 100; `TestOpen_RecoverFreeList` uses approximate free-page counts. These are documented as bounded deviations, but the matrix labels them “Existing.” | Mark these rows as “represented with bounded deviation,” not equivalent. Add a slow/stress gate for the full workloads or record an explicit accepted scope reduction. |
| AF-011 | MEDIUM | Statistics | `TxStats.rebalance` and `rebalance_time_ns` were always zero while bbolt exposes nonzero counters; resolved by T340/CD-3 with counted split/rebalance/rebalance-time statistics. | Implement real rebalance counters or amend SC-015 and the API contract to exclude these fields from the 100% statistics claim. Add a regression test that pins the chosen behavior. |
| AF-012 | MEDIUM | Fuzz evidence | CI runs fuzz targets, including an extended scheduled job, but there is no machine-readable fuzz evidence recording target names, seeds, run limits, instrumentation, coverage, and minimized failures. The deep fuzz job is not a dependency of the release gate. | Define a fuzz-evidence schema, emit it from the fuzz runner, make release acceptance consume it, and either make extended fuzz a release dependency or document the reduced release budget. |
| AF-013 | MEDIUM | Requirement traceability | Seven FRs (`FR-008`, `FR-009`, `FR-017`, `FR-023`, `FR-029`, `FR-030`, `FR-034`) and nine SCs (`SC-001`, `SC-002`, `SC-004`, `SC-006`, `SC-007`, `SC-008`, `SC-009`, `SC-010`, `SC-030`) are never referenced by a task ID. 119 of 257 tasks have no explicit FR/SC citation. | Add requirement IDs to the relevant tasks or provide a traceability appendix that distinguishes process requirements from behavior requirements. Keep the mapping machine-checkable. |
| AF-014 | MEDIUM | Documentation / constitution | `plan.md` requires `cargo doc --no-deps`, but CI only runs `cargo test --doc` and has no rustdoc warning gate. `Bucket::tx` has a misplaced doc comment describing a sequence value. | Add `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` to the relevant CI gate and correct the misplaced public documentation. |
| AF-015 | MEDIUM | Options / crash consistency | `no_grow_sync` is exposed but untested. Commit-time fsync and meta-write failure have no injection seam or test; the current failure test injects mapping construction failure only. | Add tests for `no_grow_sync` growth behavior and for meta-write/fsync failure during commit, proving the previously committed state remains intact. |
| AF-016 | MEDIUM | Cross-process locking | `cross_process_lock_timeout` opens two handles in the same process. It does not spawn a second process, so true cross-process file-locking compatibility is not exercised. | Add a child-process lock test using a spawned helper or `Command`, with timeout and no-corruption assertions. |
| AF-017 | LOW | API adaptation | bbolt `Tx.WriteTo` returns `(int64, error)` and `Tx.CopyFile` accepts a file mode. Rust returns `Result<()>` and has no mode parameter. The API contract documents this as idiomatic adaptation, but it is not literal signature parity. | Keep the documented adaptation, or add count-returning/mode-taking variants or a compatibility adapter if literal API parity becomes required. |
| AF-018 | LOW | Sequence overflow | `next_sequence` performs unchecked `u64` increment. bbolt wraps; Rust debug builds panic and release builds wrap, and no overflow test exists. | Add a sequence-overflow test and decide whether to match bbolt’s wrap behavior or return an explicit error. |
| AF-019 | LOW | Dead error surface | `Error::ResizeFail` and `Error::FreePagesNotLoaded` are public but never constructed. `FreePagesNotLoaded` corresponds to the excluded `Tx.Page` surface. | Remove unused variants or document the public path that constructs them and add error-mapping tests if retained. |
| AF-020 | LOW | Documentation drift | README and getting-started describe Kani as an optional/page-format proof, while the actual implementation has 29 registered harnesses and a fail-closed release gate. | Update public documentation to match the canonical harness inventory and fail-closed release behavior. |
| AF-021 | LOW | Test robustness | Interop tests require a Go toolchain and build a binary at test time; fixture tests silently skip when fixtures are absent; `mmap_flags(0x8000)` only checks that open/write succeeds; timing assertions are environment-sensitive. | Make missing Go/fixtures a clear failure in release gates, add a flag-effect test where supported, and scope timing assertions to stable bounds or remove them from correctness gates. |

### Analysis Metrics

- Total requirements: 94 (62 FR + 32 SC).
- Total tasks: 301 (257 before Phase 34; T258–T301 added; 27 open).
- Explicit requirement traceability: 78/94 direct task citations (83.0%) plus the 16-row machine-checkable appendix covering `FR-008`, `FR-009`, `FR-017`, `FR-023`, `FR-029`, `FR-030`, `FR-034`, `SC-001`, `SC-002`, `SC-004`, `SC-006`, `SC-007`, `SC-008`, `SC-009`, `SC-010`, and `SC-030` (T274, 94/94 owned); 126 tasks carry no FR/SC citation (process/verification tasks).
- Reference matrix: 282 rows; 230 in-scope (81.6%), 52 excluded (18.4%); 2 in-scope rows carry an explicit close-wait gap and 3 carry documented bounded deviations.
- Findings: 0 critical, 7 high, 9 medium, 5 low (AF-001..AF-021); convergence findings: 8 (0 critical, 1 high, 7 medium); port-fidelity/DX findings: 18 (1 critical, 2 high, 7 medium, 4 low, 4 informational).
- Verification evidence: 315 nextest cases pass; 29 Kani harnesses; Verus, TLA+, 8 fuzz targets, and 10 direct + 4 grouped examples are present. The evidence bundle was regenerated at HEAD `697761e` and stale-revision guards are enforced (AF-004 closed).

### Required Normative Decisions

| Decision | Affected requirements | Required outcome |
|---|---|---|
| D1 — compatibility target | FR-010, SC-014, SC-015, assumptions | Choose pinned v1.4.0 standard-engine compatibility or add a separate full-main API specification. Do not use both claims interchangeably. |
| D2 — bucket move surface | FR-010, FR-035 | Add `Bucket::move_bucket` or record an explicit API omission and remove the “complete bucket lifecycle” implication. |
| D3 — close contract | FR-039, FR-018, SC-006 | Define whether close waits for active transactions; add read/write pending-close tests. |
| D4 — deterministic frontier | FR-055, SC-025 | Implement fork-based ffs or amend both clauses to remove the mandatory frontier. |
| D5 — failure injection | FR-015, FR-046, SC-006, edge cases | Add ENOSPC/resize/fsync/meta-write interruption tests or explicitly exclude those cases. |
| D6 — statistics parity | SC-015, API contract | Implement rebalance counters or exclude them from the 100% statistics claim. |
| D7 — platform support | FR-036, plan target platform | Add non-Linux CI or narrow the supported platform claim. |
| D8 — evidence and fuzz acceptance | FR-053, SC-026, SC-028 | Require current-revision evidence and machine-readable fuzz results for release acceptance. |
| D9 — byte types and unused dependencies | FR-045, plan/research dependency tables | Decide whether `bytes`/`bytemuck`/`fnv` stay declared (T248) or are removed until a measured need exists, and settle `Byte`/`Key`/`Value` visibility. |
| D10 — panic-source gate | FR-015, SC-006, SC-019 | Make the product-code panic policy mechanical: deny by lint, allow only documented internal invariants, count `assert!`. |
| D11 — lock retry interval | FR-036, api-contract.md | Name the retry constant and either match bbolt's 50 ms or document the finer interval as a bounded timing deviation. |

### Decision record (2026-12-11)

The engineering review resolved the normative decisions as follows. Each row is a binding specification decision; implementation evidence is tracked in `tasks.md` Phase 34.

| Decision | Answer | Task |
|---|---|---|
| D1 — compatibility target | Pinned bbolt v1.4.0 standard-engine surface only; no `main`/later-release claim. Main-only API and behavior are inventoried in `contracts/main-scope-gap-analysis.md`. | T270 |
| D2 — bucket move surface | Superseded 2026-12-17 by CD-10: `Bucket::move_bucket` is provided (FR-066c, T363). Former decision: keep `Tx::move_bucket` as the only public move operation; FR-010/FR-035 and the API contract record the intentional `Bucket::move_bucket` omission. | T271 |
| D3 — close contract | `DB::close` waits for active transactions; add pending read/write close tests and synchronization. | T259 |
| D4 — deterministic frontier | Amend FR-055/SC-025: Shuttle is required; fork-based ffs is deferred and not retained. | T272 |
| D5 — failure injection | Add ENOSPC/resize, meta-write, fsync, and interrupted-commit injection with last-committed-state assertions. | T260 |
| D6 — statistics parity | Superseded by CD-3 (2026-12-15): count `split`/`rebalance`/`rebalance_time_ns` like the reference and retire the zero-counter exclusion. | T340 |
| D7 — platform support | Add a Linux/macOS/Windows CI matrix for the applicable gates and keep the documented platform claim. | T262 |
| D8 — evidence and fuzz acceptance | Regenerate evidence at the checked-out revision, add a stale-revision guard, emit machine-readable fuzz evidence, and make the release gate consume it. | T266, T267 |
| D10 — panic-source gate | Library product code denies `unwrap_used`, `expect_used`, `panic`, `unreachable`, `todo`, and `unimplemented`; non-debug `assert!` is inventoried by source scan because no clippy lint flags it. A site remains only with a documented invariant and an explicit allowance; untrusted-byte decoding uses fallible slice APIs with no indexing. The gate is fail-closed on unlisted sites and stale allowances, mirroring FR-045. | T296, T298 |

### Decisions resolved (2026-12-11c → confirmed 2026-12-14)

| Decision | Resolution | Prior alternative | Task |
|---|---|---|---|
| D9 — byte types and verified-crate dependencies | Confirmed (2026-12-14, ED9): keep `bytes`, `bytemuck` (without `derive`), and `fnv` in `[dependencies]` and actively wire their verified safe APIs (`bytes::BytesMut`/`Bytes` in `common::types::{PageBuf, SharedBytes}` for `OwnedPage` and `RawBucket::inline_page`, `fnv::FnvHasher` in `common::meta::fnv1a64`, and `bytemuck::fill_zeroes` for page/slot zeroing) while keeping public reads zero-copy `&'tx [u8]`, staged `Inode` `Key`/`Value` as `Vec<Byte>`, safe little-endian wire codecs, and zero `cargo-machete` ignores. `bytemuck` derives (`Pod`/`Zeroable`) and wire typed-casts remain prohibited. | Remove `bytes`, `bytemuck`, and `fnv` from `[dependencies]`. | T299, T336 |
| D11 — lock retry interval | Confirmed (T301): keep the finer 5 ms retry, named `FLOCK_RETRY_INTERVAL` in `src/common/types.rs` (ED10), recorded in the parity matrix as a bounded timing deviation. | Match bbolt's 50 ms `flockRetryTimeout` exactly. | T301, T335 |

### Business-logic decisions (2026-12-11b)

| Decision | Answer | Task |
|---|---|---|
| B1 — sequence overflow | `u64` wrap to 0, durable, debug/release agree | T277 |
| B2 — `no_grow_sync` | Skips growth fsync; meta durability unchanged unless `no_sync`; failure injectable | T278 |
| B3 — option validation | `page_size` 0 or power-of-two; invalid sizes → `Error::Invalid`; `initial_mmap_size` page-aligned; `timeout == 0` waits forever; `read_only` ignores sync flags | T279 |
| B4 — engine feature map | `contracts/engine-feature-map.md` is the navigation inventory; gaps carry tasks | T282 |
| B5 — TLA+ coverage | Extend close/failure/batch model boundaries; functional gaps stay with tests/fuzz/DST | T281 |
| B6 — compatibility-API performance | Optimize internals only; Criterion baseline + 5% budget | T283 |

### Closure Gates

The analysis findings remain open until the corresponding gate passes:

1. The scope decision is recorded and all downstream compatibility claims use the same scope.
2. `Bucket::move_bucket`, pending-transaction close, or their explicit exclusions are specified and tested.
3. Verification evidence is regenerated at the current revision and a stale-revision check is enforced.
4. The parity matrix counts, exclusion citations, and false mappings are corrected.
5. The ffs, failure-injection, platform, and statistics decisions have executable evidence or documented exclusions.
6. The missing FR/SC task references are added or a traceability appendix is accepted.
7. `cargo doc --no-deps` and rustdoc warning gates run in CI.
8. Fuzz evidence and all release gates are reproducible from a clean checkout.

### Remediation status (2026-12-11 — closed in Phases 34–37; superseded by 2026-12-14 findings below)

**Closed in Phases 34–37 (`T258`–`T301`).** All 2026-12-11 analysis (`AF-001`–`AF-021`),
convergence (`CF-01`–`CF-08`), and panic/constant-hygiene (`PF-07`–`PF-17`) tasks landed and are
marked `[X]` in `tasks.md`. Follow-up defects discovered by the 2026-12-14 live probes and
cross-artifact audit (including `ERF-001`–`ERF-023`, residual layout literals, verified-crate
reconciliation, CI/Kani guard holes, and parity-free recovery) are tracked in `§Engineering Review
Findings (2026-12-14)` and Phase 38 (`T302`–`T337`).

### Convergence Findings (2026-12-11)

A `$speckit-converge` audit compared the codebase to this specification, `plan.md`, and
`tasks.md`. Existing open tasks own the close-wait, failure-injection, cross-process-lock,
fuzz-evidence, TLA+, performance, and DX work. The following gaps were appended as Phase 36
tasks (T287–T294); the specification amendments are recorded in the cited FRs.

| ID | Severity | Gap | Evidence | Spec action | Task |
|---|---|---|---|---|---|
| CF-01 | HIGH | `RawDB::meta()` panics on double-invalid metadata reachable from public `stats()`/`sync()` | `src/db.rs:784` | FR-015 amended: public paths return `Error::Invalid`, never panic | T289 |
| CF-02 | MEDIUM | `DB::close` syncs unconditionally even under `no_sync` | `src/db.rs:1098` | FR-039 amended: documented durability safety net | T288 |
| CF-03 | MEDIUM | MSRV scope undocumented/unenforced; Shuttle blocks Rust 1.85 test builds | `Cargo.toml`, `shuttle-engine 0.1.9` | Assumptions + README/plan updated; `msrv` CI job added | T287 (closed) |
| CF-04 | MEDIUM | No design-pattern parity matrix | feature map | FR-020 amended; `contracts/engine-feature-map.md` §15 added | T290 (closed) |
| CF-05 | MEDIUM | No machine-checkable public API surface snapshot | `src/lib.rs` | FR-057 amended | T291 |
| CF-06 | MEDIUM | No unsafe inventory/Miri/ASan evidence | `scripts/check-allowlist.sh` | FR-045 amended | T292 |
| CF-07 | MEDIUM | Interop fixtures not audited per format feature | `tests/interop.rs` | FR-016 amended | T293 |
| CF-08 | MEDIUM | No error-path matrix for every public variant | `src/errors.rs` | FR-015 amended | T294 |

### Port-Fidelity and DX Findings (2026-12-11)

The engineering review verified bbolt design patterns, API compatibility, crate/struct design,
memory safety, and edge/exception proof. Findings not already covered by AF-001..AF-021 or
CF-01..CF-08:

| ID | Severity | Finding | Spec/plan action | Task |
|---|---|---|---|---|
| PF-01 | MEDIUM | Performance profiling evidence (allocation counts, lock-hold timings) is not recorded | FR-044 amended | T283 |
| PF-02 | MEDIUM | No Go→Rust migration guide or verification-ladder navigation guide | FR-022 amended | T285/T286 |
| PF-03 | LOW | FR-010 wording "complete bucket lifecycle" conflicts with the intentional `Bucket::move_bucket` omission | FR-010 reworded to the single `Tx::move_bucket` move surface | — (resolved 2026-12-11) |
| PF-04 | LOW | `mmap_flags` effect is best-effort and only open/write success is tested | Edge case tracked | T276 |
| PF-05 | INFO | Design-pattern parity is complete for the standard engine; deliberate deviations are listed in `contracts/engine-feature-map.md` §15 | Recorded | — |
| PF-06 | INFO | Unsafe inventory is exactly four allowlisted sites with SAFETY comments; Miri/ASan remains open | FR-045 amended | T292 |
| PF-07 | CRITICAL | **Public-path panic on a crafted, checksum-valid file.** `Freelist::free` asserts `!cache.contains(id)` ("page N already freed"). Open-time validation checks only identity, version, and checksum, so a file whose meta sets `freelist >= pgid` opens successfully and `db.update(\|_\| Ok(()))` panics at `src/freelist.rs:236` (reproduced with a repaired FNV-1a checksum). This violates Constitution VI and FR-015/SC-006. Existing fuzz targets cannot find it: none repairs the checksum, so every meta-body mutation is rejected at validation and semantic meta constraints behind a valid checksum are never fuzzed. | FR-002 amended (high-water/overlap validation at open); FR-015 amended (`assert!` is a panic source); FR-053 amended (checksum-repairing structured fuzz) | T295, T297 |
| PF-08 | HIGH | **No mechanical gate for product-code panic sources.** Only `unsafe` is inventoried (`scripts/check-allowlist.sh`) and CI clippy runs default lints, so Constitution VI's "panics limited to unreachable internal invariants and tests" is unenforced. Measured on the library target with `-W clippy::unwrap_used -W clippy::expect_used -W clippy::panic -W clippy::indexing_slicing`: 19 `unwrap()`, 17 `expect()`, 4 `panic!`, and 10 non-debug `assert!` (not flagged by `clippy::panic`) — 50 explicit panic sources — plus 65 index/slice sites (17 untrusted-byte decode paths guarded elsewhere in the function, 16 fixed-layout writes into crate-sized buffers, 31 arena/tree index invariants, 1 checksum loop). | FR-015 amended: fail-closed panic-source inventory gate mirroring FR-045 | T296 |
| PF-09 | HIGH | **Reference-parity `panic!`s inside a `Result`-returning codec.** `Meta::write_to_buffer` panics when `root.root_page() >= pgid` or `freelist >= pgid` (bbolt `meta.write` panics identically). The Rust function already returns `Result`, so returning `Error::Invalid` is strictly safer at no API cost; record it as a bounded deviation (error instead of reference panic) in the parity matrix. On the probed path the `root` case is already rejected earlier with `Err(invalid database)`; the invariant remains unguarded for the freelist case and for direct callers. | FR-015 amended; parity-matrix annotation | T295 |
| PF-10 | MEDIUM | **Duplicated little-endian codec helpers.** `common/page.rs` owns `read_u16/u32/u64` and `put_u16/u32/u64`; `node.rs` carries private copies of `read_u32`, `put_u16/u32/u64`. This breaks the AGENTS.md one-source-of-truth rule, and the proof-mounted codec is the `page.rs` set — the `node.rs` copies sit outside the Verus/Kani surface. | plan.md codec ownership; Constitution IV | T298 |
| PF-11 | MEDIUM | **Decode-path safety is non-local.** 16 `try_into().unwrap()` sites follow range checks stated lines away (`page.rs`, `meta.rs`, `bucket.rs`, `node.rs`), and decode slices rely on cross-module invariants (`node.rs:1015-1028`, `cursor.rs:444` inline page, `meta.rs:393-400`). Each is currently safe but not locally provable and not lint-enforced; MSRV 1.85 provides `first_chunk::<N>()`/`split_at` for guard-free fallible decoding. | FR-015 amended: untrusted-byte decoding MUST use fallible slice APIs | T298 |
| PF-12 | MEDIUM | **Byte-type aliases and dependencies are inconsistent.** `pub type Byte = u8` is `pub` inside a `pub(crate) mod` (unreachable, misleading visibility); the owned `Key`/`Value` aliases are used only by `Inode` (7 uses). `bytes 1.10`, `bytemuck 1.24 (derive)`, and `fnv 1.0.7` are declared production dependencies with zero uses, `bytemuck` use is simultaneously prohibited by `scripts/check-allowlist.sh`, and no unused-dependency gate exists. `bytes::Bytes` is an atomically refcounted shared buffer that fits async I/O, not a single-writer copy-on-write engine whose reads are already zero-copy `&'tx [u8]`; `&[u8]: Ord` already matches Go `bytes.Compare`; no measured hotspot justifies either crate. | D9 decision; FR-045 amended; plan/research dependency tables | T299 |
| PF-13 | LOW | **Two meta-selection implementations diverge.** `common::meta::select_meta` returns `Err` and is tested as panic-free, while `RawDB::meta()` re-implements selection and panics (CF-01). | T289 scope: route the runtime selector through the tested function | T295 |
| PF-14 | INFO | `unwrap()`/`expect()` in rustdoc examples, test modules, and `#[cfg(test)]` helpers are idiomatic and exempt from the product-code policy. | Recorded | — |
| PF-15 | MEDIUM | **Architecture mapping-size matrix diverges from the reference.** bbolt v1.4.0 caps `mips64/mips64le` at 512 GB and `mips/mipsle` at 1 GB, and defines 256 TB for `riscv64`/`s390x`; `src/os.rs` gives mips64 256 TB, mips 2 GB, and has no arm for riscv64/s390x, so the crate fails to compile at `src/db.rs:665` on those targets. | plan platform note; `os.rs` matrix aligned | T301 |
| PF-16 | LOW | **Lock retry interval is a magic literal that differs from the reference.** `src/db.rs:279` sleeps 5 ms; bbolt names `flockRetryTimeout = 50 ms`. Timing only, but undocumented. | D11 decision; named constant | T301 |
| PF-17 | MEDIUM | **Safe-codec translation introduced unnamed layout literals.** 24 of the 32 reference-declared constants are named in Rust, 2 exist only as unnamed or divergent literals (PF-15/PF-16), and 6 have no Rust counterpart by design (PF-18). But Go's struct fields became raw byte offsets: page header fields (`8/10/12`), leaf/branch element fields (`0/4/8/12`), and meta body fields (`0..64`, checksum span `56`) across `page.rs`, `node.rs`, `meta.rs`; reserved and initial page ids `0–4` as literals (`meta.rs:91,342-374,387`; `tx.rs:504,1086,1300`; `freelist.rs:91,232`); count sentinel `0xFFFF` (`freelist.rs:454`, `node.rs:1094`); inline threshold `/4` (`tx.rs:1179`); meta error rank `2/1/0` (`meta.rs:441-446`). The hand-written `PAGE_HEADER_SIZE` and element sizes have no compile-time pin to the reference layout. | FR-002 amended (named, compile-time-pinned layout constants); `contracts/file-format.md` reference-ownership table added | T300 |
| PF-18 | INFO | Reference constants with no Rust counterpart by design: `maxAllocSize`/`pageMaxAllocSize` (Go unsafe array bounds with no semantic check), `IgnoreNoSync` (vestigial in v1.4.0; OpenBSD is not a declared target), `FreelistArrayType`/`FreelistMapType` strings (Rust uses an enum), and `calldepth` (logger). bbolt `main` keeps every format constant identical to v1.4.0 and only removes the per-arch map/alloc caps, so no action arises from `main`. | Recorded in `contracts/file-format.md` | — |

### Measured panic-source inventory (2026-12-11c)

Command: `cargo clippy --lib --all-features -- -W clippy::unwrap_used -W clippy::expect_used -W clippy::panic -W clippy::indexing_slicing` plus a source scan for non-debug `assert!` (which `clippy::panic` does not flag).

| Class | Count | Disposition |
|---|---:|---|
| Public-reachable panic on invalid input | 2 | Fix: `src/db.rs:784` (CF-01/T289), `src/freelist.rs:236` (PF-07/T295) |
| Reference-parity `panic!` in a `Result` function | 2 | Return `Error::Invalid` (PF-09/T295) |
| Provably guarded codec `try_into().unwrap()` / init `expect` | 17 | Rewrite with fallible slice APIs (PF-11/T298) |
| Internal-invariant `unwrap`/`expect`/`assert!`/`panic!` | 29 | Documented invariant + lint allowance, or type-level branding (T296) |
| Untrusted-byte decode slices | 17 | Fallible slice APIs (PF-11/T298) |
| Fixed-layout writes into crate-sized buffers | 16 | Named offsets + fallible slice APIs (T298/T300) |
| Arena/tree index invariants | 31 | Iterator APIs where natural; otherwise documented invariant (T296) |
| Checksum loop indexing | 1 | Iterator (T298) |

Reproduction for PF-07: open a fresh 4-page database, patch both meta bodies to `freelist = 3`, `pgid = 3`, recompute FNV-1a, reopen, then call `db.update(|_| Ok(()))` — the call panics with `page 3 already freed`. The same probe with `root = 100`, `pgid = 4` returns `Err(invalid database)` without panicking.

## Engineering Review Findings (2026-12-14)

An engineering review of the implementation at commit `488941f` (HEAD `99b33dc`) ran live probes against the engine and the pinned Go oracle. The default suite passes 379 of 380 tests — the one failure is ERF-010 — while workloads that span more than one leaf and then delete or prepend keys corrupt the tree. The property test cannot reach a second leaf and the fuzz targets are not designed to, which is why earlier review rounds and the ticked checklist items did not detect these defects. These findings add no public API surface: the "Required behavior" column restates what the cited requirements already demand. `EDn` denotes decision Dn of the review. The review report is kept outside this repository; this section is the durable record.

### Release-blocking findings

| ID | Severity | Finding | Required behavior | Requirement | Task |
|---|---|---|---|---|---|
| ERF-001 | P0 | Rebalance chooses the merge sibling by the order in which leaves were first accessed rather than by key order, so the wrong pair of leaves is merged. Probe: read the last leaf, then delete `k0016`–`k0020`; `k0021`–`k0023` become unreachable and the reference consistency check reports a misordered leaf. | After any sequence of inserts and deletes, every remaining record is reachable in key order and the committed file passes the reference consistency check. | FR-004, FR-009, FR-016, FR-026, SC-012 | T310, T311 |
| ERF-002 | P0 | A merge does not schedule the surviving leaf for rewrite when that leaf was only read in the transaction, so the absorbed records are never written. Probe: 60 records, read one record of the first leaf, delete 13 records of the next leaf; two committed records are gone after reopen (45 of 47 remain). | Every record absorbed by a merge is present after commit and reopen. | FR-004, FR-008, FR-017, FR-026, SC-002 | T311 |
| ERF-003 | P0 | A split can write a branch entry that points to page 0. Probe: 200 records, then 500 smaller keys prepended in a second transaction at 1 KiB pages; the root branch holds an entry for `a0465` that points to page 0, the reference rejects the file (`page 0: multiple references`), and the bucket cannot be opened after reopen. | A committed file contains no page-0 or out-of-range page reference, and every bucket written by a committed transaction is readable after reopen and by the reference implementation. | FR-002, FR-016, FR-026, SC-005 | T312 |
| ERF-004 | P0 | Pages of nodes removed by a merge, a removal, or a root collapse are never returned to the free space; the reference consistency check reports `unreachable unfreed`. | After commit, the free space equals exactly the pages that are unreachable from the selected metadata, and no page is both live and free. | FR-004, FR-016, SC-005 | T311 |
| ERF-005 | P0 | Nearest-match seek reports "not found" when the answer is the first record of the following leaf. Probe: 15 of 99 boundary seeks in read-only and writable transactions. | Seek returns the smallest key greater than or equal to the sought key wherever that key lives, and reports "not found" only when no such key exists. | FR-012, FR-020 | T304 |
| ERF-006 | P0 | Inside a write transaction, traversal stops at a leaf that deletes in the same transaction have emptied; `first` and `last` return nothing on an emptied edge leaf; a positioned delete followed by `next` stops early. Probe: 35 of 47 records are invisible to a new cursor in the same transaction, and all 47 are visible after reopen. | Within a transaction, traversal visits every record in the transaction's view regardless of earlier deletes in that transaction. | FR-009, FR-012, FR-020 | T304 |
| ERF-007 | P0 | Bucket deletion and move free pages by walking the on-disk tree as it was at transaction start. Deleting a child bucket and then its parent frees pages twice (`Error::Invalid`); moving a bucket and then deleting its source frees live pages (`Error::Invalid`); a persisted nested bucket promoted to the top level is not found (`Error::BucketNotFound`); a bucket moved into its own descendant succeeds and is lost. | Pages of a deleted or moved tree are freed exactly once, from the transaction's live state. A persisted nested bucket promoted to the transaction root is accessible. Moving a bucket into itself or one of its descendants returns an error and changes nothing. | FR-008, FR-010, FR-019, FR-035 | T306 |
| ERF-008 | P0 | On a commit that does not grow the file, data and free-list pages are not synchronized before the metadata page is written; only the metadata page is synchronized. Found by code review against the reference commit order; not reproduced. | With durability enabled, data and free-list pages reach stable storage before the metadata page is written, on every commit including those that do not grow the file. A power loss at any commit step reopens either the previous or the new committed state, never a mixture. `docs/arch.md` and `contracts/btree-engine.md` state the same order. | FR-003, FR-008, FR-019, FR-022, SC-002 | T307 |
| ERF-009 | P0 | A read transaction takes its snapshot and registers its page pin in two unsynchronized steps; the writer's pending-page release can run between them and recycle pages of that snapshot. Found by code review; not reproduced. | A read transaction's snapshot and its page pin are established as one step relative to page release, so no page of an open snapshot is freed or reused. | FR-006, FR-007, FR-032, FR-043, SC-004, SC-017 | T317 |
| ERF-010 | P0 | The default test gate is red at `99b33dc`: `cargo nextest run` reports 379 of 380 passing, and the failure is the stale-revision guard reporting that the verification evidence still names `697761e`. | Evidence is regenerated at the checked-out revision only after ERF-001 to ERF-009 are fixed and the ERF-014 regimes are in place, and the default gate is green before any other work is accepted on the branch. | FR-059, SC-028, SC-029 | T332 |
| ERF-019 | P0 | Production release builds evaluate `BOLTDB_TEST_MAPPING_FAILURE` unconditionally (`src/db.rs:375-378,505-506`), creating an environment-variable DoS backdoor in release binaries, unlike `BOLTDB_TEST_IO_FAILURE` which is gated behind `#[cfg(any(test, debug_assertions))]`. | Failure-injection environment hooks MUST NOT execute in non-test release builds; gate `BOLTDB_TEST_MAPPING_FAILURE` under `#[cfg(any(test, debug_assertions))]` and pin the gate in `tests/verification_contract.rs`. | FR-015, FR-046, SC-006, SC-020 | T334 |
| ERF-020 | P0 | Parity-free meta recovery (`select_meta` allows odd txid in physical slot 0) is broken on the next commit: `RawDB::open` caches `active_meta` by `txid() % 2` and initializes the opposite slot to `Meta::default()` (`src/db.rs:532-540`), so `write_meta` (`src/db.rs:656`) can overwrite the sole valid meta copy on disk and—on write/fsync failure—zero it out via `restore_meta_slot` (`src/db.rs:691`). In addition, `build_mapping` (`src/db.rs:805`) and `publish_meta_with_mapping` (`src/db.rs:819`) advance `datasz` before `write_meta` succeeds, and growth `f.sync_all()` (`src/db.rs:790-792`) uses `Ordering::Relaxed` and bypasses `sync_file()`. | Open MUST preserve both decoded disk meta slots and track the active physical slot so the next commit always writes to the non-active slot without clobbering or zeroing the valid copy on failure. `datasz` MUST advance only after `write_meta` succeeds, and growth sync MUST route through `sync_file()` with `Ordering::Acquire`. | FR-003, FR-008, FR-019, FR-046, SC-002 | T334, T307 |

### Parity and verification findings

| ID | Severity | Finding | Required behavior | Requirement | Task |
|---|---|---|---|---|---|
| ERF-011 | P1 | The split minimum and the rebalance threshold differ from the reference: a leaf splits at two entries instead of four, and rebalance ignores the bucket fill percent, so identical data can produce a different page layout. | Split and rebalance apply the reference minimum-key rule (no split below four entries) and the bucket fill percent. | FR-016, FR-020, FR-027 | T313 |
| ERF-012 | P1 | `verify/specs/Bolt.tla` does not model the reference commit protocol or B+tree. Tree state is disconnected from commit, free-list, and reader actions; only one commit and one reader are possible; a commit may select any metadata slot instead of the one its transaction id selects; and the model contains a repair action and a one-key redistribution that the reference does not have. TLC passes (7,386,670 states) and shows nothing about ERF-001 to ERF-009. | Tree state is coupled to commit, free-list, and reader state; the metadata slot follows transaction-id parity; the bounds allow at least three transactions and two readers; tree actions are limited to merge, removal, and root collapse; every `Safety` conjunct is named by a hidden-state inventory row. | FR-047, FR-049, SC-021, SC-022 | T322, T323, T324 |
| ERF-013 | P1 | All 130 checklist items are ticked while 17 ticked claims are contradicted by ERF-001 to ERF-012 (`checklists/btree-engine.md` CHK013, CHK016, CHK020–CHK022, CHK026–CHK028, CHK034, CHK036; `checklists/foundation-quality.md` CHK014, CHK017, CHK018, CHK027; `checklists/api.md` CHK027, CHK029, CHK032). Two evidence rows in `checklists/api.md` are copied from `checklists/btree-engine.md`. `hidden-state-inventory.md` cites two TLA+ invariants and one function name that do not exist, and `tests/hidden_state_inventory.rs` checks only that each cell is non-empty. | A checklist item is ticked only with evidence that exists and passes, and the inventory validation rejects a cited invariant, proof, or test name that does not exist. | FR-047, SC-021 | T309, T326 |
| ERF-014 | P1 | The randomized gates do not reach a tree with more than one leaf. The property test runs at most 32 operations of 2-byte keys and 4-byte values at 4 KiB pages (about 700 bytes of records, less than one leaf), and the fuzz targets use 2-byte keys and 3-byte values with no regime designed to trigger merges or multi-level splits. ERF-001 to ERF-007 therefore pass every existing gate. | Randomized acceptance includes small-page regimes that produce multi-level trees, deletes that trigger merges, prepends that trigger multi-level splits, and cursor operations, each followed by reopen and an invariant check. | FR-026, FR-052, FR-053, SC-012, SC-024 | T303, T315, T316 |
| ERF-015 | P1 | The differential run compares end-state snapshots of single-operation transactions only: no cursor stop, rollback, multi-operation transaction, or bucket move is compared, and its Rust file is not checked by the reference. The one test that runs the reference consistency check on a Rust-written file uses a workload with no leaf merge. | The differential protocol covers multi-operation transactions, cursor stops, rollback, and bucket moves, compares results after every operation, reduces a failing sequence to a replayable corpus entry, and runs the reference consistency check on the Rust file. | FR-021, FR-042, FR-056, FR-058, FR-059, SC-029 | T318, T319, T320, T321 |
| ERF-016 | P2 | Miri in CI covers only the page, bucket-header, and node-payload codecs, and no mutation testing exists, so nothing measures whether the tests detect a wrong comparison operator or threshold. | Miri covers the pure node, cursor, and freelist logic, and a scheduled mutation run on those modules records surviving mutants against a stated budget. | FR-045, FR-060 | T302, T328, T329 |
| ERF-017 | P2 | Every commit loads the whole tree of every bucket and forces every bucket root to be rewritten, so commit cost grows with database size rather than with the change. Found by code review; not measured. | Commit work is proportional to the touched paths: an edit in one bucket does not rewrite the root of an untouched bucket. Acceptance compares page writes against a recorded baseline and runs only after the correctness gates pass. | FR-033, FR-044, SC-011 | T308, T330 |
| ERF-018 | P2 | Lookups and seeks on committed pages scan page entries linearly instead of by binary search. | Lookups and seeks on committed pages perform a binary search on every page. | FR-033, FR-044 | T305 |
| ERF-021 | P1 | Verification and CI guard holes weaken enforcement: `.github/workflows/ci.yml:6` watches `main` instead of default branch `master`; `lint` omits `scripts/check-allowlist.sh`; `release-gate` runs `run-verification.sh` (without `--require-fuzz`) before `run-integrated-verification.sh` mutates fuzz evidence; `miri` sets global `-Zmiri-disable-isolation` on pure unit tests; and `verify/formal/kani/node_arena.rs:9` caps `count <= 4`, making `split_node_index`'s threshold branch unreachable under Kani. | CI `push` MUST target `master`; `lint` MUST execute `scripts/check-allowlist.sh`; `release-gate` MUST run integrated/fuzz verification before finalizing and validating report hashes with `--require-fuzz`; pure Miri suites MUST run without `-Zmiri-disable-isolation` and separate from file-I/O fixtures; Kani `split_index_is_bounded` MUST cover `count <= 5` so the split threshold branch is verified. | FR-045, FR-048, FR-051, FR-053, SC-019, SC-022, SC-032 | T328, T337 |
| ERF-022 | P1 | Rust engineering and constant/dependency hygiene drifted: crate-wide `#![allow(clippy::mut_from_ref, ...)]` (`src/lib.rs:65-70`) suppresses a soundness lint; `#![cfg_attr(..., deny(...))]` is spliced inside the crate doc-example fence (`src/lib.rs:21-31`); `src/node.rs:7` carries blanket `#![allow(dead_code)]`; `src/common/meta.rs:80-89` still indexes `bytes[index]`; non-FFI `#[repr(C)]` remains on `Inode`/`BucketStats`; legacy `extern crate` and unreachable `pub const MAX_MAP_SIZE` remain; 7 residual layout magic literals and unchecked `pgid * ps` / `index as u32` casts survive T300; cross-module constants are split across 7 files instead of `src/common/types.rs`; and `bytes`/`bytemuck`/`fnv` sit unused behind `cargo-machete` ignores while `bytemuck` is prohibited. | Remove the crate-wide `allow`, doc-fence splice, legacy `extern crate`, non-FFI `#[repr(C)]`, and blanket `dead_code`; centralize cross-module constants in `src/common/types.rs` (Shape A, ED10) and eliminate all 7 residual literals plus unchecked offset/index casts; replace brittle `include_str!` checks in `tests/format_constants.rs`; keep and actively wire `bytes`, `fnv`, and non-derive `bytemuck` (ED9) with zero `cargo-machete` ignores. | FR-002, FR-015, FR-030, FR-045, SC-019 | T335, T336 |
| ERF-023 | P1 | Phase 38 mechanics and formal-contract seams had four cross-artifact gaps: `NodeSource` lacked `evict(pgid)` (and `materialize` omitted `arena.contains(id)`) plus unmaterialized lone-child load in `collapse_root`, risking stale `NodeId` hits in `RawBucket.nodes`; `T310`–`T311` omitted `verify/formal/kani/node_arena.rs:69` (`adopt_fields`) and `src/formal_pin.rs`; `T322`–`T324` dropped `FR-049`/`B5` batch/resize/handle/close/lock-order TLA+ actions and omitted updating `tests/verification_contract.rs`/`formal-coverage-ledger.json`/`tests/hidden_state_inventory.rs`; and `T305` placed `pub(crate)` `MappedPage` tests in external `tests/page_test.rs`. | `NodeSource` MUST include `evict(pgid)` and `collapse_root` MUST materialize untouched children; `T310`–`T311` MUST update Kani and `formal_pin`; `BoltCommit.tla` MUST retain all `FR-049`/`B5` actions/invariants and `T324` MUST update all contract tests/ledgers; `T305` synthetic `MappedPage` unit tests MUST live in `src/common/page.rs` or `src/cursor.rs` (Miri-eligible). | FR-026, FR-031, FR-047, FR-049, FR-051, SC-021, SC-022 | T310, T311, T324, T305 |

`P38` is implemented by Phase 38 of `tasks.md` (`T302`–`T337`); each row's task column is populated with its exact task IDs at closure (`T333`).

### Required Normative Decisions

| Decision | Requirement refs | Decision needed |
|---|---|---|
| ED2 — harness structure | FR-058, FR-059 | Where the extended differential and interop harness lives: a new `tests-compat/` tree, or the existing `tests/` harness extended in place. |
| ED3 — engine fix shape | FR-024, FR-026, FR-031 | How ERF-001 to ERF-007, ERF-011, and ERF-018 are fixed: port the reference node and cursor mechanics, or apply a minimal patch to the arena. |
| ED4 — durability and reader pin | FR-007, FR-008, FR-019 | Whether ERF-009 is fixed together with ERF-008, or deferred and recorded as a known issue. |
| ED5 — TLA+ rework | FR-049 | Whether the model is split into a commit-protocol model and a B+tree model, or extended in place. |
| ED6 — AI-code gates | FR-052, FR-053, FR-060 | Which gates are added: small-page regimes, a page-graph invariant checker, a wider Miri scope, and mutation testing. |
| ED7 — checklist remediation | FR-047, SC-021 | Whether contradicted checklist items are un-ticked and citations become checked, or only copied rows are fixed. |
| ED8 — commit cost | FR-025, FR-044 | Whether ERF-017 is fixed in the same slice as ED3, or in the slice after the correctness gates are green. |
| ED9 — verified-crate dependencies (`bytes`, `bytemuck`, `fnv`) | FR-045, FR-039 | Whether to drop unused `bytes`/`bytemuck`/`fnv` or keep them and wire their verified safe APIs while reconciling FR-045 and `cargo-machete`. |
| ED10 — common constants layout (`src/common/types.rs`) | FR-002 | Whether cross-module constants consolidate in `src/common/types.rs` with codec-private wire offsets local (Shape A) or all wire offsets also move into `types.rs` (Shape B). |

### Decision record (2026-12-14)

ED2 to ED8 were confirmed by the owner ("confirm defaults") on 2026-12-14; ED9 and ED10 were confirmed by the owner ("Shape A for `src/common/types.rs`; keep `bytes`, `bytemuck`, `fnv` and wire verified crate APIs") on 2026-12-14. Every decision below is binding; alternatives remain recorded for traceability and are not implemented.

| Decision | Decision (confirmed default) | Alternative not chosen |
|---|---|---|
| ED2 — harness structure | Extend the existing harness (`tests/go/interop`, `tests/interop.rs`, `fuzz/`, `scripts/run-integrated-verification.sh`): one oracle, one replay driver, one entry script. | A new `tests-compat/` workspace with its own Go oracle program and Rust harness crate. |
| ED3 — engine fix shape | Port the reference mechanics: sibling lookup by parent key order, merge survivor rewritten, page ids returned on release, parent separators inserted only after the page exists, reference thresholds; the cursor and bucket-namespace fixes are included. | A minimal patch on the arena: order the children list by key, add the survivor flag and page freeing, and filter page-0 entries at write. |
| ED4 — durability and reader pin | Full parity: data pages synchronized before the metadata page, pin registered with the snapshot under one lock, an ordering test and a deterministic schedule, corrected architecture documentation. | Data sync only; the reader-pin window is recorded as a known issue. |
| ED5 — TLA+ rework | Two coupled models, a commit-protocol model and a B+tree model, sharing one include. | One model extended in place. |
| ED6 — AI-code gates | All four: small-page regimes, page-graph checker, wider Miri scope, and scheduled mutation testing with a stated budget. | Small-page regimes and the page-graph checker only. |
| ED7 — checklist remediation | Un-tick the contradicted items with a note per finding, rewrite copied rows, and make cited invariant and test names checked. | Fix copied rows and stale citations only. |
| ED8 — commit cost | Defer one slice: record a baseline now and fix after the correctness gates are green. | Fix together with ED3. |
| ED9 — verified-crate dependencies | Keep `bytes`, `bytemuck` (without `derive`), and `fnv` in `[dependencies]` and actively wire verified safe APIs: `common::types::{PageBuf, SharedBytes}` (`bytes::BytesMut`/`Bytes`) for `OwnedPage` and `RawBucket::inline_page`, `fnv::FnvHasher` in `common::meta::fnv1a64`, and `bytemuck::fill_zeroes` for page/slot zeroing, yielding zero `cargo-machete` ignores. Committed reads stay zero-copy `&'tx [u8]`; durable wire codecs stay safe little-endian; `bytemuck` `Pod`/`Zeroable` derives and wire typed-casts remain prohibited. | Remove `bytes`, `bytemuck`, and `fnv` from `[dependencies]`. |
| ED10 — common constants layout | **Shape A**: centralize all cross-module format/engine constants in `src/common/types.rs` (public `MAX_KEY_SIZE`/`MAX_VALUE_SIZE` re-exported by `bucket`/`lib`), keep codec-private wire field byte offsets (`*_OFFSET`) encapsulated in `src/common/{page,meta,bucket}.rs` and compile-time pinned to `types.rs`, eliminate all residual layout literals, and replace `include_str!` checks in `tests/format_constants.rs` with compiled value/layout assertions. | **Shape B**: move every codec-internal byte field offset (`PAGE_*_OFFSET`, `META_*_OFFSET`, etc.) into `src/common/types.rs`. |

### Closure Gates

- [x] 1. ERF-001 to ERF-007 each have a deterministic regression test at a small page size that fails before the fix and passes after it, and the resulting file passes the reference consistency check (`tests/btree_rebalance.rs`, `tests/bucket_namespace.rs`, `tests/cursor_contract.rs`, `go_check`).
- [x] 2. ERF-008 and ERF-009 have an ordering test and a deterministic schedule (`tests/commit_order.rs`, `reader_pin_is_atomic_with_snapshot_under_writer_release`).
- [x] 3. The randomized and differential gates (ERF-014, ERF-015) reach multi-level trees and detect ERF-001 to ERF-007 when a fix is reverted (`tests/common/regime.rs`, `tests/btree_regime.rs`, `tests/differential_replay.rs`).
- [x] 4. The TLA+ model (ERF-012) couples tree state to commits, and its `Safety` names are the ones the inventory cites (`verify/specs/BoltCommit.tla`, `BoltBtree.tla`, `BoltCommon.tla`).
- [x] 5. No checklist item is ticked without existing, passing evidence (ERF-013; `tests/hidden_state_inventory.rs`, checklist rules).
- [x] 6. Evidence is regenerated at the checked-out revision and the default gate is green (ERF-010; T332).
- [x] 7. ED2 to ED10 are each confirmed or replaced by an owner decision.
- [x] 8. ERF-019 to ERF-023 pass their release-hook, parity-free meta recovery, Shape A constant/verified-crate hygiene, CI/Kani guard, and Phase 38 contract regressions.

### Remediation status (2026-12-14 — closed in Phase 38; two closures reopened by the 2026-12-15 findings below)

**Closed in Phase 38.** `T302`–`T337` implemented ERF-001 to ERF-023 and the default and integrated gates are green on the audited tree (422/422 tests, Verus 92/0, TLA+ 16/16 declared outcomes, Kani 162/0). The 2026-12-15 audit found that the ERF-009 closure is partial (CER-001) and that the evidence bundle names a revision that does not contain the implementation it verified (CER-005); both are tracked in the section below.

**Re-certified 2026-12-16 (T343 / CER-008).** The 17 checklist items un-ticked by ERF-013 (`api.md` CHK027/029/032; `btree-engine.md` CHK013/016/020/021/022/026/027/028/034/036; `foundation-quality.md` CHK014/017/018/027) were re-certified with their named passing tests at the audited tree: `reader_pin_is_atomic_with_snapshot_under_writer_release`, `promoted_persisted_nested_bucket_is_found_in_tx_and_after_reopen`, `cursor_boundary_matrix`, `sibling_merge_uses_key_order_after_out_of_order_reads`, `prepend_split_writes_no_page_zero_separator`, `seek_at_leaf_end_continues_to_next_leaf`, `non_growing_commit_syncs_data_before_meta`, `commit_touch_baseline_is_recorded_and_edit_is_correct`, `deep_regime_matches_model_and_page_graph`, `merge_regime_matches_model_and_page_graph`, `release_build_disables_mapping_failure_env_hook`, `data_sync_failure_keeps_previous_state`, and `differential_replay_matches_go_and_writes_corpus_on_mismatch`. All 13 cited test names resolve and pass; evidence notes in the checklists name the passing tests and ED7 citation enforcement remains active.

## Convergence and Release-Readiness Findings (2026-12-15)

`$speckit-analyze`, `$speckit-converge`, and `$plan-eng-review` audited the Phase 38 working tree (HEAD `99b33dc`, all of `T302`–`T337` ticked) against this specification, `plan.md`, and the pinned Go oracle, with the north-star question "is this a full port or a partial one, and what remains before a pre-beta release?". Every gate was re-run fresh rather than trusted from the evidence bundle. The engine core is a full port of FR-010 and the FR-016 format — the Go oracle reads a Rust-written file with the same page layout as its own, the ERF-001 to ERF-007 regressions are deterministic, and the TLA+ defect matrix catches each ERF class. The findings below are partial closures at the edges of Phase 38 and release-engineering gaps. They add no public API surface; the "Required behavior" column restates what the cited requirements already demand.

### Release-blocking findings

| ID | Severity | Finding | Required behavior | Requirement | Task |
|---|---|---|---|---|---|
| CER-001 | P0 | The ERF-009 window is still open: `load_writable` (`src/tx.rs:1777-1781`) calls `release_pending_pages()` under the writer lock only, while `RawDB::begin_read` holds `current_mapping.read()` across snapshot→pin and no writer path holds `current_mapping.write()` during the release. A reader preempted between `meta()` and `add_readonly_txid` across a writer transaction can have its snapshot's pages recycled by the next `begin_writable`. The Shuttle test `reader_pin_is_atomic_with_snapshot_under_writer_release` completes `begin()` before the writer starts and cannot observe the window; `BoltCommit.tla` `BeginRead` is the atomic step the Rust protocol does not implement. Found by code review against bbolt `db.go:772-805,828-847`; not reproduced. | Snapshot and page pin are taken in one critical section that also excludes the writer's pending-page release (bbolt `metalock`); a deterministic schedule that interleaves a reader begin with a writer begin fails before the fix and passes after; `docs/arch.md` §4/§5 and the hidden-state inventory state the lock. | FR-007, FR-043, FR-055 | T338 |
| CER-002 | P1 | `Bucket::stats` is not reference-equivalent: `RawTx::bucket_stats`/`local_bucket_stats` (`src/tx.rs:915-1016`) re-pack live inodes with `NodeData::leaf_groups`/`branch_capacity` instead of measuring the file's pages. Probe 2026-12-15, same file, bucket `b` with 1840 keys after range deletes: Go LeafPageN=20/LeafInuse=129332/LeafAlloc=327680/BranchInuse=483, Rust 9/129156/147456/232; `big`: Go LeafPageN=5, Rust 3; exact `TestBucket_Stats` workload: Go 3/73/81920, Rust 2/67/65536. Go reads the Rust-written file as identical to its own, so the engine layout is right and only the statistic is wrong. `parity-matrix.md` rows 40–46 are marked "Existing" on Rust-only tests that assert model numbers; `docs/arch.md` §7b says the statistic "reads the durable subtree". | On identical bytes, `Bucket::stats` equals bbolt `Bucket.Stats` for every field: the real pages of every unmaterialized subtree are walked (per-page used bytes, overflow, branch/leaf counts, depth) as `Bucket.forEachPage` does; a Go↔Rust statistics differential passes on both implementations' files; the exact `TestBucket_Stats` table is ported; the parity rows are re-certified. | FR-010, FR-038, FR-020, SC-015 | T339 |
| CER-003 | P1 | `DB::stats().freelist_inuse` reports 16 for an empty freelist where the reference reports 0 (`MemUsed()`). | Gauge fields match the reference on the same file, or the deviation is recorded in the parity matrix. | FR-038, SC-015 | T339 |
| CER-005 | P1 | The release evidence names a revision that does not contain the implementation it verified: `verify/evidence/manifest.json` pins `99b33dc` while the Phase 38 sources (69 modified and ~30 untracked files) are uncommitted; the bundle was regenerated from the dirty tree. `tests/verification_contract.rs:362-422` compares `recorded` with `HEAD` and never inspects the dirty tree, so it passes on a false premise. | The bundle names a committed revision that contains the verified sources; the staleness test fails when evidence is recorded at `HEAD` with a dirty `src`/`tests`/`examples`/`benches`/`fuzz`/`scripts`/`verify` tree; the bundle is regenerated after the implementation lands. | FR-024, SC-028, SC-029 | T341 |
| CER-010 | P1 | The crate is not packageable for a pre-beta release: `Cargo.toml` lacks `description`, `license`, `repository`, `documentation`, `keywords`, `categories`, `readme`, and `include`; `cargo package --list` ships 463 files including `verify/` (2.1 MB of evidence and TLA+ models), `docs/specs`, the Go oracle, and scripts; there is no `CHANGELOG.md` or `SECURITY.md`. | `cargo package` (dry run) passes with complete crate metadata, an `include` limited to `src/**`, `examples/**`, `LICENSE`, `README.md`, and `Cargo.toml`, a `CHANGELOG.md` pre-beta entry stating the v1.4.0 compatibility boundary and documented deviations, and a `SECURITY.md`; a contract test pins the manifest and include list. | FR-057, FR-022 | T345 |
| CER-011 | P1 | The entire Phase 38 implementation (engine, harness, formal models, CI, evidence, docs) is one uncommitted mass, which defeats the one-intent-per-commit and bisectability rules; `README.md` links an untracked mdBook (`docs/book.toml`, `docs/src/`). | The work lands as lane-scoped commits with the full gate green at each step (tests, fixes, performance, harness, verification, docs), followed by the evidence regeneration of CER-005; no commit mixes unrelated behavior, formatting, or cleanup. | FR-025, FR-060 | T346 |

### Parity, verification, and artifact findings

| ID | Severity | Finding | Required behavior | Requirement | Task |
|---|---|---|---|---|---|
| CER-004 | P2 | `TxStats::split`, `rebalance`, and `rebalance_time_ns` are never incremented (`split` is always 0 although `arch.md:152` says it reports live work and only `rebalance`/`rebalance_time_ns` are excluded), and the "rebalance is folded into the dirty-spill pass" rationale (`arch.md:153`, `src/tx.rs:1829`, `api-contract.md` §8/§11, D6) is stale since T330 runs the explicit `rebalance_bucket_live` pass that `arch.md:85` describes. | `split` increments when a node splits into two pages, `rebalance`/`rebalance_time_ns` count and time the rebalance pass like `node.rebalance()`; the D6 exclusion and its wording are retired in this specification, `api-contract.md`, `arch.md`, and the `TxStats` rustdoc; a test pins the counters. | FR-038, FR-022 | T340 |
| CER-006 | P2 | `verify/evidence/fuzz/last-run.json` records `seed: null` for every target because `scripts/run-fuzz.sh` only passes `-seed` when `FUZZ_SEED` is set and the evidence writer accepts a missing seed. | Fuzz evidence records a deterministic, persistent seed for every target; the script defaults to the CI seed or refuses to write evidence without one. | FR-052, FR-053 | T341 |
| CER-007 | P2 | The ED6 mutation budget is not a gate: the `mutation` job writes a step summary and says the budget is "enforced from the second run", but no baseline exists under `verify/evidence/` and nothing fails below ≥90 % (rebalance/split/spill/seek/next/prev) or ≥85 % overall. | The job parses caught/missed/timeouts, fails below budget, writes `verify/evidence/mutation/last-run.json`, and the contract test pins its schema. | FR-051, FR-060, SC-032 | T342 |
| CER-008 | P2 | Seventeen checklist items un-ticked by ERF-013 still read "evidence required" although every cited test exists and passes (`checklists/api.md` CHK027/029/032; `checklists/btree-engine.md` CHK013/016/020/021/022/026/027/028/034/036; `checklists/foundation-quality.md` CHK014/017/018/027), so Closure Gate 5 of the 2026-12-14 section is ticked on an uncertified checklist. | Each item is ticked with its passing test name or left open with a stated reason; the remediation status records the re-certification; the citation checks keep failing on a stale name. | FR-025, FR-047 | T343 |
| CER-009 | P3 | `DB.StrictMode` (depends on the excluded `Tx.Check`), `DB.String`, and `DB.GoString` are neither in the API surface nor in the excluded-surface list of `api-contract.md` §10. | The excluded surface is complete for every public bbolt v1.4.0 symbol not provided. | FR-010, FR-020 | T344 |
| CER-012 | P3 | Nightly rustc (Kani) reports a future incompatibility for the 29 `const _: () = assert!(…)` sites in `src/common/{page,meta,bucket}.rs`; `NodeArena::free`/`dereference` (`src/node.rs:694-733`) are vestigial `#[allow(dead_code)]`. | Const assertions use `::core::assert!`; dead arena helpers are removed. | FR-045, FR-030 | T347 |
| CER-013 | P3 | The fuzz-target inventory drifted: `contracts/industrial-verification.md` §5 said eight targets, SC-024 names nine (`meta_semantic_constraints`), and `fuzz/fuzz_targets/` holds ten (`regime_model` added by Phase 38); nothing pins the three together. | The contract's target table, SC-024, and `fuzz/fuzz_targets/` agree, and the contract test fails when a target directory has no contract row or a row names no directory. | FR-052, FR-053, SC-024 | T342 |

`P39` is implemented by Phase 39 of `tasks.md` (`T338`–`T347`); CER-013 rides in the T342 slice (CI and evidence guards). The remediation design is `plan.md` "Remediation Architecture: 2026-12-15 Convergence and Release-Readiness Findings", decisions `research.md` §24, model `data-model.md` "Convergence and release-readiness model", validation `quickstart.md` scenarios 31–40.

### Required Normative Decisions

| Decision | Requirement refs | Decision needed |
|---|---|---|
| CD-1 — reader-pin lock | FR-007, FR-043, FR-055 | Which lock excludes the writer's pending-page release from the reader's snapshot→pin window: a dedicated `meta_lock` mirroring bbolt's `metalock`, or the existing mapping write lock. |
| CD-2 — statistics source | FR-010, FR-038, SC-015 | Whether `Bucket::stats` measures the file's pages like the reference, or the re-packing model is kept and the divergence documented. |
| CD-3 — statistics counters | FR-038 | Whether `split`/`rebalance`/`rebalance_time_ns` are counted now that rebalance is explicit (retiring D6), or the zero behavior is kept with corrected wording. |
| CD-4 — evidence binding | FR-024, FR-052, SC-028, SC-029 | Whether the evidence bundle must name a committed implementation revision with a dirty-tree guard and seeded fuzz evidence, or the HEAD stamp is accepted. |
| CD-5 — mutation gate | FR-051, FR-060, SC-032 | Whether the mutation budget fails CI below threshold with a stored baseline, or stays a reported summary. |
| CD-6 — release engineering | FR-025, FR-057, FR-060 | Whether a pre-beta release requires complete crate metadata, a restricted `include`, CHANGELOG/SECURITY files, a passing `cargo package` dry run, and lane-scoped commits. |

### Decision record (2026-12-15)

CD-1 to CD-6 were auto-decided to the recommended option during the review (no question tool on the host; owner standing instruction "confirm defaults") and confirmed by the owner ("update all issue to spec") on 2026-12-15. Every decision below is binding; alternatives remain recorded for traceability.

| Decision | Decision (confirmed default) | Alternative not chosen |
|---|---|---|
| CD-1 — reader-pin lock | Dedicated `meta_lock: RwLock<()>`: read-locked by `begin_read` across snapshot + pin; write-locked by `load_writable` after `rwlock` across `release_pending_pages()` and `RawTx::load` and dropped before the transaction is returned — the span bbolt `beginRWTx` holds `metalock` (`db.go:828-847`); lock order `rwlock → meta_lock → current_mapping → meta0/meta1 → freelist`, no other path takes it (scope refined by `plan.md` CD-1, `$speckit-tasks` 2026-12-16). | Reuse `current_mapping.write()` for the release; rejected because readers would then block on the commit fsync. |
| CD-2 — statistics source | Walk the real pages of every unmaterialized subtree like `Bucket.forEachPage`; keep live-node accounting only for nodes materialized in the transaction; writable-transaction staged statistics remain the documented deviation. | Keep the re-packing model and document the divergence; rejected because SC-015 claims statistics parity. |
| CD-3 — statistics counters | Count `split`, `rebalance`, and `rebalance_time_ns` like the reference; retire D6 and the "folded into spill" wording everywhere. | Keep the zero counters and correct only the wording. |
| CD-4 — evidence binding | Dirty-tree guard in the staleness test, `FUZZ_SEED` default (CI seed `20261208`) or refusal to write evidence, regeneration after the implementation commit. | Accept the HEAD stamp on a dirty tree. |
| CD-5 — mutation gate | Fail below ≥90 % named / ≥85 % overall; store `verify/evidence/mutation/last-run.json`. | Keep the summary-only job. |
| CD-6 — release engineering | Crate metadata, `include = ["src/**", "examples/**", "LICENSE", "README.md", "Cargo.toml"]`, `CHANGELOG.md`, `SECURITY.md`, passing `cargo package` dry run; Phase 38 landed as lane-scoped green commits before any pre-beta tag; the crate version stays `0.0.1` — no bump in Phase 39, `CHANGELOG.md` uses an `[Unreleased]` section (owner, 2026-12-16). | Land as one commit and publish without metadata. |

### Closure Gates

- [x] 1. CER-001 has two schedules that fail before the `meta_lock` and pass after: the child-process schedule `pending_release_waits_for_an_in_flight_reader_begin` (reader parked between snapshot and pin; `begin_writable()` must not complete inside the watchdog) and the Shuttle scenario `scenario_pending_release_cannot_pass_an_unpinned_snapshot` under the release `DST_ITERATIONS` budget; `docs/arch.md` §4/§5/§7a and the hidden-state inventory name the lock and its order (`tests/deterministic_simulation.rs`, `tests/hidden_state_inventory.rs`).
- [x] 2. CER-002/CER-003: `tests/interop.rs::bucket_stats_match_go_on_both_implementations_files` passes on the Go-written and Rust-written files, the ported `TestBucket_Stats` table passes, `freelist_inuse` matches the reference, and `parity-matrix.md` rows 40–46 are re-certified.
- [x] 3. CER-004: `tx_stats_count_rebalance_and_split_like_the_reference` passes and the D6 wording is retired in `spec.md`, `api-contract.md`, `arch.md`, and the rustdoc.
- [x] 4. CER-005/CER-006: the staleness test rejects a dirty tree, `last-run.json` records a seed per target, and the committed bundle names the implementation revision.
- [x] 5. CER-007/CER-013: the mutation job fails below budget, `verify/evidence/mutation/last-run.json` is pinned by the contract test, and the fuzz-target table, SC-024, and `fuzz/fuzz_targets/` agree (ten targets).
- [x] 6. CER-008: the 17 checklist items are re-certified with passing evidence and the citation checks pass.
- [x] 7. CER-009: `api-contract.md` §10 lists `DB.StrictMode`, `DB.String`, and `DB.GoString`.
- [x] 8. CER-010: `cargo package --allow-dirty` dry run passes with complete metadata and the restricted `include`; `CHANGELOG.md` and `SECURITY.md` exist.
- [x] 9. CER-011: Phase 38 and Phase 39 are landed as lane-scoped commits with the full gate green at each step.
- [x] 10. CER-012: nightly rustc reports no future incompatibility for `src/common/*` and the dead arena helpers are gone.

### Remediation status (2026-12-16 — closed in Phase 39)

**Closed in Phase 39.** `T338`–`T347` are implemented and marked `[x]` in `tasks.md`: reader snapshot/pin exclusion (`meta_lock` and deterministic park/Shuttle tests), reference-equivalent page-walk `Bucket::stats` and Go interop differential, `DB::stats().freelist_inuse` empty-set parity, counted `TxStats` split/rebalance/time, evidence dirty-tree and fuzz-seed guards, enforced mutation budget with schema and fuzz-target inventory contract, checklist re-certification, complete excluded-surface proof, package metadata/include/CHANGELOG/SECURITY, consolidated green commits, and Rust hygiene. `FUZZ_SEED=20261208 scripts/run-integrated-verification.sh` passed (Verus, formal pins, property, DST, Go/replay differentials, ten fuzz targets, TLA+, 29 Kani harnesses); the refreshed evidence bundle names implementation revision `b9e3746e1aa2364239305a70339e62d36b440208` and `validate-verification.py --strict --require-fuzz` passed.

## Public-Surface Compatibility Audit Findings (2026-12-17)

`$speckit-clarify`, `$plan-ceo-review`, and `$plan-eng-review` audited the
complete exported surface of the pinned oracle (bbolt v1.4.0, commit
`0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`) against the public `boltdb`
crate, `api-contract.md` §§1–10, `tests/api_surface.rs`, and the parity
matrix, with the owner question "is every bbolt database feature compatible
and repaired in the spec?". The audit enumerated every exported symbol of the
`bbolt` package (`db.go`, `tx.go`, `bucket.go`, `cursor.go`, `node.go`,
`errors.go`, `errors/errors.go`, `logger.go`, `compact.go`, `tx_check.go`):
**241 exported symbols** — package-level types/functions/constants/vars,
public fields, methods, interface methods, and error values — recorded in
`contracts/reference-symbols.md` (209 provided, 32 excluded). Every engine behavior was
traced to its implementation and, where a parity row mapped a Go test, the
mapped Rust test was read to confirm it exercises the same assertion class.
The engine remains a full port of FR-010; the findings below are gaps in the
compatibility boundary and its evidence, not in the storage engine.

### Release-blocking findings

None. No engine, format, transaction, or concurrency defect was found; all
behavior traced during the audit matches the reference.

### API, evidence, and boundary findings

| ID | Severity | Finding | Required behavior | Requirement | Task |
|---|---|---|---|---|---|
| PCA-001 | P2 | The reference `Open(path, mode os.FileMode, options)` lets the caller choose the creation mode of a new database file (the bbolt README uses `0600`); `DB::open`/`DB::open_with` have no mode parameter and create files with the process default (`0o666` masked by the umask, typically `0644`). `api-contract.md` records no decision for this parameter (AF-017 covers only `Tx.CopyFile`). | A creation-mode option is provided and applied only when a new file is created: `Options::mode(u32)` (Unix permission bits, umask-applied, ignored on non-Unix hosts), default `0o666` preserving today's behavior; existing files, read-only opens, and `Tx::copy_file` are unchanged. | FR-001, FR-020, FR-028 | T356 |
| PCA-002 | P2 | The excluded-surface ledger is incomplete: `Tx.WriteFlag` (public field used only by `WriteTo` to re-open the path), `Options.String`, `BucketStructure`, `DefaultFillPercent`, `DefaultLogger`/`Logger`, `Bucket.MoveBucket`, `Compact`, and the `Open` mode parameter are neither provided nor listed in `api-contract.md` §10; `tests/api_surface.rs` pins only twelve exclusion tokens. Provided adaptations (`DB.Begin(bool)` → `begin`/`begin_writable`, `TxStats.Get*/Inc*` → public fields, `Stats.Sub` → `difference`, `BucketStats.Add` → `add`, `FreelistArrayType/MapType` → enum variants, `DefaultOptions` → `Default`, `Open` → `open`/`open_with`) are not tabulated in §9. | Every exported `bbolt` package symbol appears in exactly one of: the §9 provided table (with its foundation form) or §10 (with an exclusion reason). A checked-in ledger `contracts/reference-symbols.md` generated from the pinned oracle by `scripts/build-reference-symbol-ledger.py` and a contract test (`tests/reference_surface.rs`) fail when a symbol is missing from both tables, when the ledger count differs from the pinned oracle, or when an exclusion token is absent from §10. | FR-010, FR-020, FR-028, FR-042 | T358 |
| PCA-003 | P1 | Parity row 4 (`TestBucket_Get_IncompatibleValue`: `Get` on a nested-bucket key returns nil) maps to `transaction.rs:create_bucket_over_record_is_rejected`, which never calls `get` on a nested bucket. No Rust test asserts the behavior for the materialized (writable) tree, the mapped (read-only) tree, inline or spilled children, or after reopen, although `RawTx::get` implements it (`src/tx.rs:657-690`). | A direct test asserts `Bucket::get` returns `None` for a nested-bucket key in a writable transaction (inline and spilled child), in a committed read transaction, and after reopen; the row is re-cited. | FR-009, FR-011, FR-042, FR-058 | T357 |
| PCA-004 | P1 | Parity row 251 (`TestTx_Commit_ErrTxNotWritable`) maps to `transaction.rs:view_rejects_writes`, which never calls `commit`. No Rust test asserts that a manual read-only `Tx::commit` returns `Error::TxNotWritable` and that the database stays usable afterwards, although `RawTx::commit` implements it (`src/tx.rs:1609-1613`). | A direct test asserts the error and the follow-up usability; the row is re-cited. | FR-005, FR-015, FR-042, FR-058 | T357 |
| PCA-005 | P3 | Six more parity rows cite tests that do not exercise the reference assertion class: rows 38/39 (`TestBucket_Put_KeyTooLarge`/`ValueTooLarge` → `bucket.rs:limits_match_reference`, which only compares constants), row 30 (`TestBucket_NextSequence_ReadOnly` → `view_rejects_writes`), row 84 (`TestCursor_Delete` → a test without the nested-bucket `ErrIncompatibleValue` assertion), row 121 (`TestDB_BeginRW_Closed` → a commit-handle test instead of the close test), row 194 (`TestTx_MoveBucket` → `move_bucket_between_namespaces` without the `BucketExists`/`BucketNotFound`/`IncompatibleValue` assertions). The correct tests exist but are not cited. | Each row cites the Rust test that asserts the reference error kind or state; FR-058 records the assertion-class rule so the generator and reviews reject constant-only or adjacent mappings. | FR-042, FR-058, SC-016 | T357 |
| PCA-006 | P3 | `tests/api_surface.rs` keeps its own exclusion token list in code; nothing ties it to `api-contract.md` §10 beyond a `contains` check, so a §10 edit can drift from the test list. | The reference-surface contract test derives its expectations from `contracts/reference-symbols.md` and asserts both directions (every ledger symbol is classified in §9/§10; every §10 token names a ledger symbol). | FR-028, FR-042 | T358 |
| PCA-007 | P1 | 62 exported reference symbols are not implemented by the Rust port: `Compact`, `Tx.Check` with `CheckOption`/`WithKVStringer`/`WithPageId`/`KVStringer`/`HexKVStringer` and `DB.StrictMode`/`ErrFreePagesNotLoaded`, `DB.Info`/`Info`, `Tx.Inspect`/`Bucket.Inspect`/`BucketStructure`, `Tx.Page`, `Bucket.Root`, `Bucket.FillPercent`/`DefaultFillPercent`, `Bucket.MoveBucket`, `Tx.Copy`, `DB.String`/`GoString`, `Tx.WriteFlag`, and pluggable logging (`Logger`, `DefaultLogger`, `Options.Logger`, `DB.Logger`). The owner asked which of them the port must implement. | The engine-adjacent, format-neutral set (30 symbols) is implemented in this foundation (Phase 42) with the reference semantics and tests ported from the Go corpus: `DB::info`, `Bucket::root`, `Bucket::fill_percent`/`set_fill_percent` (`f64`, clamp `[0.1, 1.0]` for splits only), `Bucket::move_bucket` (receiver form with the Go error precedence), `Tx::inspect`/`Bucket::inspect` → `BucketStructure`, `Tx::page` → `PageInfo` with `Error::FreePagesNotLoaded`, `Tx::check(CheckOptions)` → `Vec<CheckError>` with Go-equal messages, `DB::strict_mode`/`set_strict_mode` → `Error::CheckFailed` on commit, `DB` `Display`/`Debug`, deprecated `Tx::copy`, and `boltdb::compact(dst, src, tx_max_size)`. Pluggable logging, `Tx.WriteFlag`, and `OpenFile` remain excluded and are named as the follow-up spec `002-bolt-admin` candidate. FR-010, the API contract, the ledger, the parity matrix, and the feature map are amended accordingly. | FR-010, FR-015, FR-020, FR-034, FR-035 | T361–T370 |
`P41` is implemented by Phase 41 of `tasks.md` (`T356`–`T360`); the remediation
design is `plan.md` "Public-Surface Compatibility Repair and Reference Feature Architecture", decisions
`research.md` §25, contract `contracts/reference-symbols.md`, validation
`quickstart.md` scenarios 41–43.

### Required Normative Decisions

| Decision | Requirement refs | Decision needed |
|---|---|---|
| CD-7 — creation mode | FR-001, FR-020 | Whether the reference `Open` mode parameter is provided as `Options::mode` (and with which default), or recorded as an intentional omission. |
| CD-8 — surface ledger | FR-010, FR-028, FR-042 | Whether completeness of the provided/excluded surface is proven by a generated ledger plus a contract test, or left to review. |
| CD-9 — parity evidence | FR-042, FR-058 | Whether a mapped Rust artifact must exercise the reference assertion class (with the two missing behaviors tested), or existence of a cited test remains sufficient. |
| CD-10 — unimplemented reference surface | FR-010, FR-020, FR-035 | Whether the 62 unimplemented reference symbols are implemented now (which subset), or stay excluded. |
| CD-11 — principle conflicts | FR-015, FR-034 | Whether reference features that conflict with a foundation principle (StrictMode panic, Logger trait, channel-based Check) keep the Go form or the principle wins with a recorded deviation. |

### Decision record (2026-12-17)

CD-7 to CD-11 were auto-decided to the recommended default (interactive
questioning unavailable; owner standing instruction "confirm defaults") and
are binding until the owner overrides them.

| Decision | Decision (default applied) | Alternative not chosen |
|---|---|---|
| CD-7 — creation mode | Provide `Options::mode(u32)`; apply only when creating a new file; default `0o666` (umask-applied) preserves existing behavior; non-Unix hosts ignore it; `copy_file` keeps preserving the source mode. | Record the omission in §10 like `OpenFile`. |
| CD-8 — surface ledger | Checked-in `contracts/reference-symbols.md` generated from the pinned oracle, bidirectional contract test in `tests/reference_surface.rs`, regeneration script in `scripts/`, §9/§10 rewritten from the ledger. | Keep the hand-maintained §10 list. |
| CD-9 — parity evidence | FR-058 gains the assertion-class rule; add the two missing behavior tests; re-cite the eight imprecise rows; the conversion ledger records the rule. | Keep existence-of-a-cited-test as sufficient. |
| CD-10 — unimplemented reference surface | Implement the engine-adjacent 30-symbol set in Phase 42 (T361–T370); CD-10 supersedes the 2026-12-11 D2 omission of `Bucket::move_bucket` and narrows D1's exclusion set to pluggable logging, `Tx.WriteFlag`, `OpenFile`, CLI, surgery, and repair. Pluggable logging and `WriteFlag` are the follow-up spec `002-bolt-admin` candidate. (Superseded 2026-12-18 by CD-12: that part moved in scope as Phase 43, FR-067.) | Keep all 62 excluded (Phase 41 only), or implement all 62 including a public `Logger` trait now. |
| CD-11 — principle conflicts | The foundation principle wins with a recorded deviation: `StrictMode` → `Error::CheckFailed` + rollback; `Info::mapped_bytes`; `KVStringer` as function pointers; `Tx::check` → `Vec<CheckError>`; `fill_percent` as `f64`. | Keep the Go form (panic, trait, channel) for literal parity. |
| CD-12 — remaining non-engine reference surface | FR-010, FR-034, FR-065 | Owner instruction 2026-12-18: "bbolt all feature had implemented by boltdb-rs rust ports v1.4.0 all and not in database engine feature, need for database feature" — the 32 symbols CD-10 left out (pluggable logging `Logger`/`DefaultLogger`/`Options.Logger`/`DB.Logger`, `Tx.WriteFlag`, `Options.OpenFile`) are implemented in this foundation as Phase 43 (T371–T377) because they are needed by database users (observability of engine failures, page-cache-friendly `write_to`, hermetic file opening). CD-12 supersedes CD-10's exclusion of these symbols: nothing is deferred to another spec — all 32 are in scope of `001-bolt-foundation` and implemented by Phase 43; surgery, repair, and CLI stay excluded. | Keep them out of scope (CD-10 Option A) and claim 209/241 provided. |
| CD-13 — FR-034 exception and deviations | FR-034, FR-015 | The owner's full-surface directive wins with a recorded, narrow exception: `Logger` (a public trait, `Send + Sync`) and `OpenFileHook` (`Arc<dyn Fn(&Path, i32, u32) -> io::Result<File> + Send + Sync>`) are the only public `dyn` surfaces, because Go models exactly these two extension points as an interface and a func value; every other export stays a concrete struct with inherent methods. Deviations recorded in `api-contract.md` §9: `DefaultLogger` timestamps are UTC (no local-time source without a new dependency); `DefaultLogger::fatal`/`fatalf` exit with status 1 and `panic`/`panicf` panic with the message (Go parity, user-invoked only, never on engine paths; the sole public-API exception in Constitution VI v1.3.0, with rustdoc and the single panic-allowlist entry); munmap failure is unobservable through `memmap2`'s infallible drop; the single `log::debug!` facade call is replaced by the per-database logger so one channel owns engine diagnostics, and the existing `log` dependency becomes the Rust-native default channel (CD-14, Session 2026-12-18d). | Keep FR-034 absolute and leave the 32 symbols excluded (rejected by the owner instruction). |
| CD-14 — Rust-native diagnostics channel | FR-067b, FR-067c | Owner instruction 2026-12-18d ("ports rust log, not like go"): one dispatch rule in `src/logger.rs` — installed logger receives the Go-equal lines and the facade stays silent; unset logger emits the same text to the `log` facade (`target: "boltdb"`, Debug/Info/Warn/Error), silent until the application installs a backend (`env_logger`, `tracing` via `tracing-log`, `log4rs`). No backend dependency, no adapter type (the Session 2026-12-18c `LogCrateLogger` is dropped); native `tracing` spans are a documented non-goal of this spec (not a compatibility item, not deferred to another spec). | Keep the Go-shaped logger-only channel plus an opt-in adapter (Session 2026-12-18c), or add `tracing`/`env_logger` as crate dependencies. |
| CD-15 — parity matrix completion | FR-010, FR-015, FR-058 | Owner instruction 2026-12-18f: every one of the 282 reference entry points maps to a Rust port (nothing stays `Excluded`): the `cmd/bbolt` commands as `examples/bbolt.rs` + `tests/cli_parity.rs` (oracle-compared output), `internal/surgeon` as the opt-in `surgery` feature + `tests/surgery.rs`, failpoints as `tests/failpoint.rs` through the debug fault hooks, dmflakey/robustness as `tests/powerfailure.rs` through `open_file` fault injection, internal helpers as unit tests; proven by `tests/parity_contract.rs`. The crate remains a library (no shipped CLI); raw page access exists only under `surgery`. | Keep the 44 rows `Excluded` by FR-010 (rejected by the owner instruction), or ship a CLI product (rejected: library-only product). |

### Closure Gates

- [x] 1. PCA-001: `tests/options.rs` proves `Options::mode(0o600)` creates a new file with mode `0o600` (umask permitting), the default keeps today's mode, an existing file keeps its mode, a read-only open never creates a file, and `copy_file` still preserves the source mode; `api-contract.md` §3 lists the builder.
- [x] 2. PCA-002/PCA-006: `contracts/reference-symbols.md` enumerates every exported `bbolt` package symbol at the pinned revision; `tests/reference_surface.rs` passes both directions and fails on a removed or added symbol; `api-contract.md` §9/§10 are generated from the ledger.
- [x] 3. PCA-003: `transaction.rs:bucket_get_returns_none_for_nested_bucket_key` passes for inline and spilled children, writable and committed-read transactions, and after reopen; parity row 4 cites it.
- [x] 4. PCA-004: `transaction.rs:read_only_commit_returns_tx_not_writable` passes; parity row 251 cites it.
- [x] 5. PCA-005: rows 30, 38, 39, 84, 121, and 194 cite tests that assert the reference error kind; `scripts/build-conversion-ledger.py` and `verify/evidence/conversion-ledger.json` are regenerated; FR-058 carries the assertion-class rule.
- [x] 6. Documentation and evidence: `contracts/engine-feature-map.md` gains the `Open` mode row and the ledger row; `verify/evidence/requirements-traceability.json` carries FR-064/FR-065/SC-034/SC-035, and `docs/verification.md` carries the reference-ledger and documentation-coverage gates; `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, and rustdoc `-D warnings` pass.
- [x] 7. PCA-007 (Phase 42): the ten features of FR-066 are public with Go-port tests; the Go oracle passes `check`/`stats` on every Rust-produced file including compacted and fill-percent variants; the ledger classifies 209 provided / 32 excluded; parity rows 45, 110, 134, 191, 192, 245, 246, and 248 are in scope with passing evidence; `SC-015`/`SC-016` counts are updated; the full gate passes.
- [x] 8. FR-067 (Phase 43): the 32 formerly excluded symbols are `Provided` (ledger 241 provided / 0 excluded, `--check` byte-identical); a default open emits nothing (no stderr; no facade record unless the application installed a backend) and, with a capturing `log` backend installed, the engine's Open/Begin/Commit lines arrive at target `boltdb`; the recording logger's lines for the standard Open/Begin/CreateBucket/Put/Delete/Commit script and the two Open failure sites are Go-equal against the oracle `log` mode; `write_flag` 0 is byte-identical to today's `write_to` and a non-zero flag re-opens the path through `open_file` with `O_RDONLY | flag`; the `open_file` hook receives `O_RDWR | O_CREAT` / `O_RDONLY` with the creation mode; `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, rustdoc `-D warnings`, the allowlists, the performance budget (put path with the discard logger), and `cargo machete` pass.
- [x] 9. FR-068 (Phase 44): `tests/parity_contract.rs` passes with 282 rows mapped / 0 excluded and every mapping citing an existing Rust artifact; `tests/cli_parity.rs` output equals the Go CLI on the shared fixtures; `tests/surgery.rs` passes under `--features surgery` and every produced file passes the Go `check`; `tests/failpoint.rs` and `tests/powerfailure.rs` pass with the reference outcomes; `scripts/build-conversion-ledger.py` regenerates with 282 mapped rows; the full gate passes with and without the `surgery` feature.
- [X] 10. EVR-001/EVR-002 (Phase 50): see "Pre-Landing Evidence Review Findings (2026-12-22)" — two-commit evidence landing, dirty-tree Kani marker refusal, regenerated bundle at the implementation revision, full gate.

### Remediation status (2026-12-17 — closed)

**Closed.** Phase 41 (`T356`–`T360`) implemented CD-7–CD-9 and closed gates
1–6; Phase 42 (`T361`–`T370`) implemented CD-10/CD-11 and closed gate 7.

### Remediation status (2026-12-18 — closed)

**Closed.** Phase 43 (`T371`–`T377`) and Phase 44 (`T378`–`T384`) are implemented,
tested, and closed, with gates 8–9 ticked. The 32 library symbols are provided
(ledger 241 provided / 0 excluded), the parity matrix is 282 mapped / 0 excluded, the
reference CLI/surgery/failpoint/power-loss tests pass, and the evidence bundle is bound
to the committed implementation revision with a PASS verdict. The CER-005 freshness guard
passes on the committed tree, and the closure gates pass for both the default and
`--features surgery` configurations.

### Cross-Artifact Review Findings (2026-12-18 — remediated)

A read-only cross-artifact review of `spec.md`, `plan.md`, `tasks.md`, and their normative companions found the following issues. They are recorded here so the specification remains the single source of truth for the remediation.

| ID | Severity | Finding | Resolution |
|---|---|---|---|
| I5 | CRITICAL | `DB` `Debug`/`GoString` mapping claimed `DB<"<path>">` matched Go `DB.GoString()`; the pinned oracle returns `bolt.DB{path:"<path>"}`. | FR-066b, `api-contract.md` §3/§9, `contracts/reference-symbols.md`, and the ledger generator now record `Debug` as a Rust-specific adaptation mirroring `Display`, while `Display` matches reference `DB.String()`. |
| I6 | MEDIUM | `contracts/btree-engine.md` still described per-bucket fill percent as future work and `Bucket.FillPercent` as excluded. | Updated the mechanics constants to the provided `Bucket::fill_percent`/`set_fill_percent` surface and per-bucket thresholds. |
| I7 | MEDIUM | `quickstart.md` scenario 44 ran `cargo nextest run --test interop -E 'test(=fill_percent)'`, which matches no test. | Removed the invalid command; the Go-twin coverage runs in `tests/transaction.rs`. |
| I8 | MEDIUM | A blank line in `spec.md` detached the PCA-007 row from the audit-findings table. | Removed the blank line so PCA-007 is part of the table. |
| I9 | MEDIUM | `quickstart.md` scenario 37 still expected `DB.StrictMode`, `DB.String`, and `DB.GoString` in the excluded §10 surface. | Updated the expectation to the post-Phase-42 provided §9 surface. |
| I10 | LOW | Gate 6 claimed `docs/verification.md` carries FR-064/FR-065/SC-034/SC-035; that file contains no requirement IDs. | Gate 6 now distinguishes the traceability JSON IDs from the `docs/verification.md` gate rows. |
| I11 | LOW | FR-066 and SC-036 evidence lists cited `tests/interop.rs`, which contains no FR-066 tests. | Removed `tests/interop.rs` from those evidence lists; Go-oracle evidence remains in `tests/transaction.rs`. |
| I12 | LOW | `contracts/main-scope-gap-analysis.md` still used pre-Phase-42 counts and future tense. | Updated to 238 in-scope / 44 excluded after Phase 42. |
| I13 | LOW | `research.md` §25 heading named PCA-001–PCA-006 while §25.1 covers PCA-007. | Extended the heading to PCA-001–PCA-007. |
| I14 | LOW | The plan GSTACK table kept DX Review open while the verdict omitted it. | Marked DX Review as follow-up outside Phase 41/42 scope and noted it in the verdict. |
| I15 | LOW | Historical plan sections retained stale present-tense claims (`COVERAGE: 0/12`, `[GAP]` markers, gitignore/CHANGELOG status). | Marked the affected sections as historical snapshots and corrected the stale tense/claims. |
| I16 | LOW | `verify/evidence/requirements-traceability.json` had a stale `generated` date and `scope`. | Updated `generated` to 2026-12-18 and widened `scope` to include Phase 40–42 rows. |
| I17 | INFO | `docs/getting-started.md` used `DB<"path">` while the standard wording is `DB<"<path>">`. | Harmonized the wording. |

**Status:** all findings above were remediated on 2026-12-18; no engine, file-format, transaction, or public API behavior changed.

### Concurrency Safety Review Findings (2026-12-20)

A read-only review of the implemented concurrency model (locking architecture, Send/Sync guarantees, file locking, mmap snapshot lifecycle, and test coverage) against FR-006/FR-007/FR-032/FR-040, US4, and the Go bbolt v1.4.0 concurrency contract. The implementation is sound — concurrent readers, serialized writers, immutable mapping snapshots, zero `unsafe impl Send/Sync`, documented lock ordering (`writer → trees → node_arena → meta → {freelist, dataref, file, stats}`), and cross-process file locking all hold. The findings below are test-coverage and documentation gaps, not engine defects.

| ID | Severity | Finding | Resolution |
|---|---|---|---|
| CRF-001 | MEDIUM | No test proves a writer open is rejected while read-only handles hold shared file locks. `tests/options.rs:307` (`pre_load_freelist_gauges`) co-opens two read-only DBs sequentially on one thread; no test exercises concurrent read-only opens plus a writer open asserting `Error::Timeout` or lock conflict. | Phase 45 T385: add concurrent shared-lock test in `tests/concurrency.rs`. |
| CRF-002 | MEDIUM | No multi-thread cursor traversal test on separate read transactions. `shared_read_handles_allocate_without_race` covers `get`/`for_each` on a shared Tx; concurrent `cursor()` iteration across threads with a growing dataset is untested. | Phase 45 T386: add multi-thread cursor iteration test in `tests/concurrency.rs`. |
| CRF-003 | MEDIUM | No concurrent close-race test. Close vs a blocked `begin_writable` is tested, but close racing in-flight `view`/`update`/`batch` from other threads, or close racing close from multiple clones, is untested. | Phase 45 T387: add close-race tests in `tests/concurrency.rs`. |
| CRF-004 | LOW | Batch concurrency tests cover batch-vs-batch only. No test mixes concurrent `batch()` callers with concurrent `update()`/`view()` callers. | Phase 45 T388: add batch + update/view mixing test in `tests/batch.rs`. |
| CRF-005 | LOW | Concurrent tests only exercise successful commits. No multi-thread test of a failed or rolled-back writer racing readers (single-threaded failed-commit snapshot test exists in `tests/zero_copy_read.rs:70`). | Phase 45 T388: add failed-writer + concurrent readers test in `tests/concurrency.rs`. |
| CRF-006 | INFO | `RawDB.rwlock` is a plain `parking_lot::Mutex<()>`, not `RwLock` (unlike Go bbolt's `DB.rwlock RWMutex`); readers never take a DB-wide read lock. Coordination is via `meta_lock` RwLock + per-Tx mapping snapshots + freelist reader pins. This is a documented structural divergence that preserves bbolt guarantees. | No engine change; record in `docs/arch.md` lock-order section (T389). |
| CRF-007 | INFO | `MappingSnapshot::slice_tx` uses `transmute` for lifetime branding (`&[u8]` → `&'tx [u8]`); bounded-checked, SAFETY-commented, and allowlisted under FR-045. `Tx` arena branding in `src/tx.rs:243` likewise. No `unsafe impl Send/Sync` exists anywhere in `src/`. | No action; audit trail already exists via `scripts/check-allowlist.sh`. |
| CRF-008 | INFO | Source `#[cfg(test)]` unit tests contain zero thread-based tests; all true concurrency testing lives in `tests/` integration crate. Acceptable per Constitution V (integration coverage is the correct venue). | No action; boundary recorded in T389. |
| CRF-009 | INFO | `tests/go/main.go` is a demo program with no Go concurrency tests; `tests/go/interop/` has no goroutines or sync usage. bbolt's `TestDB_Concurrent*` etc. are not mirrored as Go oracle tests — Rust's own concurrency suite substitutes. | Record the reference-coverage boundary in `parity-matrix.md` header note (T389). |

**Status:** all findings above were remediated in Phase 45 (T385–T390) on 2026-12-20; no engine, file-format, transaction, or public API behavior changed. No CRITICAL findings; the concurrency model is sound for the published `v0.0.1` contract.

### Engineering Review Findings (2026-12-20)

A read-only engineering review of the branch diff `master...HEAD` at `bc92f3e` (40 files: Phase 45 concurrency tests and spec records, the Makefile/justfile developer facade and script hardening, `scripts/release.sh` release automation, refreshed verification evidence) found four issues and two factual corrections. The fixes stay in `scripts/verify.sh`, `tests/`, `scripts/release.sh`, and documentation, with one engine change in `src/db.rs` and `src/tx.rs` that the new in-flight close-race test exposed (ERF-025); no public API, file-format, or transaction semantics change. `Dn` denotes decision Dn of the review; the review report is kept outside this repository, so this section is the durable record.

| ID | Severity | Finding | Resolution |
|---|---|---|---|
| ERF-024 | LOW | `scripts/verify.sh` dispatches on `"${1:-}"` only (lines 287–295), so arguments after the subcommand are silently ignored: `scripts/verify.sh verus --help` runs `run_verus` instead of printing help, and `scripts/verify.sh kani extra` drops `extra`, violating the `scripts/README.md` convention that unknown arguments are rejected. | Phase 46 T391: accept `-h`/`--help` only as the sole argument; reject any trailing argument after a subcommand with exit 2 and no formal run. |
| ERF-025 | CRITICAL | `close_racing_in_flight_view_and_update` (`tests/concurrency.rs:648–702`) holds manual `begin()`/`begin_writable()` transactions and spawns only a closer; it never races `close()` against threads looping `view()`, `update()`, and `batch()`, which CRF-003 and T387 require. The engine has a check-then-act window: `DB::view`/`DB::update` check open before `tx::view`/`tx::update`, `RawTx::load` registers the freelist pin in `begin_read` before `tx_opened`, and `DB::close` flips `opened` and drains `tx_active`, so a racing helper can return `InvalidMapping` or leave a pin registered. | Phase 46 T392: added the in-flight close-race test; it exposed `Error::InvalidMapping` on a racing `view`. `RawDB::begin_read`/`begin_mapping_meta` now return `DatabaseNotOpen` when close cleared the mapping, and `RawTx::load` releases the freelist pin when `tx_opened` fails closed. |
| ERF-026 | CRITICAL | `scripts/release.sh` (343 lines) has no automated coverage: no test in `tests/` references the script, so semver bump math, the in-place CHANGELOG roll, version-reference replacement, evidence rebinding, preflight exit codes, and release-notes extraction are guarded only by a manual sandbox run. | Phase 46 T393: add offline release contract tests (temp git copy, stubbed `cargo`/`gh`/push, dummy token) covering help and usage exits, dry-run bump math, and a stubbed `--bump patch` run through tag and notes. |
| ERF-027 | MEDIUM | `scripts/release.sh` fails open on the remote-tag preflight (`git ls-remote ... 2>/dev/null \|\| true`, line 160) and pushes branch and tag before `cargo publish --locked` and `gh release create` with no resume path; a mid-release failure leaves a public tag while re-running is blocked by the version/tag preflight, and an unreachable origin is discovered only after local commits and a tag exist. | Phase 46 T394: make `git ls-remote` failure exit 1 before any write, add a `--finish` resume mode for the push, publish, and GitHub stages, and document recovery in the script help and `scripts/README.md`. |
| ERF-028 | LOW | `docs/specs/001-bolt-foundation/tasks.md` T377 still records `scripts/build-reference-symbol-ledger.py --check --oracle <bbolt>`, but the script accepts only `--bbolt-dir`. | Phase 46 T395: update the historical command to `--bbolt-dir` (the T358 entry marked SUPERSEDED may remain history). |
| ERF-029 | LOW | `docs/specs/001-bolt-foundation/plan.md` says the Phase 45 remediation "adds five integration tests" while the diff adds six (five in `tests/concurrency.rs`, one in `tests/batch.rs`; `tasks.md` T390 says six). | Phase 46 T395: correct the count to six. |

**Status:** all findings above were remediated in Phase 46 (T391–T396) on 2026-12-20. T391 rejects trailing `verify.sh` arguments; T392 adds the in-flight close-race test and the begin/close fail-closed engine change (ERF-025); T393 adds offline release contract tests; T394 makes the remote-tag preflight fail closed and adds `--finish` resume mode; T395 corrects the two stale facts; T396 refreshes the verification evidence. No public API, file-format, or transaction-semantics change.

## Convergence Findings (2026-12-20)

A `$speckit-converge` audit compared the current codebase with this specification, `plan.md`, `tasks.md`, and `.specify/memory/constitution.md` after Phase 46. It checked FR-001–FR-068, SC-001–SC-038, US1–US4 acceptance scenarios and edge cases, the CD/ERF/CER/PCA/CRF decisions and closure gates, and Constitution I–VII. No public API, file-format, transaction-semantics, or engine-correctness defect was found and no finding is CRITICAL; the gaps are requirement-enforcement, test/evidence, CI-gate, and artifact/document synchronization. Findings are numbered CF-09–CF-43 (continuing the 2026-12-11 CF-01–CF-08 series) and tracked in `tasks.md` Phase 47 (T397–T431).

| ID | Severity | Gap | Finding | Required action | Refs | Task |
|---|---|---|---|---|---|---|
| CF-09 | HIGH | partial | `PageFlags` bits (`src/common/page.rs:55–59`), duplicate `META_PAGE_FLAG` (`src/surgery.rs:21`), reserved-page literals `<= 1`/`< 2` (`src/common/page.rs:612,623`; `src/db.rs:866`; `src/check.rs:122`), mmap/page-size literals (`src/db.rs:336,389–396`), and surgery literals remain outside `src/common/types.rs`; no checksum-valid root/freelist 0/1 rejection tests. | Single-source and name the constants in `src/common/types.rs`; add reserved-id recovery tests. | FR-002 | T397 |
| CF-10 | HIGH | partial | Library lints and `scripts/check-panic-allowlist.sh` do not cover unchecked indexing/slicing; `src/node.rs:1219` still slices without a fallible API. | Deny indexing lint, extend panic inventory/contract, replace the unchecked slice, audit remaining production indexing. | FR-015 | T398 |
| CF-11 | HIGH | partial | `tests/btree_engine.rs:98–130` asserts only `depth >= 3`; no branch-page fanout bound or >=10,000-key multi-level shape assertion. | Add a mechanic-level fanout/depth test inspecting branch pages. | FR-026 | T399 |
| CF-12 | HIGH | contradicts | `RawTx::load_root_headers` walks/materializes every top-level bucket and copies inline payloads at begin (`src/tx.rs:427–428,490–534`); `Cursor::mapped_root` copies inline bytes via `alloc_bytes` (`src/cursor.rs:475–480`), contradicting lazy O(touched) and default zero-copy; `docs/arch.md:256` claims touched-only materialization. | Make begin lazy, borrow inline mapping slices, add allocation/node-count tests, correct the arch claim. | FR-033 | T400 |
| CF-13 | HIGH | partial | `scripts/run-performance-profile.sh` and `verify/evidence/performance/last-run.json` record only probe names; no real allocation counts, commit-path allocation probe, or lock-hold timings exist. | Record actual allocation counts and lock-hold timings for read/scan/commit and pin the evidence. | FR-044 | T401 |
| CF-14 | HIGH | partial | No fuzz target/ops cover sequences; several targets check only partial/final state; only `meta_semantic_constraints` is structure-aware; `fuzz/corpus` is gitignored/empty. | Add sequence coverage, per-operation structural invariants, structure-aware mutators per on-disk structure, and a persistent seed corpus. | FR-052 | T402 |
| CF-15 | HIGH | missing | No `fuzz/regressions` directory or minimization-to-Rust-regression workflow; `scripts/run-fuzz.sh` only replays that directory if present. | Add counterexample minimization and deterministic regression persistence. | FR-052 | T403 |
| CF-16 | HIGH | partial | `scripts/validate-verification.py:385–417` lacks freshness/budget/instrumentation checks and permits empty seeds; schema requires only 8 targets; the release gate neither depends on nor uploads fuzz evidence; the weekly run reuses one seed and loses the corpus. | Require all 10 targets, non-empty seeds, instrumentation/freshness/budget; wire release gate/artifact and weekly extended seeds. | FR-053 | T404 |
| CF-17 | HIGH | partial | `tests/deterministic_simulation.rs` uses unseeded `check_random`/`check_pct`; 4096 schedules split over 6 scenarios x 2 schedulers (about 682 per scenario); DST has no cursor/bucket/teardown interleavings. | Pin Shuttle seeds, restore thousands of schedules per scenario on PRs, add cursor/bucket/teardown interleavings. | FR-055 | T405 |
| CF-18 | HIGH | partial | `scripts/make-verification-datasets.py:172–232` emits 272 placeholder `reference-case` datasets instead of mined operation sequences, fixtures, expected states/errors, and invariants. | Mine the represented datasets from the pinned Go corpus and validate field completeness. | FR-056 | T406 |
| CF-19 | HIGH | partial | `scripts/build-conversion-ledger.py` hardcodes `"formal": None`; the ledger schema/validator/test has no assertion-class field or check. | Link formal/property/model evidence where applicable and enforce the assertion-class rule in schema/validator/tests. | FR-058 | T407 |
| CF-20 | HIGH | contradicts | `scripts/run-verification.sh` exits before building a report on test/Go failure; `build-verification-report.py` hardcodes Go PASS, refuses on nextest failure, and compares the dataset hash to itself instead of real Go/Rust outputs. | Preserve failure evidence, parse real Go/Rust results/logs, compare actual outputs, and retain reproduction inputs. | FR-059 | T408 |
| CF-21 | HIGH | partial | `scripts/verify.sh` returns success when `BOLTDB_KANI_ALLOW_SKIP=1`; the integrated/release runner has no guard or skip-free evidence marker. | Make integrated/release Kani invocation fail closed while keeping local-only skip semantics. | FR-062 | T409 |
| CF-22 | HIGH | partial | `scripts/check-doc-comments.sh:921–948` derives exports only from bare `pub use`, so it does not audit `pub mod surgery`/`xray` functions or re-exported `open_flags` constants; `documentation-coverage.md` narrows FR-063. | Extend export discovery and fixture tests; align the coverage contract. | FR-063, SC-033 | T410 |
| CF-23 | HIGH | partial | Reference log sites are missing or mismatched (including `starting readwrite transaction failed`, `getting map size failed`, `both meta pages are invalid`, `munlock failed`, `allocating failed`, tx page-write `writeAt failed, offset: %d: %w`, init `writeAt failed`/`fdatasync`, and the actual-open mapping wrapper); catalog evidence is over-claimed. | Add/align the missing diagnostics and add recording-logger assertions for every claimed catalog row. | FR-067c | T411 |
| CF-24 | HIGH | partial | `tests/cli_parity.rs` silently skips without `BBOLT_ROOT`, no CI/release gate sets it, nine surgery CLI tests map to library tests instead of CLI comparisons, and `version` prints `Go Version: rustc` without a recorded deviation. | Run CLI parity against the pinned oracle in gated CI, port the surgery CLI comparisons, and record the version deviation. | FR-068a | T412 |
| CF-25 | HIGH | contradicts | `tests/common/powerfailure.rs` has no short-write schedule and its `Options::open_file` hook ignores `schedule`; faults come from env-gated child hooks; `basic_reopens_after_faults` applies a schedule that never takes effect. | Add short-write and schedule-driven in-hook fault injection; fix the vacuous test. | FR-068d | T413 |
| CF-26 | HIGH | missing | `verify/evidence/mutation/last-run.json` is absent; `tests/verification_contract.rs` never checks its existence/schema; `validate-verification.py` has no mutation schema although docs/spec claim tracked validated evidence. | Generate/commit schema-validated mutation baseline evidence and pin its validation (or correct the CD-5 claim). | CD-5, T342 | T414 |
| CF-27 | MEDIUM | partial | CI, release gates, Makefile/justfile, and `docs/verification.md` run Clippy/rustdoc/doctests on default features only; only non-Windows nextest exercises `--features surgery`, contradicting T384/closure gate 9 and `docs/arch.md:137`. | Gate Clippy/rustdoc/doctest with surgery (or all features) and align docs. | T384, SC-033 | T415 |
| CF-28 | MEDIUM | contradicts | FR-031, its clarification, and `contracts/btree-engine.md:58` still require `dereference`/`free`, removed by T347; the code implements `release`/`merge_into`/`remove_node`/`collapse_root`. | Reconcile spec and contract with the implemented arena API (or restore the named operation). | FR-031 | T416 |
| CF-29 | MEDIUM | contradicts | `DefaultLogger::with_writer(Box<dyn Write + Send>)` (`src/logger.rs:130`, `api-contract.md:465`) is a third public `dyn` surface, contrary to FR-034's “only `Logger`/`OpenFileHook`” exception. | Use a generic sink or explicitly amend the FR-034 exception/API contract. | FR-034 | T417 |
| CF-30 | MEDIUM | partial | `Tx::copy_file` detects same-file only by path/canonicalize (`src/tx.rs:2504–2510`); hard links to the source are not rejected and are untested. | Reject same-file destinations by file identity (Unix dev/ino, Windows identity) and add hard-link tests. | FR-036 | T418 |
| CF-31 | MEDIUM | contradicts | `hidden-state-inventory.md` cites nonexistent `TxState`, inverts `spilled`/dirty semantics, and claims tx close clears cursor stacks; `data-model.md:248` repeats that claim; `research.md` §8/§13 has stale logging/open-hook statements; the inventory test whitelists `TxState`. | Correct the lifecycle docs/inventory and make the validator reject nonexistent owners and stale claims. | FR-039, FR-047 | T419 |
| CF-32 | MEDIUM | partial | `data-model.md:224` claims release tests detect mapping leaks, but no test asserts old snapshot storage drops; `RawTx::close` never clears `mapping_snapshot`, so stale handles retain the old `Arc<Mmap>`. | Decide/document close semantics and add executable snapshot-release evidence. | FR-043 | T420 |
| CF-33 | MEDIUM | partial | `docs/unsafe.md:9–12` cites stale lines, missing functions, and nonexistent `RawDB::remap`; contract pins those strings; required alignment/truncation-remap invariants are missing; the allowlist regex misses `bytemuck::try_pod_read_unaligned` and binds sites too broadly. | Correct sites and invariants, resolve pins against real sites, and tighten the allowlist regex/binding. | FR-045 | T421 |
| CF-34 | MEDIUM | contradicts | `verify/README.md` names removed `Bolt.tla`/`Bolt.cfg` and omits three Verus modules; `contracts/industrial-verification.md:172–176` says TLA skips when Java/jar is absent, contradicting the fail-closed gate and coupled models. | Update both documents to `BoltCommon`/`BoltCommit`/`BoltBtree`, the full module list, and fail-closed behavior. | FR-048, FR-049, FR-062 | T422 |
| CF-35 | MEDIUM | contradicts | `verify/specs/outcomes.json:222` maps ERF-004 to `removed_node_pages_are_returned_once`, which does not exist in `tests/`. | Replace with an existing regression or add the test; validate all regression citations. | FR-049 | T423 |
| CF-36 | MEDIUM | partial | `formal-coverage-ledger.json` has stale `proof_count` 92 (62 `proof fn` declarations exist), all `kani_harness` null, prose `dynamic_tests` for cat3/cat4, and no `sampled_properties`/`fuzz_seed_scope` records; the contract test checks only non-empty/paths. | Derive/check proof count, use resolvable test symbols, record Kani linkage and sampled/fuzz scope. | FR-050, FR-051 | T424 |
| CF-37 | MEDIUM | partial | Provenance is recorded on 299 conversion-ledger rows only; formal-coverage, Kani, and fuzz artifacts have no provenance records or schema/validation. | Add provenance for formal/Kani/fuzz validation artifacts or pin the documented scope. | FR-060 | T425 |
| CF-38 | MEDIUM | partial | `Tx::check` scans freelist ids locally (`src/tx.rs:1503–1526`) without installing the freelist on `RawDB`; after check on a read-only no-preload DB, `Tx::page` still returns `FreePagesNotLoaded` and `DB::stats` cannot see it, unlike Go `loadFreelist`. | Install the lazily loaded freelist like Go and add a post-check page/stats regression. | FR-066f | T426 |
| CF-39 | MEDIUM | partial | The SC-027 forbidden-import scan in `tests/examples_contract.rs:206–236` covers three docs files and non-recursive top-level test/example/bench files, missing `docs/src`, migration/verification docs, nested helpers, and source rustdoc. | Broaden the audit roots and add synthetic fixture tests. | SC-027 | T427 |
| CF-40 | MEDIUM | partial | `docs/verification.md` omits the FR-045 unsafe allowlist, examples, and machete gates, and says `tests/reference_surface.rs` “compile-fails excluded receivers” although no exclusions remain. | Add missing gates with invariant ownership and correct the stale wording. | FR-022, FR-045 | T428 |
| CF-41 | LOW | contradicts | `README.md:217` calls Kani harnesses optional; `TODO.md` says eight fuzz targets and only `page_format` Kani; `docs/project-layout.md:18` omits `examples/bbolt.rs`. | Update the public docs to the 29-harness/10-target inventory and include the CLI example. | FR-068, SC-032 | T429 |
| CF-42 | LOW | partial | `Makefile` supports `VERSION` and `BUMP`, while `justfile:153–154` only accepts a positional version, so `make release BUMP=patch` has no `just` equivalent despite facade-parity claims. | Align the release recipes or record the accepted divergence. | plan: DX facade | T430 |
| CF-43 | LOW | partial | `tasks.md` T387 describes workers looping `view()`/`update()`, but the named test uses manual transactions; T392 supplies the actual racing test. | Annotate/rename T387 and the Phase 45 plan text to remove the duplicate coverage claim. | FR-039, CRF-003 | T431 |

**Summary metrics:** requirements/acceptance checked: FR-001–FR-068, SC-001–SC-038, US1–US4 scenarios and edge cases, CD/ERF/CER/PCA/CRF decisions and closure gates, Constitution I–VII; findings by gap type: missing 2, partial 24, contradicts 9, unrequested 0; by severity: CRITICAL 0, HIGH 18, MEDIUM 14, LOW 3.

**Status (2026-12-20):** remediated in Phase 47 (T397–T431). Tests, contract pins, evidence schemas, diagnostics, and documentation now cover CF-09–CF-43; no public API, file-format, or transaction-semantics change was required.

## Review Findings (2026-12-20 — Phase 48 convergence and pre-landing review)

The Phase 48 `$speckit-converge` audit (CF-44–CF-49) was remediated by T432–T437 on 2026-12-20: the skip-free Kani gate evidence marker is generated by the canonical integrated gate, enforced by `scripts/validate-verification.py --strict --require-fuzz`, recorded after the Kani stage, uploaded by the release gate, and pinned by the verification/evidence contract tests; the DX review ledger, corpus-tracking, logging-surface, `ffs`-ownership, and traceability-appendix records were corrected. A follow-up `/speckit-analyze` cross-artifact audit and native `/review` pre-landing pass over the same working tree found 0 critical defects, 126/126 FR/SC task coverage, 0 ambiguity, 0 substantive duplication, 0 constitution violations, and a clean bbolt v1.4.0 parity ledger (241 symbols / 282 entry points, 0 non-pass rows). Six new tracked findings are numbered CF-50–CF-55 below and tracked in `tasks.md` Phase 49 (T438–T443).

| ID | Severity | Gap | Finding | Required action | Refs | Task |
|---|---|---|---|---|---|---|
| CF-44 | HIGH | missing | No committed skip-free Kani gate evidence marker existed; `scripts/validate-verification.py` did not require it under `--strict`, the integrated gate validated before the Kani stage could write it, and the release-gate artifact and `verify/evidence/README.md` omitted it. | Generate and commit `verify/evidence/kani/last-run.json` from the canonical integrated gate; fail `--strict --require-fuzz` on missing, stale, non-PASS, or skipped markers; validate after the Kani stage; include it in the release artifact and evidence README; pin existence/schema in the contract tests. | FR-062, SC-032 | T432 |
| CF-45 | MEDIUM | contradicts | `plan.md` recorded a 2026-12-17 DX review with `ISSUES OPEN`, a 7.1/10 average, and no task IDs, although the six friction findings belong to the real 2026-12-11 review and were already mapped to T285/T286. | Correct the GSTACK DX Review row, unresolved-decisions note, and verdict to the verified 2026-12-11 facts. | plan: DX Review | T433 |
| CF-46 | LOW | contradicts | `docs/project-layout.md` stated `fuzz/corpus/` is never committed while deterministic `fuzz/corpus/*/seed-*` files are tracked. | State the seed-only tracking policy and the ignored non-seed corpus/artifact/coverage state. | FR-052 | T434 |
| CF-47 | LOW | contradicts | `contracts/file-format.md` said the logging surface is excluded although FR-067a defines it, and `docs/src/api.md` showed a `Box<dyn Write + Send>` parameter contrary to the implemented generic `with_writer<W>`. | Synchronize both documents with FR-067a and the implemented signature. | FR-067a, FR-034 | T435 |
| CF-48 | LOW | contradicts | `contracts/kani-coverage.md` and `research.md` listed deferred fork-based `ffs` among current verification owners. | Remove `ffs` from current owner lists and keep the explicit deferred/not-retained wording. | FR-055, SC-025 | T436 |
| CF-49 | LOW | partial | The Requirements Traceability Appendix listed only Phase 40–42 rows, omitting the Phase 43–44 requirement rows already enforced by the traceability ledger, validator, and contract test. | List the Phase 40–44 rows in the appendix. | FR-067, FR-068 | T437 |
| CF-50 | MEDIUM | missing | `plan.md:3010` still records Outside Review as `unavailable — missing coverage` (claude-code failed 2026-12-17/18); no independent second opinion has ever run over the plan or the Phase 48 diff. | Run `/claude-code` or `/codex` as the outside voice over the Phase 48 diff and record the verdict, or record an explicit tracked unavailable disposition. | plan: Outside Review | T438 |
| CF-51 | LOW | contradicts | The completed T433 record in `tasks.md` retains the disproven "2026-12-17 … average 7.1/10" premise while `plan.md` now records the verified 2026-12-11 review (7.25/10 across eight dimensions). | Annotate or correct the T433 record to the verified facts. | plan: DX Review | T439 |
| CF-52 | LOW | contradicts | The completed T437 record in `tasks.md` lists only "Phase 43–44 rows `FR-067`, `SC-037`, `FR-068`, `SC-038`" while the Requirements Traceability Appendix now lists the Phase 40–44 rows (12 IDs). | Annotate or correct the T437 record to the implemented appendix list. | FR-067, FR-068 | T440 |
| CF-53 | LOW | contradicts | `scripts/validate-verification.py` reports a Kani manifest-count mismatch as "kani gate evidence is stale: harness_count … != manifest total", mislabeling a count drift as staleness. | Split the message so a count drift reports a `harness_count` mismatch, and pin the wording in the evidence contract test. | FR-062, SC-032 | T441 |
| CF-54 | LOW | partial | The Kani gate marker's `run_digest` (schema, integrated runner, committed marker) hashes only the pinned toolchain, harness count, and skip flag — configuration, not run output — so the digest does not bind evidence to an actual run. | Either rename the field to `config_digest` across the schema, runner, marker, and contract tests, or additionally record a run-output digest, and document the decision. | FR-062, SC-032 | T442 |
| CF-55 | LOW | partial | The Kani marker-writer heredoc in `scripts/run-integrated-verification.sh` imports `subprocess` without using it (pre-existing dead import). | Remove the unused import. | — | T443 |

**Summary metrics (2026-12-20 pre-landing review):** requirements/acceptance checked: FR-001–FR-068, SC-001–SC-038 (126/126 with tasks), Constitution I–VII, bbolt v1.4.0 parity ledger; findings by gap type: missing 1, partial 2, contradicts 3; by severity: CRITICAL 0, HIGH 0, MEDIUM 1, LOW 5.

**Status (2026-12-20):** CF-44–CF-49 remediated in Phase 48 (T432–T437). CF-50–CF-55 remediated in Phase 49 (T438–T443): the codex/deepseek-v4-pro outside review (claude-code was 403-unavailable) returned `VERDICT: FINDINGS` — its 2×P1 (unconditional Kani freshness gating, now strict-only like the fuzz gate; forged-marker digest enforcement, now schema-required and recomputed against the pinned toolchain and harness manifest), 1×P2 (hardcoded marker `result`, now derived from the recorded Kani stage status), and 1×P3 (weak test pins, now strengthened to lowercase-hex, required-list, and env-guard assertions) were all fixed and verified by the fail-closed validator negative matrix and the full 606-test suite. The Kani marker now also records its implementation revision and `--strict` enforces revision freshness against Kani-relevant sources (`src`, `verify/formal/kani`, `scripts/verify.sh`, `Cargo.toml`, `Cargo.lock`). No public API, file-format, or transaction-semantics defect was found.

## Pre-Landing Evidence Review Findings (2026-12-22)

A pre-landing review of the Phase 49 working-tree diff (harness fix in `verify/formal/kani/node_arena.rs`, validator/runner/contract-test changes, new Kani marker) found the evidence bundle out of step with the guarded sources it claims to certify. The findings are recorded here so the specification remains the single source of truth for the remediation.

| ID | Severity | Gap | Finding | Required action | Refs | Task |
|---|---|---|---|---|---|---|
| EVR-001 | P1 / HIGH | missing | The patch changes guarded sources (`tests/`, `verify/formal/kani`, `scripts/`) but leaves `verify/evidence/manifest.json` and `verification-report.json` at `576ce0b`; once the diff is committed, `verification_evidence_is_not_stale_for_the_checked_out_revision` fails with "verification evidence is stale … regenerate the evidence at the current revision" and `scripts/validate-verification.py --strict` fails the same way. | Follow the mandatory two-commit sequence (EVR-D1, FR-069): commit the implementation first, regenerate the manifest/report and every marker on the clean tree at that revision, then commit the evidence separately. | FR-059, FR-062 | T444, T445 |
| EVR-002 | P1 / HIGH | contradicts | `verify/evidence/kani/last-run.json` records `revision: d2e334d` (HEAD) while the `SpillSink::allocate` harness fix is uncommitted; at `d2e334d` the Kani gate fails to compile (`E0053`), so the recorded revision cannot be the one exercised. The marker writer records HEAD unconditionally and `scripts/validate-verification.py::_git_revision_fresh` returns early when `recorded == HEAD` without the dirty-tree guard the contract test applies to the manifest. | Refuse to write or accept the Kani marker while any Kani guard path (`src`, `verify/formal/kani`, `scripts/verify.sh`, `Cargo.toml`, `Cargo.lock`) is dirty (EVR-D2, FR-069); mirror the contract test's dirty-tree guard in the validator for the Kani and fuzz markers and add negative probes. | FR-062, FR-069 | T444 |

### Decision record (2026-12-22)

| ID | Requirements | Decision | Alternatives |
|---|---|---|---|
| EVR-D1 — evidence landing sequence | FR-059, FR-062 | The two-commit sequence is mandatory: the implementation commit carries guarded sources and no evidence files; the evidence is regenerated on the clean tree at that commit and lands as an evidence-only commit. A mixed commit, or an evidence commit that also changes guarded sources, is rejected in review. | A single mixed commit (rejected: the staleness test and `--strict` fail after landing). |
| EVR-D2 — dirty-tree marker refusal | FR-062, FR-069 | The Kani marker writer refuses to write while the Kani guard tree is dirty (no override), and the validator applies the contract test's dirty-tree guard whenever a marker's recorded revision equals HEAD. | Accept `recorded == HEAD` unconditionally (rejected: a marker can name a revision whose harness set does not compile). |

### Closure gate

- [X] 10. EVR-001/EVR-002 (Phase 50): the implementation commit lands without evidence files; the manifest, report, and every marker are regenerated on the clean tree at that revision and committed separately; `verification_evidence_is_not_stale_for_the_checked_out_revision`, `scripts/validate-verification.py --strict --require-fuzz`, and the Kani marker writer's dirty-tree refusal pass on the committed tree; negative probes prove a dirty-tree marker is refused and a stale marker is rejected; `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo test --doc`, rustdoc `-D warnings`, the allowlists, and `cargo machete` pass.

**Status (2026-12-22):** closed — implementation commit `1990eb1` and evidence-only commit `3061a7c` landed; the manifest, report, fuzz/Kani/performance markers, and traceability rows bind to `1990eb1`; `verify/evidence/kani/last-run.json` records the skip-free PASS at that revision, and the writer/validator dirty-tree refusal probes pass.

## Post-Closure Verification Findings (2026-12-25)

A post-closure verification of the Phase 50 tree (`31a46f8`) re-ran the evidence gates (`scripts/validate-verification.py --strict --require-fuzz`, the `verification_contract`, `evidence_contract_ext`, and `release_contract` targets, and the Kani marker writer's dirty-tree refusal — all pass on the clean tree) and audited the ported reference surface for residual gaps. Two were found; neither changes the file format, the transaction semantics, or a library signature.

| ID | Severity | Gap | Finding | Required action | Refs | Task |
|---|---|---|---|---|---|---|
| PCV-001 | P2 / MEDIUM | contradicts | The `bbolt inspect` port (CD-15, `examples/bbolt.rs`) rendered `BucketStructure` names with a hand-written JSON escaper that omitted Go `encoding/json`'s HTML-safe escapes for `<`, `>`, `&` and its U+2028/U+2029 escapes, and `BucketStructure::name` decoded nested keys with `String::from_utf8_lossy`, which collapses a truncated multibyte prefix (`0xE2 0x82`) into one U+FFFD where the reference CLI's `json.MarshalIndent` emits one `\ufffd` per invalid byte (a genuine U+FFFD stays raw). `tests/cli_parity.rs::inspect_command_run` only used ASCII names, so the oracle comparison could not see the gap (`a<b>` printed `a<b>` instead of `a\u003cb\u003e`). | Encode `inspect` names from the raw bucket keys exactly like `encoding/json` (JSON escapes with `\b`/`\f`, the HTML-safe and separator escapes, `\u00xx` controls, and one `\ufffd` per invalid byte); decode `BucketStructure::name` with one U+FFFD per invalid byte; add an oracle-compared `inspect` fixture with HTML characters, separators, controls, invalid UTF-8, and a genuine U+FFFD (red before the fix); cite it in `parity-matrix.md` row 55 and the API contract. | FR-068, SC-038 | T448 |
| PCV-002 | P3 / LOW | partial | `tests/release_contract.rs::release_finish_skips_push_when_remote_tag_already_exists` accepted any non-zero `--bump` exit as the simulated publish failure: under full-suite parallel load it failed with `rev-list --count HEAD` = `2` (expected `3`) while passing in isolation, and the assertion hid the real failing stage and the stub log. | Assert the simulated `cargo publish --locked` failure in the stub log before the commit-count assertions, attaching stdout, stderr, and the log to the failure message. | FR-059 | T449 |

### Code review of the Phase 51 implementation (2026-12-25)

A review of the landed Phase 51 commits (`4cd8c9d` fix(inspect), `aa9123e` test(release)) re-verified the behaviour against the Go oracle (go1.25.5 `encoding/json` empirical checks, the oracle-compared `inspect` fixture, the 612-test suite, clippy, rustdoc, the allowlists, and the panic audit) and found no correctness defect; four non-blocking findings are recorded here.

| ID | Severity | Gap | Finding | Required action | Refs | Task |
|---|---|---|---|---|---|---|
| PCV-003 | P4 / LOW | style | `src/common/types.rs`: no blank line separates `append_go_escaped_char` from the `go_lossy_utf8` doc comment; rustfmt accepts it, but every other item pair in the file is separated. | Add the blank line in the same slice as PCV-004. | — | T451 |
| PCV-004 | — | withdrawn | The review first reported the function-level `INVARIANT(indexing)` marker of `go_lossy_utf8` as duplicated by two inline copies; re-inspection shows the inline markers belong to the example's `json_escape` (which has no function-level marker), so neither file duplicates anything and `go_lossy_utf8` already follows the `go_quote_bytes` form. | Withdrawn (2026-12-25): no change. | FR-015 | — |
| PCV-005 | INFO | duplication (justified) | `examples/bbolt.rs::inspect_walk` re-implements the recursion of `Bucket::inspect_named` because `BucketStructure::name: String` cannot carry the raw bytes needed to tell an invalid byte (`\ufffd`) from a genuine U+FFFD. Both walks are independently oracle-compared, but no test asserts that they agree with each other. | Keep the raw-key walk; add an agreement probe in `tests/cli_parity.rs` that parses the Rust CLI's `inspect` JSON and compares it with `Tx::inspect()` on the same file. | FR-066, FR-068 | T452 |
| PCV-006 | INFO | accepted | The `\b`/`\f` shorthand and every other escape are those of the Go toolchain that builds the oracle (go1.25.5 here); the pinned reference revision does not pin a Go version. | Accepted with evidence: `verify/evidence/manifest.json` → `tool_versions.go` records the toolchain the oracle comparisons ran against, so any divergence is attributable. No code change. | FR-059 | — |

#### Decision record (2026-12-25)

| ID | Requirements | Decision | Alternatives |
|---|---|---|---|
| PCV-D1 — review follow-ups inside Phase 51 | FR-015, FR-069 | PCV-003/004/005 are fixed before the evidence-only commit: T451 and T452 land as implementation commits after the in-flight Kani run at `aa9123e` completes (its marker is never written), then Kani, fuzz, and performance are re-run at the new revision (T450). | Deferring T451/T452 past the closure (rejected: the phase would close with open nits and the next `src` change would pay the same re-run). |

### Closure gate

- [X] 11. PCV-001/PCV-002 + PCV-003–PCV-006 (Phase 51): the `inspect` CLI output matches the Go CLI byte for byte on the escaping fixture and `BucketStructure::name` follows the per-byte rule; the release contract names its failing stage; the code-review follow-ups are landed (T451/T452: the `go_lossy_utf8` style cleanup and the CLI-versus-library `inspect` agreement probe); the implementation commits carry no evidence files; the evidence bundle is regenerated or rebound on the clean tree at the last implementation commit and lands separately (FR-069); `cargo fmt --check`, both clippy gates, `cargo nextest run`, `cargo test --doc`, rustdoc `-D warnings`, the allowlists, the panic allowlist, the performance budget, `scripts/validate-verification.py --strict --require-fuzz`, and `cargo machete` pass.

**Status (2026-12-25):** closed — implementation commits `4cd8c9d` (T448), `aa9123e` (T449), `11448d2` (T451), and `8a7e638` (T452) landed without evidence files; the Kani, fuzz, and performance gates were re-run on the clean tree at `8a7e638` and the evidence-only commit `3721544` binds the bundle to that revision; PCV-004 was withdrawn on re-inspection and PCV-006 is accepted with manifest evidence; the full gate list passes on the committed tree.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Open, Validate, and Recover a Compatible Database (Priority: P1)

A consumer opens an existing compatible Bolt database file, creates a new database file when none exists, and receives a clear failure for an invalid or unsupported file. Opening never overwrites a suspicious file, and a database with one valid current metadata copy opens even when its alternate metadata copy is stale or damaged.

**Why this priority**: Compatibility and safe recovery are prerequisites for every read, write, transaction, and migration use case.

**Independent Test**: Prepare valid, newly created, damaged, and incompatible database files; open each and verify the expected result without changing invalid inputs.

**Acceptance Scenarios**:

1. **Given** a valid database file created by the reference Bolt implementation, **When** the consumer opens it, **Then** all top-level buckets and their records remain visible with unchanged contents.
2. **Given** no database file at the selected location, **When** the consumer opens for normal use, **Then** a valid empty database is created and can be reopened later.
3. **Given** a file that is not a compatible Bolt database or uses an unsupported format marker/version, **When** the consumer attempts to open it, **Then** opening fails with an actionable error and the file contents remain unchanged.
4. **Given** one valid and one invalid metadata copy, **When** the consumer opens the database, **Then** the implementation selects the valid copy, preserves the older copy as read-only history, and does not lose committed data.

---

### User Story 2 - Complete Transactional Key-Value Work (Priority: P1)

A consumer performs reads and writes inside explicit transaction boundaries. Committed work becomes visible atomically to later transactions; uncommitted or abandoned work disappears; and a reader observes the stable snapshot that existed when the reader began.

**Why this priority**: Correct transaction and snapshot behavior is the core value of an embedded key-value store.

**Independent Test**: Run isolated read, write, rollback, crash-boundary, and concurrent read/write scenarios against a small database and compare every visible record with the expected committed state.

**Acceptance Scenarios**:

1. **Given** a writable database, **When** a consumer inserts, replaces, or removes records and completes the write transaction, **Then** the resulting records are durable and later readers observe exactly the completed changes.
2. **Given** an unfinished write transaction containing changes, **When** the transaction is rolled back or abandoned without commit, **Then** no part of those changes becomes visible and the database remains valid.
3. **Given** an active reader and a writer changing the same records, **When** the writer commits, **Then** the existing reader continues to see its original snapshot while later readers see the committed state.
4. **Given** a commit that has reached its durable completion boundary, **When** the process is interrupted and the database is reopened, **Then** the commit is present; if interruption occurred before that boundary, **Then** it is absent and the prior committed state remains readable.

---

### User Story 3 - Use Buckets, Nested Buckets, and Ordered Records (Priority: P2)

A consumer organizes records into named buckets, nests buckets within other buckets, and traverses records in deterministic key order. Records remain unique within a bucket, and bucket deletion removes the entire subtree without leaving inaccessible data.

**Why this priority**: Buckets and ordered traversal are the organizing model used by nearly every Bolt application.

**Independent Test**: Build a database with top-level and nested buckets, random keys and values, every cursor movement direction, and bucket lifecycle operations, then verify structure, ordering, uniqueness, and cleanup.

**Acceptance Scenarios**:

1. **Given** a writable transaction, **When** a consumer creates a bucket with a unique name and puts key/value records into it, **Then** records are retrievable by exact key and replace prior values with the same key.
2. **Given** a bucket containing records, **When** the consumer traverses it from beginning to end, backward from end to beginning, or seeks around selected keys, **Then** results follow deterministic key order and correctly identify first, last, next, previous, and nearest-match positions.
3. **Given** an existing bucket, **When** the consumer creates, accesses, or removes a nested bucket, **Then** the nested bucket behaves as an independent namespace and removing its ancestor removes its records and descendants.
4. **Given** an operation that references a missing bucket, wrong bucket kind, duplicate bucket name, or record exceeding the supported size limit, **When** the consumer attempts the operation, **Then** it fails with an actionable error, does not panic, and leaves committed data unchanged.

---

### User Story 4 - Share a File Safely Across Concurrent Use (Priority: P2)

Multiple readers can use a database at the same time, while write transactions are serialized. The product coordinates access to the same file across processes so that concurrent use cannot interleave incompatible updates or bypass the selected waiting behavior.

**Why this priority**: Embedded databases are commonly consumed by multiple requests, workers, or processes against one durable file.

**Independent Test**: Start concurrent reader and writer workloads against one database, verify every observed snapshot, and prove that two writers never commit incompatible or interleaved changes.

**Acceptance Scenarios**:

1. **Given** several active read transactions, **When** a write transaction commits, **Then** all readers finish safely and each retains its own consistent view.
2. **Given** two attempts to start write transactions, **When** the first is active, **Then** the second waits or fails according to the selected access behavior and never proceeds concurrently.
3. **Given** a read-only opening of a writable database, **When** a consumer attempts to change it, **Then** the change fails with a clear read-only error and the file remains unchanged.
4. **Given** a database that is already in use under an incompatible lock policy, **When** another consumer attempts incompatible access, **Then** it receives an actionable failure rather than corrupting the file.

### Edge Cases

- What happens when the file is truncated, contains an invalid page or checksum, or has contradictory metadata?
- What happens when storage runs out of space, the database cannot grow to satisfy a commit, or the file is closed unexpectedly?
- What happens when a key or value exceeds the supported limit or an empty key is used where the reference contract forbids it?
- What happens when a consumer calls a transaction, bucket, or cursor after its owning transaction has ended?
- What happens when a database is opened on a supported platform with a different system page size or file-locking behavior?
- What happens when a database contains buckets and records that are never again accessed—must recovery still preserve their exact structure and values?
- What happens when records are deleted until two leaves merge, or when smaller keys are prepended so that branch pages split—must every remaining record stay reachable and must the file stay valid for the reference implementation?
- What happens when a cursor seeks, scans, or deletes inside a write transaction that has already emptied a leaf?
- What happens when power is lost after data pages are written but before the metadata page is synchronized, on a commit that does not grow the file?
- What happens when a bucket is deleted or moved in the same transaction in which its parent is deleted, or while a read transaction is beginning?

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The system MUST open and create compatible Bolt database files using the corresponding Bolt file format and metadata rules.
- **FR-002**: The system MUST validate the database identity, format version, metadata copies, page structure, and free-space bookkeeping sufficiently to reject unsafe files before exposing records. Open-time validation MUST also reject, with an actionable error and before any record is exposed, metadata whose root or freelist page id violates the high-water mark or overlaps reserved pages, even when the checksum is valid. Under ED10 (Shape A), every cross-module format/engine constant (magic, version, page/element/header/meta sizes, slot count, sentinels, flags, reserved/initial page IDs, key/value size limits, fill-percent and min-key bounds, batch/alloc/mmap/flock defaults) MUST be defined once in `src/common/types.rs` (with public limits re-exported via `bucket`/`lib`), while codec-private wire field offsets (`*_OFFSET`) MUST remain encapsulated in their owning codec module (`src/common/{page,meta,bucket}.rs`), pinned at compile time to the sizes in `src/common/types.rs`, cross-referenced in `contracts/file-format.md`, and MUST NOT appear as unnamed layout literals anywhere in the crate.
- **FR-003**: The system MUST recover from exactly one valid metadata copy and MUST NOT overwrite the only valid current database state during recovery.
- **FR-004**: The system MUST preserve all committed keys, values, bucket names, bucket nesting, ordering, and free-space information across close, reopen, and recovery.
- **FR-005**: The system MUST provide read-only and writable transaction modes and MUST prevent changes in read-only mode.
- **FR-006**: The system MUST serialize writable transactions while allowing concurrent read transactions.
- **FR-007**: The system MUST expose each read transaction as a consistent snapshot for the lifetime of that transaction.
- **FR-008**: The system MUST apply a write transaction atomically: every accepted change becomes visible together, or no change from that transaction becomes visible.
- **FR-009**: The system MUST allow consumers to insert, replace, retrieve, and delete unique key/value records within a bucket and MUST keep records sorted by key.
- **FR-010**: The system MUST provide the complete reference workflow surface of the pinned bbolt v1.4.0 library—database lifecycle, read-only and writable transactions, the bucket lifecycle (the `Tx::move_bucket` form and, since CD-10, the `Bucket::move_bucket` receiver form), nested namespaces, records, deterministic traversal, sequences, database/bucket/transaction statistics, copy/write-to-database workflows, and (since CD-10, FR-066) the reference inspection, page-information, consistency-check, strict-mode, fill-percent, `Info`, presentation, deprecated-copy, and compaction surface, and (since CD-12, FR-067) the reference pluggable logging, `Tx.WriteFlag`, and `Options.OpenFile` surface—with reference-equivalent errors. It MUST NOT ship a command-line product or a repair tool: the reference `cmd/bbolt` commands are ported as the `examples/bbolt.rs` example binary and the `internal/surgeon` workflows as the opt-in `surgery` feature (off by default; FR-068, CD-15). The compatibility claim is limited to the pinned bbolt v1.4.0 library surface; bbolt `main`, later releases, unreleased API, and non-library packages (`cmd/bbolt`, `internal/surgeon`, external device-mapper/fault-injection harnesses, Go test-harness scaffolding, and internal debug/presentation helpers) are not claimed.
- **FR-011**: The system MUST support nested buckets and MUST treat each bucket as an independent namespace.
- **FR-012**: The system MUST support deterministic first, last, next, previous, nearest-match, and positioned traversal of bucket contents and nested-bucket namespaces.
- **FR-013**: The system MUST enforce the reference key/value size and key-validity contract with explicit, actionable failures.
- **FR-014**: The system MUST coordinate incompatible access to a database file across processes and MUST honor the selected waiting or timeout behavior.
- **FR-015**: The system MUST make expected operational failures—invalid file, missing item, wrong bucket kind, read-only use, lock conflict, transaction misuse, and I/O failure—return actionable errors without panicking. Public paths MUST NOT panic on double-invalid metadata; `RawDB::meta()` MUST return an actionable error (or be proven unreachable after a successful open). Every public `Error` variant MUST be constructible through the public API and have an actionable `Display` message; dead variants MUST be removed or justified. Product code MUST NOT introduce panic sources — `unwrap()`, `expect()`, `panic!`, non-debug `assert!`/`assert_eq!`, `unreachable!`, `todo!`, `unimplemented!`, or unchecked indexing/slicing — on public or untrusted-input paths. A fail-closed inventory gate (lint allowances plus a source scan, mirroring FR-045) MUST cover every panic source in the library target and MUST count `assert!` explicitly because `clippy::panic` does not flag it. Decoding untrusted bytes MUST use fallible slice APIs (`get`, `first_chunk`, `split_at`, `chunks_exact`) so that safety is local and lint-visible. A site that remains reachable only through a violated internal invariant MUST carry a documented invariant and an explicit allowance; test, example, bench, and rustdoc code is exempt. The only public-API exception is the direct-call, Go-parity `DefaultLogger::panic`/`panicf` behavior (and `DefaultLogger::fatal`/`fatalf` process exit) of FR-067a, permitted by the narrow Constitution VI v1.3.0 amendment; those methods MUST document `# Panics`/`# Process exit`, and engine paths MUST NEVER call them.
- **FR-016**: The system MUST make database files written by this implementation readable by the corresponding Bolt reference implementation and vice versa for all supported format features. Supported foundation format features include normal and no-freelist-sync commits, Array and HashMap freelist encodings, inline buckets, overflow values, multipage leaves/branches, nested buckets, sequences, and copy/write-to-database output. Bidirectional Go↔Rust fixtures MUST cover every supported format feature — inline buckets, overflow pages, Array and HashMap freelist, no-freelist-sync, nested buckets, and sequences — with at least one fixture and one cross-implementation test per feature.
- **FR-017**: The system MUST retain committed data when a consumer closes and reopens the database normally.
- **FR-018**: The system MUST prevent use of transaction-owned views, buckets, or cursors after the owning transaction has completed, with an explicit failure rather than undefined access.
- **FR-019**: The system MUST preserve the valid prior database state after any rejected operation or incomplete transaction.
- **FR-020**: The system MUST preserve the reference database, transaction, bucket, record, and cursor workflows concept-for-concept while using idiomatic ownership, lifetime, resource cleanup, and error-reporting conventions. The design-pattern parity matrix in `contracts/engine-feature-map.md` §15 is the authoritative mapping from bbolt Go patterns to Rust mechanisms and proofs.
- **FR-021**: The foundational interface MUST be accepted through representative core behavior scenarios translated into consumer-facing tests, together with cross-implementation database fixtures, before functional implementation is considered complete.
- **FR-022**: Foundational architecture documentation MUST explain the durable layout, page allocation and recovery model, transaction flow, free-space model, and core public workflow contract without duplicating reference source line-by-line. The north-star implementation guides are `docs/arch.md` (internal architecture) and `contracts/file-format.md` (durable byte layout); `docs/arch.md` MUST cover the module map, storage/mapping, transaction lifecycle and commit ordering, allocation/freelist/recovery, arena ownership, concurrency and lock ordering, and the crate-backed unsafe boundary, and MUST conform to spec.md, api-contract.md, and data-model.md without redefining them. The documentation set MUST also include a Go→Rust migration guide (`docs/migration.md`) covering API differences and durability semantics, and a verification-ladder navigation guide (`docs/verification.md`) naming one command per gate and its owning invariant.
- **FR-023**: Foundation work MUST proceed interface-first: each slice MUST establish a stable core contract and executable consumer-facing behavior scenarios before its functional implementation is accepted.
- **FR-024**: Existing partial implementation MUST be retained only where it satisfies the tested contract; failing internals MUST be replaced without weakening or reshaping the contract to match current behavior.
- **FR-025**: Each foundational slice MUST use the smallest contract-conforming design and MUST complete, in order: representative interface and B+tree behavior scenarios; minimal implementation; format, lint, and build checks; correctness, recovery, compatibility, and documentation gates. Performance measurement MUST NOT precede demonstrated correctness, and benchmarking MUST occur only for a measured performance need.
- **FR-026**: Ordered-tree acceptance MUST begin with consumer-facing sample workflows, then cover deterministic split, merge, rebalance, boundary, and nested-namespace cases plus at least 10,000 randomized operations. Every sequence MUST be compared against an independent ordered model, reopened from durable state, and checked for committed invariants after every accepted commit. Acceptance MUST also include mechanic-level tests proving live node split/merge/rebalance, fanout-bounded multi-level tree depth (not only output ordering), and incremental copy-on-write spill of dirty nodes.
- **FR-027**: Compatibility behavior and fixtures MUST be anchored to etcd-io/bbolt v1.4.0 at commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`. A reference revision change MUST receive an explicit compatibility review before tests or fixtures move to it.
- **FR-028**: A separate API compatibility contract MUST be maintained at `api-contract.md` in this feature directory before any functional implementation slice is accepted. It MUST define the standard-workflow exports, exact signatures, ownership and lifetime rules, error and missing-result mapping, unsupported aliases, and runnable sample shapes; the feature requirements MUST trace to that contract.
- **FR-029**: Existing page, inode, and ordered-tree code MUST be evaluated for reusable format encodings and algorithm behavior, but existing raw-pointer, shared-mutable-cell, and public trait ownership shapes MUST be replaced with Rust-native transaction-owned internals whenever they cannot soundly satisfy the public lifetime and thread-safety contract. Reuse is selective, never wholesale: the authoritative keep/repair/replace inventory derived from the 2026-12-01 implementation review is recorded in api-contract.md §13.
- **FR-030**: The public foundation MUST NOT export page, inode, branch/leaf element, raw-bucket, raw-transaction, FFI, or other durable-layout structs; these representations MUST remain private while producing byte-compatible durable output.
- **FR-031**: Active transaction tree state MUST be a live page-oriented B+tree owned by a transaction-scoped generational node arena: nodes carry stable page identifiers and parent/child links by generational handle, and `node` owns in-memory tree changes (put/del/split/rebalance/spill) with the implemented arena structural operations `release`/`merge_into`/`remove_node`/`collapse_root`. Parent/child references MUST NOT use exported raw pointers, public reference cycles, or externally shared mutable cells. (Restored 2026-12-02b to Constitution IV's mandated architecture; supersedes the ordered-map staging revision; arena operation names reconciled with the implemented API by T416/CF-28.)
- **FR-032**: The database handle MUST support concurrent use across threads; separate read transactions MAY run concurrently; writable transactions MUST remain serialized. Transaction-derived handle chains MAY be shared or moved across threads, and their shared state MUST be protected by sound internal synchronization with documented lock ordering.
- **FR-033**: Committed read transactions MUST use default zero-copy views into an immutable mapping snapshot owned for the transaction lifetime; this includes transaction-owned export views backed by committed mapping. Writable transactions MUST stage changes in owned mutable pages before copy-on-write commit and MUST materialize tree nodes lazily (O(touched)). Mapping/page-view boundaries MUST remain private. Any transient migration `unsafe` MUST document mapping lifetime, alignment, bounds, and mutable-aliasing invariants, and completion MUST replace it with safe abstractions per FR-045. No foundation Cargo feature gate may be required to obtain this read path.
- **FR-034**: The exported API MUST remain concrete structs with inherent methods (no public traits, no `dyn` trait objects). Internally, page storage and ordered-tree behavior MAY use ONE private backend trait seam reserved for future backend evolution; the foundation MUST ship only one backend (file). Public read-only enforcement uses runtime checks returning `TxNotWritable`/`DatabaseReadOnly` (reference parity); compile-time type-state safety MAY be added later as an additive, SemVer-reviewed enhancement. Exception (CD-13, 2026-12-18): the two reference extension points that Go models as an interface or a func value—`Logger` (FR-067a) and `OpenFileHook` (FR-067e)—MAY be public `dyn` trait objects bounded by `Send + Sync`; they are the only public `dyn` surfaces and every other export stays a concrete struct with inherent methods.
- **FR-035**: `Tx::move_bucket` MUST be the root-addressing public bucket-move operation and, since CD-10 (2026-12-17, FR-066c), its `Bucket::move_bucket` receiver form MUST be the only other public move operation; both MUST share one internal implementation. `None` source/destination MUST address the transaction root; both `None` MUST return `SameBuckets`; promotion, demotion, duplicate namespace, wrong-kind, and reference-order error behavior MUST be tested. (The 2026-12-11 omission of `Bucket::move_bucket` is superseded by CD-10; the earlier "MUST NOT be reintroduced" clause no longer applies.) Sequence arithmetic MUST use wrap-on-overflow semantics: `next_sequence` at `u64::MAX` returns 0 and persists 0, matching the pinned reference in debug and release builds.
- **FR-036**: `Tx::copy_file` MUST reject same-file destinations, write a complete temporary file, flush it, and atomically replace an existing destination. Partial failure MUST preserve the prior destination; Unix source mode and Windows default permissions MUST be tested, and final-component symlinks MUST be rejected.
- **FR-037**: `DB::batch` MUST coalesce concurrent callers up to `max_batch_size`, honor `max_batch_delay`, require idempotent callbacks, retry a failing callback alone, commit the remaining group atomically, and return each caller’s own result.
- **FR-038**: Statistics counters and elapsed-time fields MUST use signed integer semantics; out-of-order snapshot differences MAY be negative and MUST NOT saturate to zero. Gauge fields (free/pending page counts, free alloc, freelist in-use, open transaction count) MUST be copied from the newer snapshot rather than subtracted.

- **FR-039**: The foundation MUST maintain a feature-to-dependency-crate support matrix (research.md §13) and a struct lifecycle management model (data-model.md) covering every public handle and raw internal struct: creation, sharing, mutation synchronization, and teardown. Engine crates MUST be always-on in the v0 foundation; optional Cargo feature gates MAY be added only through additive, SemVer-reviewed evolution. Each public struct lifecycle (DB/Tx/Bucket/Cursor/Entry/Options/Stats/Error/FreelistType) and internal struct lifecycle (RawDB/RawTx/RawBucket/RawCursor/NodeArena/NodeSlot/NodeId/Node/Inode/NodeData/ElemRef/InBucket/OwnedPage/Freelist) MUST be defined and tested for sound teardown (no leaked mapping/lock, drop-rollback, stale-handle errors). Database close MUST be idempotent and release database-owned resources without preventing an independent database clone from remaining usable or a later open from succeeding. `DB::close` MUST wait for every active transaction to complete (or be explicitly rolled back) before releasing database-owned resources, and MUST NOT deadlock with a transaction waiting on the writer lock. `DB::close` MAY sync the file as a durability safety net even when `no_sync` is set; this intentional deviation from the reference (which does not sync on close) MUST be documented and tested.

- **FR-040**: The internal architecture MUST use sound Rust ownership rather than a layered public-trait ecosystem: `Arc`-shared inner state protected by `parking_lot` (`Send + Sync` by construction, no `unsafe impl`); thin concrete handles bounded by `'tx` lifetimes for escape prevention (no sealing-trait machinery); a transaction-scoped generational node arena (live B+tree nodes with stable page IDs and generational parent/child handles) as required by FR-031/Constitution IV; and high-cohesion modules (db/tx/bucket/cursor/node/freelist/common) with low coupling through explicit internal contracts. Private state names MUST follow the `Raw*` convention (`RawDB`, `RawTx`, `RawBucket`, `RawCursor`); `*Inner` MUST NOT be used for new internal state. `RawTx` MUST distinguish `byte_arena` (transaction-lifetime byte slices) from `node_arena` (live B+tree nodes). Abstractions MUST follow the Rule of Three — introduced only when a second concrete use exists (constitution I).

- **FR-041**: Internal and public struct and field names MUST follow one canonical taxonomy that preserves bbolt Go semantics. Public API types use bare bbolt-facing names (`DB`, `Tx`, `Bucket`, `Cursor`, `Entry`, `Options`, statistics/value types). Shared private state behind a public handle uses `RawDB`, `RawTx`, `RawBucket`, or `RawCursor`. Live B+tree storage uses `NodeArena`, `NodeSlot`, `NodeId`, `Node`, and `Inode`; cursor traversal uses `ElemRef`. Durable bucket/page codecs use `Page`, `OwnedPage`, `BranchPageElement`, `LeafPageElement`, `InBucket`, and `Meta`; temporary write staging uses `*Stage`; the whole serialized node payload is `NodeData`. `RawTx.byte_arena` owns transaction-lifetime byte slices and `RawTx.node_arena` owns live B+tree nodes; `byte_alloc` is their stable-byte allocation helper. New internal types MUST NOT use `*Inner`, `*Impl`, generic unqualified `*Tree` wrappers, `RawPage`, `RawNode`, `NodeEntry`, `NodeItem`, `NodeElem`, or `BTreeArena`. Naming MUST remain consistent across code, data-model.md, and internal contracts; historical references may remain only as audit history.
- **FR-042**: The pinned reference Go test corpus MUST provide the completeness oracle for standard foundation behavior. At bbolt v1.4.0 commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`, every test, example, and benchmark entry point MUST be classified in a traceability matrix as directly mapped to Rust validation, represented by broader Rust behavioral/property/simulation/interop validation, or explicitly excluded by FR-010. Every in-scope classification MUST identify its passing Rust executable validation; an unclassified reference entry point MUST block foundation completion.

- **FR-043**: Writer remapping MUST NOT wait for older read transactions to finish merely because those transactions retain zero-copy views. The database MUST atomically publish a new mapping while each affected read transaction keeps its prior immutable mapping alive until teardown, and mapping resources MUST be released when the last reference to that snapshot ends. A writer MUST still honor its ordinary lock, file-growth, and atomic-commit ordering requirements.

- **FR-044**: Performance acceptance MUST be correctness-first and measured only after format, recovery, compatibility, memory-safety, and documentation gates pass. A release-build baseline MUST cover point reads, range scans, writes, remap churn, and concurrent readers/writers. The compatibility-API performance plan MUST keep the public API and file format unchanged and optimize internals only: zero-copy mapped views, cursor frame reuse, one meta fsync per commit, freelist span caching, touched-path node materialization, short lock holds, ascending/vectored dirty-page writes, and streaming copy/export. Every optimization MUST be gated by the existing Criterion baseline and the 5% regression budget. Performance profiling evidence MUST record allocation counts and lock-hold timings for read/scan/commit paths in addition to the Criterion baseline. Default zero-copy acceptance MUST structurally or instrumentally prove the absence of per-record mapping-byte copies and old-reader remap blocking, and the representative suite MUST NOT regress by more than 5% from its recorded same-host baseline.

- **FR-045**: [SUPERSEDED 2026-12-06: Zero crate-level unsafe remains the long-term target, but the foundation MAY retain only minimal private `unsafe` in exactly four audited boundary categories—initial writable-file mapping construction, commit replacement mapping construction, committed-snapshot lifetime branding, and writable-transaction arena lifetime branding—because no sufficiently mature safe-mmap dependency covers those bbolt ownership models.] Foundation completion MUST include an automated source audit proving that all page, metadata, freelist, and node decoding/encoding is safe and that no crate-level `unsafe` exists outside the explicitly enumerated, documented mapping/arena boundaries. Every retained boundary MUST document lifetime, alignment, bounds, truncation/remap, and mutable-aliasing invariants and MUST be covered by checked decoding plus ownership, concurrency, stale-handle, and malformed-input tests. Internal `unsafe` inside maintained third-party dependencies MAY remain. Expected operational failures MUST remain panic-free. A dependency may replace a retained boundary only after proving durable maintenance, substantial independent adoption, compatible MSRV, platform validation, and a small auditable dependency graph. The four retained unsafe boundaries MUST be inventoried with per-block invariants and backed by Miri/ASan evidence for the pure codec, arena, and fuzz paths. Under ED9 (2026-12-14), `bytes`, `fnv`, and non-derive `bytemuck` are actively used through verified safe non-casting APIs (`bytes::BytesMut`/`Bytes`, `fnv::FnvHasher`, `bytemuck::fill_zeroes`) with zero `cargo-machete` ignores; `bytemuck` `derive` features (`Pod`/`Zeroable`/`AnyBitPattern`/`CheckedBitPattern`/`TransparentWrapper`), `zerocopy::`, and typed-cast deserialization (`bytemuck::cast*`/`from_bytes*`/`pod_read_unaligned`) remain prohibited by `scripts/check-allowlist.sh`. No production dependency may be both declared and unused or wholly prohibited.

- **FR-046**: Memory mapping MUST be mandatory for the supported zero-copy engine; rejected or failed mapping MUST NOT silently fall back to file reads. Open-time mapping failure MUST return an actionable error without exposing a partially usable database. Commit-time remap failure MUST abort the current transaction without changing the last committed database state, mapping generation, freelist visibility, or metadata selection. Existing read transactions MUST retain their prior immutable mapping snapshots and remain valid and panic-free. Deterministic failure-injection seams MUST cover meta-page write, fsync, resize/ENOSPC, and interrupted-commit boundaries. Each injected failure MUST return an actionable error, leave the last committed state and mapping generation unchanged, and preserve already-open reader snapshots.
- **FR-047**: The foundation MUST maintain an authoritative hidden-state and transition inventory covering transaction, writer, node-arena, bucket/cursor, freelist/page, metadata, mapping-snapshot, lock-order, and failure-restoration state described in this specification. Every inventory row MUST identify its owner, legal transitions, invariants, observable public/file effect, compatibility boundary, and owning verification artifact. A foundational state transition may not be implemented or accepted while absent from the inventory.
- **FR-048**: Automated assurance MUST use the verification stack by role: property tests and fuzz/robustness tests exercise real I/O and shrink failures; Kani-style bounded model checking targets local panic, overflow, bounds, and unsafe-related UB in selected decoding/arena functions; Verus-style deductive proofs verify supported pure Rust contracts and unsafe-boundary pre/postconditions; and TLA+/PlusCal models concurrency, recovery, commit, mapping-generation, and B+tree transition systems. Tool versions and proof/model execution commands MUST be pinned and reproducible; formal jobs may use their own toolchains but MUST NOT require normal library consumers to install them.
- **FR-049**: The TLA+/PlusCal state model MUST check at least: atomic commit visibility; no lost, duplicated, reordered, or torn key/bucket state; B+tree key ordering, uniqueness, reachability, and structural repair after split/rebalance/spill; freelist/page reuse never while an old reader pins a page; rollback restores pre-transaction state; metadata publication selects the previously committed generation after failure; mapping snapshots remain immutable and non-blocking for remap; fixed lock order prevents deadlock; stale handles cannot observe post-commit/post-close state; a close action that does not complete while a transaction or reader is active; and a failure action for interrupted growth/publication. Model gaps and their non-TLA+ owners are recorded in `contracts/engine-feature-map.md` §12. Counterexamples MUST be reduced to a Rust regression or the model defect MUST be corrected before acceptance.
- **FR-050**: Verus contracts MUST cover the supported pure-core invariants for page/element bounds, node-arena generation and ownership, freelist accounting, commit state transitions, and each retained FR-045 unsafe boundary's lifetime, bounds, alignment/truncation/remap, and aliasing preconditions. Where an external dependency or I/O effect lies outside Verus's supported subset, the proof MUST use an explicitly documented contract model and retain the executable test, allowlist audit, and bounded model checker as the linkage to real code. The proof coverage ledger MUST map every FR-045 category to its proof, contract model, and dynamic test with no "covered" claim backed only by prose.
- **FR-051**: Formal assurance MUST NOT be recorded as Go-equivalence proof. Functional completeness and compatibility MUST use the pinned Go corpus, bidirectional fixtures, API contract, file-format contract, and hidden-state inventory together. Every formal invariant, proof hole, external-contract assumption, bounded frontier, sampled property, and fuzz seed scope MUST be recorded in a verification ledger. A failing formal gate blocks acceptance; an unresolved tool limitation MUST be represented as an explicit uncovered boundary, never silently as proven behavior.
- **FR-052**: The foundation MUST maintain ten differential fuzz targets covering key ordering, nested buckets, records/cursors, sequences, split/rebalance/spill, freelist/reopen, malformed/metadata recovery, transaction/export boundaries, meta semantic constraints, and small-page regimes. Each target MUST generate deterministic and persistent seeds, compare the Rust engine against an independent model (with `std::collections::BTreeMap` as the ordering oracle where applicable), check full structural invariants after every operation, and minimize any counterexample to a reproducible Rust regression.
- **FR-053**: Differential fuzz targets MUST run in CI before every release, and a weekly schedule MUST run extended seeds and operation volumes. Every release gate records target names, seed corpora, run limits, coverage/invariant instrumentation, and the latest minimized failures. A failing target blocks release; a newly fixed failure adds a deterministic unit/regression test in addition to its seed. Every fuzz run MUST emit machine-readable evidence recording target names, seeds, run limits, instrumentation/sanitizer mode, status, and minimized failures. The release gate MUST consume the latest evidence and fail when it is missing, stale, or below the declared budget. At least one fuzz target per on-disk structure MUST be structure-aware: it MUST mutate field values and recompute the metadata checksum so that semantic constraints behind a valid checksum are exercised; a raw-byte mutator alone is insufficient because every meta-body mutation is rejected by checksum validation.
- **FR-054**: Verus proofs MUST run on every pull request for critical pure properties, including logical-key versus inline-byte ordering, page-element span arithmetic, arena generation invalidation, and freelist transition contracts. Each proof names the verified Rust function/contract, ghost state, preconditions, postconditions, and unsupported external effects. Proof changes run alongside normal Rust tests; a failing proof blocks merge.
- **FR-055**: Deterministic concurrency testing MUST exercise transaction, bucket/cursor, mapping-snapshot, freelist, and teardown interleavings. Shuttle MUST run each concurrent scenario under thousands of thread schedules on every pull request with pinned seeds and schedule limits. Shuttle is the required deterministic scheduler. Fork-based `ffs` is a deferred optional frontier and is not retained in this foundation; any future ffs adoption requires a specification amendment, pinned schedules, and the same regression policy. Any discovered race requires a minimized schedule, fix, and permanent regression. A DST failure blocks merge.
- **FR-056**: The pinned bbolt corpus is the reference verification dataset. All test, example, and benchmark entry points MUST be mined into the traceability matrix with their source input, operation sequence, fixture, expected visible state/error, invariant, and whether the mapping is direct, represented, benchmark-derived, or excluded. Benchmark timing is host/language-specific and MUST NOT be accepted as functional correctness; benchmark workloads become correctness/model/property datasets and remain separately governed by FR-044's release baseline.
- **FR-057**: The crates.io package identity MUST remain `boltdb-rs` because `boltdb` is already registered. The library target MUST be named `boltdb`, making the supported public import path `boltdb::DB` and sibling public exports. Public-facing code and documentation MUST use dependency declaration `boltdb-rs` and Rust import path `boltdb`; `boltdb_rs` is a private/internal historical name only and MUST NOT be visible in README, rustdoc examples, examples, benches, or tests. The public API surface MUST be protected by a machine-checkable snapshot test that asserts the exported type/function inventory and signatures, so accidental SemVer breaks fail CI.
- **FR-058**: The foundation MUST use a conversion-equivalence ledger rather than requiring literal 1:1 source ports. Every pinned Go entry point, generated dataset/fixture, functional workflow, and functional module boundary MUST map to at least one executable Rust validation artifact or FR-010 exclusion. A ledger row MUST record the Go source/entry point or module boundary, extracted contract, input/fixture or generator, Rust artifact, direct/represented/benchmark-derived/excluded class, comparator, formal/property/model evidence when applicable, and latest passing run. One broader Rust artifact MAY represent multiple related Go cases, but zero in-scope rows may remain unmapped. Every mapped Rust artifact MUST exercise the reference entry point's assertion class—the asserted error kind, return shape, or committed state; a constant-only or adjacent test does not qualify alone (PCA-005, CD-9).
- **FR-059**: The project MUST provide a reproducible external-user verification bundle for release acceptance. It MUST pin both bbolt and boltdb-rs revisions, enumerate datasets and fixture builders, define runnable Go and Rust commands, declare byte-level versus semantic comparator rules, include expected-result schemas/errors, expose module/entry-point and proof mappings, and emit a machine-readable pass/fail equivalence report. Failure evidence MUST preserve both implementations' outputs and enough input state to reproduce the mismatch.
- **FR-060**: LLM-assisted generated code or generated validation artifacts MUST pass the same industrial verification ladder as human-written code: contract extraction, owned executable test/fixture mapping, differential or model comparison, recovery/compatibility checks, formal/bounded/DST evidence where the affected invariant requires it, human review, and provenance recording in the verification ledger. LLM generation alone MUST NOT be accepted as correctness, format compatibility, memory-safety, or Go-equivalence evidence.
- **FR-061**: All ten in-scope Go `Example...` functions at the pinned revision MUST have distinct runnable Rust usage examples under `examples/`; integration tests alone MUST NOT satisfy this requirement. This is a bounded consumer-facing exception to FR-058's general no-literal-source-port rule. Each example MUST map to exactly one Go example in the conversion ledger, use the public `boltdb::DB`, `boltdb::Options`, and related exports, be deterministic, terminate without requiring flags or hidden setup, print or assert its expected outcome, and execute in CI through `cargo run --example <name>`. Related Go examples MUST additionally have grouped companion examples that demonstrate complete workflows without reducing the count of direct examples below ten.
- **FR-062**: Every Kani-eligible foundational feature behavior MUST have a bounded Kani harness under `verify/formal/kani/<feature>.rs`, mounted into the root production crate from `src/lib.rs` under `#[cfg(kani)]`; `verify/formal/src/` MUST remain reserved for Verus proof mirrors. The Kani feature inventory MUST cover page/meta/inode/bucket codecs, element bounds, overflow and truncation handling, freelist accounting, node-arena generation/ownership, and other pure bounded invariants named by the FR-047 inventory. Features that depend on real file I/O, mapping, locking, or thread schedules MUST be explicitly mapped to Verus, TLA+, fuzz, or DST rather than claimed as Kani-covered. Each feature harness is also the canonical Kani sample; a separate `samples/` tree MUST NOT be introduced. The intended harness inventory MUST be recorded in `verify/formal/kani/harnesses.json`. `tests/verification_contract.rs`, `verify/README.md`, and `docs/project-layout.md` MUST enforce the canonical path and named harness inventory; the contract MUST reject missing, unregistered, duplicate, or retired harnesses and MUST NOT use a hardcoded proof count. The release/integrated verification gate MUST run the canonical Kani harness set and MUST fail when Kani is unavailable; local developer runs MAY skip Kani, but a skip MUST NOT count as release evidence.
- **FR-063**: Every exported public API item and every struct in the library crate’s production source under `src/`—including `pub(crate)`/private structs and their fields—MUST carry documentation comments. The requirement and audit MUST exclude integration tests, examples, benches, fuzz targets, and formal-helper crates. Exported items MUST explain purpose plus observable behavior, errors, and transaction/lifetime/ownership constraints where applicable; every struct and field MUST explain its role, invariants, units, and ownership/lifetime. An automated repository contract test or source audit MUST fail CI for any missing required comment; the existing `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` warning gate MUST remain in place and block CI independently.
- **FR-064**: The foundation MUST let the caller choose the creation mode of a new database file like the reference `Open(path, mode, options)`: `Options::mode(u32)` MUST apply Unix permission bits (subject to the process umask) only when `open`/`open_with` creates the file, MUST be ignored on non-Unix hosts, and MUST default to `0o666` so existing behavior is preserved. An existing file MUST keep its mode; a read-only open MUST never create a file; `Tx::copy_file` MUST keep preserving the source file's mode (FR-036).
- **FR-065**: The API compatibility contract MUST classify every exported symbol of the pinned `bbolt` package—types, functions, constants, methods, public fields, and error values—in exactly one of: provided (with its foundation form) or excluded (with a reason). The classification MUST live in a checked-in reference symbol ledger (`contracts/reference-symbols.md`) generated from the pinned oracle by `scripts/build-reference-symbol-ledger.py`, and a contract test MUST fail when a ledger symbol is absent from both `api-contract.md` §9 and §10, when §10 names a symbol outside the ledger, or when the ledger count differs from the pinned oracle. After Phase 43 (CD-12) every exported library symbol MUST be `Provided`; the `Excluded` class remains defined only for non-library packages or a future owner-approved exclusion, and the contract test MUST fail while a library symbol is `Excluded` without a spec decision reference.
- **FR-066**: The foundation MUST implement the reference features below with the semantics of the pinned oracle and tests ported from its corpus (CD-10; CD-11 deviations recorded in `api-contract.md`):
  - **FR-066a Fill percent**: `Bucket::fill_percent() -> f64` and `Bucket::set_fill_percent(f64)` MUST default to `0.5`. The split threshold MUST use `int(page_size × clamp(fill_percent, 0.1, 1.0))`. Rebalance MUST use `int(page_size × fill_percent) / 2` with the original value, following bbolt v1.4.0. Both products use `f64`. New buckets and new transactions MUST start with the default. The file format MUST be unchanged.
  - **FR-066b Info and presentation**: `DB::info() -> Info { page_size, mapped_bytes }` MUST report the selected page size and the current mapping length (CD-11: byte length instead of the Go mmap base address); `DB` MUST implement `Display` as `DB<"<path>">` (matching reference `DB.String()`) and `Debug` with the same text as a documented Rust-specific adaptation (the reference `DB.GoString()` returns `bolt.DB{path:"<path>"}`).
  - **FR-066c Bucket root and receiver move**: `Bucket::root() -> u64` MUST return the bucket's root page id (0 for an inline bucket); `Bucket::move_bucket(key, dst)` MUST apply the Go error precedence—`TxClosed` when either transaction is closed, `TxNotWritable` when either is read-only, `DifferentDB` when the paths or transactions differ, then the FR-035 rules—and MUST change nothing on error.
  - **FR-066d Inspect**: `BucketStructure { name, key_n, children }` with `Tx::inspect()` (root named `root`) and `Bucket::inspect()` MUST count only non-bucket entries in `key_n` and MUST list nested buckets in key order recursively, for inline and spilled buckets.
  - **FR-066e Page information**: `Tx::page(id) -> Result<Option<PageInfo>>` MUST return `TxClosed` for a closed transaction, `None` for `id ≥ meta.pgid`, `Error::FreePagesNotLoaded` when the database has no loaded freelist (read-only open without `pre_load_freelist`), and otherwise `PageInfo { id, type, count, overflow_count }` with `type` = `"free"` for freed pages else the page-type name (`meta`, `leaf`, `branch`, `freelist`).
  - **FR-066f Consistency check**: `Tx::check(CheckOptions) -> Vec<CheckError>` MUST implement the reference checks—double-freed pages, reachability from both metas and the freelist page, recursive bucket/page reachability, "unreachable unreferenced page" below the high-water mark, and per-page key order—with messages byte-equal to Go and hex key/value rendering by default; `CheckOptions` MUST carry `page_id: Option<u64>` and `key_to_string`/`value_to_string` function pointers (CD-11: no public trait); the check MUST load the freelist when needed.
  - **FR-066g Strict mode**: `DB::strict_mode()`/`DB::set_strict_mode(bool)` MUST make every writable commit run `check` after the data write and before the meta write; a non-empty result MUST return `Error::CheckFailed` with the Go-joined messages and MUST leave the prior committed state intact (CD-11: error instead of the Go panic); read-only databases MUST be unaffected.
  - **FR-066h Deprecated copy**: `Tx::copy(w)` MUST be a `#[deprecated]` alias of `Tx::write_to` with identical behavior.
  - **FR-066i Compaction**: `boltdb::compact(dst: &DB, src: &DB, tx_max_size: u64) -> Result<()>` MUST walk `src` in one read transaction in `for_each` order, create every bucket and record in `dst` with sequences preserved and `fill_percent = 1.0`, commit and begin a new `dst` transaction whenever the accumulated key+value bytes would exceed `tx_max_size` (0 = one transaction), and MUST return the first error (including `BucketExists` when `dst` already contains a bucket) after rolling back the open `dst` transaction; the result MUST be a valid database readable by the Go oracle.
- **FR-067**: The foundation MUST implement the remaining reference surface with the semantics of the pinned oracle (CD-12; FR-034 exception and deviations recorded in CD-13 and `api-contract.md` §9):
  - **FR-067a Logger surface**: `pub trait Logger: Send + Sync` MUST provide the twelve reference methods—`debug`, `error`, `info`, `warning`, `fatal`, `panic` (required, each taking `std::fmt::Arguments<'_>`) and `debugf`, `errorf`, `infof`, `warningf`, `fatalf`, `panicf` (defaulted aliases of their un-suffixed method)—plus `is_discard(&self) -> bool` (default `false`). `DefaultLogger` MUST write `LEVEL: message` lines (`DEBUG`, `INFO`, `WARN`, `ERROR`, `FATAL`) to stderr by default, support `DefaultLogger::with_writer` for captured sinks, `enable_timestamps(&self)` (prefix `YYYY/MM/DD HH:MM:SS ` in UTC, CD-13) and `enable_debug(&self)` (debug lines off by default), MUST exit with status 1 from `fatal`/`fatalf` after writing the line, and MUST panic with the message from `panic`/`panicf` after writing it (no level header, like `log.Logger.Panic`; the sole public-API panic/process-exit exception under Constitution VI v1.3.0); the engine MUST never call `fatal`/`fatalf`/`panic`/`panicf`, both methods MUST document `# Process exit`/`# Panics`, and `scripts/check-panic-allowlist.sh` MUST carry exactly one audited entry for `DefaultLogger::panic`. `Options::logger(Arc<dyn Logger>)` MUST install a per-database logger and `DB::logger()` MUST return it; both MUST be exported at the crate root. No adapter type is exported: Rust-ecosystem integration is the dispatch rule of FR-067b (CD-14).
  - **FR-067b Dispatch rule (Rust-native default)**: when `Options::logger` is unset, `DB::logger()` MUST return the internal discard logger (`is_discard() == true`, reference parity) and the engine MUST dispatch every diagnostic to the `log` crate facade instead (CD-14): `log::debug!`/`info!`/`warn!`/`error!` with `target: "boltdb"` and the reference message text, so the application's backend (`env_logger`, `tracing` through `tracing-log`, `log4rs`, `simplelog`) receives engine diagnostics without any boltdb adapter and nothing is emitted when no backend is installed (the reference's silent default). When a logger is installed, the engine MUST send diagnostics to that logger only (no facade output). Both cases MUST go through one internal dispatch helper in `src/logger.rs`; the engine MUST NOT call `fatal`/`fatalf`/`panic`/`panicf`. Installing a logger MUST NOT change any durable result, error, or file-format byte. The routes are mandatory: every reference error-class site MUST reach the dispatch helper.
  - **FR-067c Engine diagnostics**: every log site of the pinned oracle (`db.go`, `tx.go`, `bucket.go`: Open start/success/failure and each open step, Begin, Commit and each commit step, `CreateBucket`/`CreateBucketIfNotExists`/`DeleteBucket`/`MoveBucket`/`Put`/`Delete`, `allocate`, `write`, `writeMeta`, `mmap`, `grow`, `Sync`, and the munlock/mlock/writeAt/fdatasync failures) MUST emit the reference level and message text through `DB::logger()` at the equivalent point; byte keys MUST be rendered with a Go-compatible `%q` helper and `runtime.GOOS`/`GOARCH` with Go's names (`go_os`/`go_arch`). Recorded deviations: munmap failure is unobservable through `memmap2`'s infallible drop; the existing ad-hoc `log::debug!` call is replaced by the shared dispatch helper so every site follows one channel rule (CD-14); steps without a reference counterpart are not invented. The Open info line MUST render the creation mode like Go `os.FileMode.String()` and the options like Go `Options.String()` through internal stringers (`file_mode_string`, `options_go_string`) while the public `Debug`/`Display` output of `Options` stays unchanged.
  - **FR-067d Write flag**: `Tx::write_flag() -> i32` and `Tx::set_write_flag(&self, flag: i32)` MUST store the raw open flag per transaction. `Tx::write_to` with flag 0 MUST keep reading the pinned snapshot (byte-identical to the pre-Phase-43 output); with a non-zero flag it MUST open the database path read-only with the raw flag (Unix `custom_flags`; through `Options::open_file` when set, with `O_RDONLY | flag` and mode 0) and stream the data pages from that descriptor using a bounded heap buffer (on Windows, after invoking the opener, through the database's locked handle because mandatory locks reject reads from a newly opened handle), synthesizing the two meta pages from the transaction's meta like the reference; non-Unix hosts MUST accept and ignore unknown bits like Go's Windows `syscall.Open`. `Tx::copy_file` MUST use the same path.
  - **FR-067e Open hook**: `pub type OpenFileHook = Arc<dyn Fn(&Path, i32, u32) -> std::io::Result<std::fs::File> + Send + Sync>` and `Options::open_file(OpenFileHook)` MUST let the caller open the database file; the engine MUST call it once per open with Go-style flags (`O_RDONLY` for read-only, `O_RDWR | O_CREAT` for writable) and the creation mode (`options.mode`), then take the file lock on the returned file; the flags MUST be exported as `boltdb::open_flags::{O_RDONLY, O_RDWR, O_CREAT}` with the reference `syscall` values on supported hosts. Unset, the engine MUST keep its `OpenOptions` path with byte-identical behavior.
  - **FR-067f Evidence**: the Go oracle MUST gain a `log` mode that runs the standard script (Open, Begin, CreateBucket, Put, Delete, Commit, Close) and two Open failure sites with `DefaultLogger`; the Rust recording logger's lines MUST be equal after normalizing only the database path, the `OpenFile:`/`Logger:` pointer fields of the Open info line, and the OS-error wrapper (Go `open <path>: ` prefix, Rust ` (os error N)` suffix); every other byte MUST match and a remaining mismatch is a defect; a default open MUST produce no output.
- **FR-068**: Every entry point of the pinned reference corpus MUST map to a Rust port with the reference assertion class (CD-15; Phase 44):
  - **FR-068a CLI example**: `examples/bbolt.rs` MUST implement the reference `cmd/bbolt` subcommands (`info`, `stats`, `dump`, `page`, `page-item`, `buckets`, `keys`, `get`, `pages`, `bench`, `compact`, `check`, `inspect`, `version`, and the `surgery` group) on the public library with reference output text, exit codes, usage, and required-flag errors; `tests/cli_parity.rs` MUST port each `cmd/bbolt` test and compare output with the Go CLI built from the oracle on shared fixtures (paths normalized). The crate MUST NOT ship or install a binary.
  - **FR-068b Surgery feature**: the opt-in Cargo feature `surgery` (off by default) MUST provide `boltdb::surgery` with `revert_meta_page`, `copy_page`, `clear_page` (with and without overflow), `freelist_abandon`, `freelist_rebuild`, `meta_validate`, `meta_update`, and `xray::{find_paths_to_key, find_paths_to_key_bucket, dump_page}` following `internal/surgeon` and the `surgery` commands; raw page access MUST be confined to this module; `tests/surgery.rs` (feature-gated) MUST port every surgeon test and every resulting file MUST pass the Go `check`.
  - **FR-068c Failpoints**: `tests/failpoint.rs` MUST port the seven `TestFailpoint_*`/`TestIssue72` cases through the `cfg(any(test, debug_assertions))` fault hooks (extended where a reference failpoint has no hook) with the reference outcomes: the fault surfaces as `Error::Io` or is recovered exactly like the reference, never a panic.
  - **FR-068d Power loss**: `tests/common/powerfailure.rs` MUST provide a faulty-file harness using `Options::open_file` for opening and explicit per-handle debug options for deterministic drop-write, short-write, and error-write schedules, and `tests/powerfailure.rs` MUST port the dmflakey and robustness cases: after every schedule the database reopens, is a committed generation, and passes `Tx::check` (ext4/xfs map to the drop-writes and error-writes schedule families; recorded adaptation).
  - **FR-068e Proof**: `tests/parity_contract.rs` MUST fail when `parity-matrix.md` has fewer or more than 282 rows, any `Excluded` decision, any mapping without an existing Rust artifact, or header counts that disagree; `scripts/build-conversion-ledger.py` MUST regenerate with 282 mapped rows.

- **FR-069**: Verification evidence MUST be bound to the guarded source state it exercised. The evidence bundle (`verify/evidence/manifest.json`, `verification-report.json.gz`, and the `fuzz`, `kani`, and `performance` markers) MUST record the implementation revision and the SHA-256 digest of the git tree entries for its artifact's guard paths, with those per-artifact guard sets owned by `scripts/evidence_guard.py`, and MUST be regenerated on a clean tree when that digest changes, landing as a separate evidence-only commit after the implementation commit (EVR-D1). `scripts/validate-verification.py` and `tests/verification_contract.rs` MUST accept evidence whose recorded digest equals the checked-out HEAD digest even when non-guarded commits (docs, CI, developer tooling, or rebases) occurred, and MUST reject a digest mismatch or a marker whose recorded revision equals HEAD while its guard tree is dirty (EVR-D2). The Kani gate marker writer MUST refuse to write a marker while any Kani guard path is dirty; a marker MUST never name a revision at which its harness set does not compile.

### Key Entities *(include if feature involves data)*

- **Database**: The durable root file containing named top-level buckets, database metadata, allocation history, and recovery information.
- **Transaction**: A read-only snapshot or an all-or-nothing writable unit whose visibility and validity end when the transaction completes.
- **Bucket**: A named namespace that can contain ordered records and nested buckets; top-level buckets belong to the database and nested buckets belong to another bucket.
- **Record**: A unique, non-empty, ordered key associated with one value within one bucket namespace.
- **Cursor**: A positioned traversal view over one bucket or traversal domain; its validity is bounded by its transaction.
- **Durable page and free-space bookkeeping**: The low-level persisted organization and reuse information required to preserve format compatibility and recover valid database states.
- **Internal page/node representation**: The transaction-owned encoding and mutation model used to read durable pages and stage B+tree changes; it is not public API.
- **Private storage/tree boundary**: The single internal abstraction that isolates page-backed storage from staged tree mutation; it is retained for future backend evolution and is not public API.
- **Inspection and diagnostic views (FR-066)**: `BucketStructure` (recursive name/key-count/children snapshot of a bucket), `PageInfo` (human-readable page header with free/typed classification), `CheckError` (a page id plus a Go-equal message from the consistency check), `CheckOptions` (optional starting page id and key/value renderers), and `Info` (page size and mapping length). They are owned snapshots borrowed from no transaction state and carry no durable effect.
- **Parity ports (FR-068)**: the `bbolt` example binary (reference CLI commands over the public library), the opt-in `surgery` module (raw-page repair operations and xray path search), the fault-injection tests (failpoints through debug hooks), and the faulty-file power-loss harness (deterministic write/sync fault schedules through `Options::open_file`); none of them alters the default library surface or the durable format.
- **Logging and file-opening hooks (FR-067)**: `Logger` (per-database diagnostic sink trait, discard by default), `DefaultLogger` (stderr sink with `LEVEL:` headers, optional UTC timestamps and debug gating), `Tx::write_flag` (raw re-open flag for snapshot copies), and `OpenFileHook` (caller-supplied database file opener with Go-style flags and creation mode); none of them alters the durable format.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A prepared cross-implementation compatibility fixture set covering the supported format opens with 100% expected outcomes and preserves all represented records, bucket hierarchy, and ordering.
- **SC-002**: 100% of transactional read, write, rollback, concurrent-snapshot, and recovery scenarios produce the exact expected committed state.
- **SC-003**: A workload of at least 10,000 records across multiple nested buckets can be stored, traversed in order, reopened, and retrieved with zero missing, duplicated, reordered, or altered records.
- **SC-004**: At least 32 concurrent readers coexist with one serialized writer, and every reader observes a valid snapshot with no torn or partially committed state.
- **SC-005**: Files created by this implementation are successfully opened by the corresponding reference implementation, and files created by that reference are successfully opened by this implementation, with 100% represented content parity.
- **SC-006**: 100% of exercised expected failure paths return a clear, actionable failure without panicking or losing previously committed data.
- **SC-007**: A consumer familiar with Bolt can open a database, update records, iterate a nested bucket, and close safely without additional explanation, completing the workflow successfully on the first documented attempt.
- **SC-008**: 100% of the selected representative core interface scenarios pass, and each scenario is accompanied by expected inputs, outputs, errors, and committed state before the foundation is declared complete.
- **SC-009**: Architecture documentation covers 100% of the foundational durable states, transitions, compatibility boundaries, and public workflows, with no foundational state transition left unexplained.
- **SC-010**: 100% of foundational implementation slices have interface scenarios defined and executed before functional implementation is accepted, with zero contract changes made solely to preserve existing behavior.
- **SC-011**: 100% of foundational slices satisfy FR-025 in the stated order, and zero benchmark-driven changes are accepted before the affected behavior passes all correctness, recovery, and compatibility gates.
- **SC-012**: 100% of ordered-tree operation sequences match the independent model in final content and key order; at least 10,000 randomized operations pass, and every reopen produces zero missing, duplicated, reordered, or altered records with post-commit invariant checks intact.
- **SC-013**: 100% of compatibility fixtures and reference-behavior tests identify the pinned v1.4.0 revision `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`, and zero unversioned reference behavior is used for acceptance.
- **SC-014**: 100% of standard public workflow scenarios trace to an entry in the API compatibility contract, and zero functional implementation is accepted while any contract export, signature, ownership rule, error mapping, or sample shape remains undefined.
- **SC-015**: 100% of selected statistics and copy/write-to-database scenarios produce reference-equivalent observable results under the pinned compatibility revision, while surgery reaches callers only through the opt-in `surgery` feature and the command-line surface exists only as the `examples/bbolt.rs` example binary (no shipped CLI; FR-068, CD-15); pluggable logging, `OpenFile`, and `WriteFlag` are reachable by design since Phase 43 (FR-067). `TxStats::split`, `rebalance`, and `rebalance_time_ns` are counted like the reference (CD-3), and bounded workload deviations recorded in the parity matrix are excluded from exact-count equivalence.
- **SC-016**: 100% of the pinned reference corpus's 282 test/example/benchmark entry points are mapped in the traceability matrix to a Rust port — 238 rows with existing evidence and, after Phase 44 (FR-068), the 44 formerly excluded rows (CLI commands as `examples/bbolt.rs` with `tests/cli_parity.rs`, surgery as the `surgery` feature with `tests/surgery.rs`, failpoints as `tests/failpoint.rs`, dmflakey/robustness as `tests/powerfailure.rs`, harness helpers as `tests/common/powerfailure.rs`, internal helpers as unit tests); zero rows are `Excluded` or unmapped, every mapping cites an existing Rust artifact enforced by `tests/parity_contract.rs`, and every mapping passes its designated Rust validation or carries an explicit bounded-deviation annotation.
- **SC-017**: With at least one read transaction holding keys or cursor views across a writer commit that grows and remaps the file, 100% of tested old-reader views retain their original snapshot content with no torn read, use-after-free, panic, or writer deadlock; mapping resources are absent after all references to the old snapshot end.
- **SC-018**: After correctness, recovery, compatibility, and memory-safety gates pass, 100% of required release-build benchmark scenarios complete with a recorded baseline; default reads exhibit zero per-record mapping-byte copies; old-reader remap is non-blocking; and no representative benchmark regresses by more than 5% from that baseline.
- **SC-019**: The crate-level unsafe audit reports zero findings outside the FR-045 mapping/arena allowlist across all boltdb-rs source, examples, benches, and tests; 100% of migration-boundary ownership, concurrency, stale-handle, and malformed-input tests pass; and 100% of exercised expected failure paths return actionable errors without panic.
- **SC-020**: 100% of exercised open-time and commit-time mapping failures produce an actionable error with no file-read fallback; the last committed state, mapping generation, metadata selection, and freelist visibility remain unchanged after failed remap; and every already-open reader retains its exact prior snapshot without panic or use-after-free.
- **SC-021**: 100% of foundational hidden states and transitions appear in the authoritative inventory; every row maps to at least one FR/API/file-format requirement and one executable test, bounded model, deductive proof, or TLA+ action; and zero foundational transitions remain unmapped.
- **SC-022**: 100% of pinned TLA+ safety actions and invariants pass model checking, 100% of supported Verus contracts pass, and 100% of selected Kani harnesses pass within their documented bounds; every counterexample has either a passing Rust regression fix or a corrected model, and no formal artifact is marked passing with unresolved proof obligations.
- **SC-023**: The verification ledger maps 100% of FR-045 unsafe categories and foundational formal invariants to named artifacts and tool versions; every external/I/O assumption is explicit; and every proof limitation remains accompanied by executable malformed-input, ownership, concurrency, stale-handle, recovery, or compatibility validation.
- **SC-024**: All 10 differential and malformed-input fuzz targets (`kv_model`, `nested_bucket_model`, `cursor_order`, `transaction_export`, `freelist_churn`, `writer_serialization`, `malformed_file_recovery`, `meta_semantic_constraints`, `durable_reopen`, `regime_model`) pass their pre-release CI budget and the latest weekly extended run, every discovered failure has a minimized regression plus seed, and every target records its ordering/invariant oracle and last run limits.
- **SC-025**: 100% of Verus critical-property proofs and 100% of Shuttle concurrency scenarios pass on every pull request; no fork-based ffs frontier is claimed in this foundation (deferred per FR-055), and every historically found race has a reproducible schedule and passing regression.
- **SC-026**: 100% of the 282 bbolt reference entry points have dataset rows linking source behavior/workload, extracted fixtures/inputs/invariants, Rust validation artifact, and direct/represented/benchmark-derived/excluded classification; zero rows rely on transferred benchmark timing as correctness.
- **SC-027**: 100% of public dependency and import examples use `boltdb-rs` as the Cargo package and `boltdb::DB` as the Rust import path; automated source and documentation audits find zero supported-surface occurrences of `boltdb_rs::DB`, `use boltdb_rs::`, or `boltdb_rs::Result`.
- **SC-028**: The conversion-equivalence ledger covers 100% of pinned reference entry points, datasets/fixtures, functional workflows, and functional module boundaries; 100% of in-scope rows pass their named Rust artifact, zero rows have an unnamed comparator or stale run, and broad-representation rows identify every source contract they cover.
- **SC-029**: 100% of release datasets run through the external verification bundle on both pinned implementations and produce matching expected results under the declared comparator rules; every failure produces a reproducible report, minimized regression where in scope, and either an implementation/model fix or an explicit documented out-of-scope exclusion.
- **SC-030**: 100% of LLM-assisted implementation or validation artifacts have recorded provenance, contract source, human reviewer, and completed verification-ladder evidence; zero artifacts are accepted solely because they were generated, and zero affected invariants lack their required dynamic, bounded, deductive, model-checking, compatibility, or source-audit evidence.
- **SC-031**: All ten in-scope Go examples map to ten distinct runnable Rust examples, every example executes successfully in CI with the public `boltdb` import surface, every direct/grouped example has a conversion-ledger row and latest passing run, and every related-example cluster has at least one companion workflow without replacing any direct mapping.
- **SC-032**: 100% of the Kani-eligible feature inventory has a named harness under `verify/formal/kani/` within its documented bounds; zero Kani harnesses live under `verify/formal/src/`; no separate `samples/` tree exists; every non-Kani feature has an explicit Verus/TLA+/fuzz/DST mapping; `verify/formal/kani/harnesses.json` and the automated contract tests reject missing, unregistered, duplicate, or retired harnesses; and the release/integrated gate fails rather than skips when Kani is unavailable.
- **SC-033**: 100% of exported public API items and 100% of library-crate structs under `src/`, including `pub(crate)`/private structs and their fields, carry documentation comments covering the required content in FR-063; an automated contract test/source audit reports zero missing items, and the rustdoc warning gate remains green.
- **SC-034**: 100% of exported `bbolt` v1.4.0 package symbols at the pinned revision are classified in `contracts/reference-symbols.md` as provided or excluded; the bidirectional contract test passes with zero unclassified symbols; zero §10 exclusions name a symbol outside the ledger. After Phase 43 the ledger classifies 241 provided / 0 excluded and §10 names no library symbol.
- **SC-035**: 100% of exercised creation-mode scenarios (explicit mode, default mode, existing file, read-only open, copy-file destination) produce the reference-equivalent file mode, and every parity row mapped as `Existing` cites a Rust artifact that exercises the reference assertion class.
- **SC-036**: 100% of the FR-066 reference features are public with Go-port tests and Go-oracle evidence: `Tx::check` reports zero errors on every Rust-produced file the Go `check` accepts and reports Go-equal messages on every corrupted fixture the Go `check` rejects; `compact` output is logically equal to its source, Go-readable, and no larger than the source after deletion churn; `fill_percent` variants produce Go-equal page counts at 0.1, 0.5, 0.7, and 1.0; `Bucket::move_bucket` follows the Go error precedence; and the reference ledger classified 209 symbols as provided and 32 as excluded at Phase 42 closure (Phase 43 moves the remaining 32 to provided; see SC-037).
- **SC-037**: 100% of the 32 formerly excluded reference symbols are `Provided` with Go-port tests (ledger 241 provided / 0 excluded); the recording logger's lines for the standard script and the two Open failure sites are Go-equal against the oracle `log` mode; a default open emits nothing and a capturing `log` backend receives the same lines at target `boltdb`; `write_flag` 0 is byte-identical to the pre-Phase-43 `write_to` and a non-zero flag re-opens the path with `O_RDONLY | flag`; the `open_file` hook receives the reference flags and creation mode; the put-path benchmark with the discard logger stays within the performance budget.
- **SC-038**: 100% of the 44 formerly excluded entry points have a passing Rust port with the reference assertion class after Phase 44: each `cmd/bbolt` test in `tests/cli_parity.rs` with oracle-compared output, each surgeon test in `tests/surgery.rs` with Go-`check`-clean results, each failpoint in `tests/failpoint.rs`, each dmflakey/robustness case in `tests/powerfailure.rs`, and the two internal helper tests as unit tests; `tests/parity_contract.rs` passes with 282 mapped / 0 excluded.
- **SC-039**: 100% of evidence-bearing landings follow the two-commit sequence (FR-069): the implementation commit carries no evidence files, the evidence commit carries no guarded sources, and on the committed tree `verification_evidence_is_not_stale_for_the_checked_out_revision`, `scripts/validate-verification.py --strict --require-fuzz`, and the Kani marker writer pass; negative probes prove that a dirty-tree marker is refused and a stale or dirty-recorded marker is rejected, while commits that do not change a guard set's tree digest keep that evidence fresh.

## Requirement Definitions

The following normative definitions govern the corresponding adjectives throughout this specification.

- **Actionable failure**: A typed public error identifies the failed operation and underlying cause where the reference contract exposes it, preserves the error source chain, does not panic, does not expose a partially usable handle, and leaves committed data unchanged unless the reference contract explicitly says otherwise.
- **Sufficiently validated file**: A file is rejected before records are exposed when its identity, format version, checksums, metadata selection, page bounds and counts, page identifiers and flags, overflow extent, bucket roots, or free-space bookkeeping are absent, truncated, contradictory, or otherwise invalid under the pinned format contract.
- **Sound ownership**: Public behavior has no exported raw pointer, public reference cycle, externally shared mutable cell, or data race. Internal shared state is owned and synchronized at a documented boundary, stale handles fail explicitly, and teardown follows the struct lifecycle model.
- **Resource safe**: Every database-owned file lock, mapping, synchronization primitive, temporary file, and transaction resource is released or deliberately transferred by its defined close/commit/rollback/drop path; stale handles return explicit failures, and expected failure paths do not leak or panic.
- **Mapping resource absent**: After the last transaction reference to a snapshot ends, the database owns no retained resource for that snapshot; only immutable transaction-owned bytes that remain reachable through a live transaction-derived view may persist until that transaction ends.
- **Same-host baseline**: A benchmark baseline and comparison use the same machine, architecture, operating-system release line, and release-build configuration. A material host or toolchain change invalidates comparison and requires baseline recreation rather than a cross-host percentage decision.
- **Hidden state**: Non-public state whose mutation can affect observable transaction, durability, mapping, allocation, tree-structure, lock, teardown, or error behavior, including generation counters, dirty flags, pending pages, reader pins, cursor stacks, caches, transaction state, and failure snapshots.
- **Formal proof boundary**: The set of properties established by a pinned formal artifact, including its supported Rust/tooling subset, modeled environment, bounds, ghost-state assumptions, and contracts for external dependencies or I/O. Proof coverage ends explicitly at that boundary; tests and audits cover the remainder.
- **Verification coverage**: A mapping from a declared invariant to the combination of artifacts that justify it—formal model, deductive proof, bounded checker, property/fuzz test, compatibility test, or source audit—with no artifact claiming coverage outside its defined boundary.
- **Differential fuzzing**: Random operation sequences run concurrently or sequentially against the Rust engine and an independent oracle, comparing every response and checking complete structure/invariants after each operation; coverage is sampled and counterexample-shrinking, not mathematical exhaustiveness.
- **Deterministic simulation testing (DST)**: Controlled execution of concurrent schedules under pinned seeds and scheduling policies so a failure is reproducible. Shuttle is the required deterministic scheduler for this foundation; fork-based `ffs` testing is deferred and not claimed (FR-055, SC-025).
- **Reference dataset**: An actionable record mined from a pinned bbolt test, example, or benchmark: input/fixture, operation sequence, expected output/error/state, invariant, workload shape, and Rust validation mapping. Timing measurements remain benchmark baselines, never cross-language correctness evidence.
- **Package identity**: The crates.io/Cargo package name used for dependency resolution and publication; for this foundation it is `boltdb-rs`.
- **Library identity**: The Rust crate path exposed by the package's library target and used in `use` declarations; for this foundation it is `boltdb`.
- **Conversion-equivalence ledger**: The authoritative mapping from pinned Go behavior, datasets, workflows, and module boundaries to Rust validation artifacts, comparators, formal evidence, provenance, run status, and explicit exclusions. Complete coverage does not imply one source file per Rust file.
- **External verification bundle**: A reproducible, consumer-runnable release artifact containing pinned revisions, datasets, fixture builders, commands, comparator rules, expected schemas, evidence, and machine-readable Go/Rust equivalence reports.
- **LLM-assisted artifact**: Any implementation, fixture, dataset, proof harness, test, migration, or documentation materially produced with model assistance. It receives no reduced verification standard and must carry provenance plus the same contract-based evidence as human-written work.
- **Direct usage example**: A standalone runnable Rust program under `examples/` that maps to one pinned Go `Example...` function, demonstrates its public API contract, and is separately executable through Cargo.
- **Grouped usage example**: A supplemental runnable Rust workflow that combines related pinned Go examples into one consumer-visible lifecycle or migration path; it may demonstrate several contracts but never substitutes for a required direct usage example.

## Requirements Traceability Appendix (2026-12-11)

The 2026-12-22 pre-landing review adds `FR-069` and `SC-039` (evidence binding: two-commit landing sequence and dirty-tree marker refusal); both rows are present in this appendix and the machine-readable ledger (T445). The 2026-12-25 post-closure follow-up adds T448 to the `FR-068` and `SC-038` rows and T449 to the `FR-059` row of the machine-readable ledger.

AF-013 originally identified process and quality requirements that were not directly cited by a task ID. The machine-readable appendix at `verify/evidence/requirements-traceability.json` now preserves 30 explicit traceability rows for those process/quality requirements and the later-phase rows: `FR-008`, `FR-009`, `FR-017`, `FR-023`, `FR-029`, `FR-030`, `FR-034`, `SC-001`, `SC-002`, `SC-004`, `SC-006`, `SC-007`, `SC-008`, `SC-009`, `SC-010`, and `SC-030`, plus the Phase 40–50 rows `FR-063`, `FR-064`, `FR-065`, `FR-066`, `FR-067`, `FR-068`, `FR-069`, `SC-033`, `SC-034`, `SC-035`, `SC-036`, `SC-037`, `SC-038`, and `SC-039`. Every FR/SC now has at least one direct task citation; the appendix remains the machine-checkable audit trail linking those rows to owning tasks, executable or documentary evidence, and a short rationale. `scripts/validate-verification.py` rejects a missing or duplicate requirement ID, an invalid task/evidence entry, or a missing evidence file; `tests/verification_contract.rs` enforces the same contract in the Rust test gate.

## Assumptions

- The feature covers the foundational persistent database engine: opening and recovery, transactions, buckets, nested buckets, records, ordered traversal, concurrency coordination, compatibility, and operational errors.
- Repair tooling and a shipped command-line product are out of scope; the reference CLI is ported as the `examples/bbolt.rs` example binary and surgery as the opt-in `surgery` feature (CD-15, FR-068, Phase 44); statistics, copy/write-to-database, inspection, page information, consistency check, strict mode, fill percent, `Info`, and compaction are in scope since CD-10 (FR-066), and pluggable logging, `Tx::write_flag`, and the `OpenFile` hook are in scope since CD-12 (FR-067, Phase 43) with the FR-034 exception and deviations of CD-13.
- Compatibility targets the pinned etcd-io/bbolt v1.4.0 behavior and file contract at commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`, including documented limits and errors; changing that revision requires explicit compatibility review.
- No compatibility claim is made against bbolt `main`, later releases, or unreleased API. Main-only API and behavior are inventoried in `contracts/main-scope-gap-analysis.md` and require a separate specification before any parity claim.
- A "100% compatible" claim MUST name the pinned bbolt v1.4.0 revision and scope; shorthand such as "all bbolt" is not a claim against bbolt `main` or later releases.
- The 100% claim excludes only the bounded workload deviations annotated in the parity matrix; the former exclusion of `TxStats::rebalance`/`rebalance_time_ns` (D6) is retired by CD-3, and `TxStats::split`, `rebalance`, and `rebalance_time_ns` are counted like the reference.
- A pre-beta release requires Phase 39 (`T338`–`T347`) to be closed: the evidence bundle MUST name a committed revision that contains the verified sources, MUST be regenerated on a clean tree at the implementation commit, and MUST land as a separate evidence-only commit (FR-069, EVR-D1), and the crate MUST pass `cargo package` with complete metadata before any tag.
- Library MSRV is Rust 1.85, verified by `cargo +1.85 check --lib --all-features`; the full test suite requires Rust >= 1.87 because the Shuttle deterministic-scheduler dev-dependency uses `unsigned_is_multiple_of`. CI enforces the library MSRV separately.
- The database remains a local single-file store; network storage, distributed coordination, and multi-host writes are out of scope.
- Existing partial implementation work may be retained and repaired only where it satisfies the specified behavior and compatibility gates; nonconforming internals must be replaced around the tested contract.

## Phase 53 — release eligibility

- The narrowed Rust borrows and managed-transaction error require a documented breaking migration. Per maintainer decision, reject targets below 0.0.2 before mutation, including explicit versions and resume. Preserve the on-disk format. Keep the current package version until the release command performs the bump.
- Each ledger row requires two independently executed observations of the same dataset, including failure cases. An upstream suite result, test name, or copied expected value cannot stand in for an observation. Retain mismatches and missing IDs locally.
- Build fresh evidence before running tests that consume that evidence. Both complete nextest profiles and the clean revision guard remain mandatory before release. Never rebind an older report to changed guarded inputs.

- For a mapped read cursor, a valid adjacent slot in the current leaf requires only an index change. Do not copy the descent path or inspect writer deletion state for this transition. Retain the existing restoration behavior on page boundaries and exhaustion. Assert exact ordered traversal and the same-host budget against v0.0.1.

## Phase 54 — callback observability

A successful read-only consistency check and successful bucket enumeration
require semantic events. A user callback error must survive unchanged.
The two engines must deny manual completion of a managed transaction and
leave completion authority with the manager. Report the observed outcome
after completion or unwind, including whether staged data became visible.
A changed comparison remains pending and omits the optional evidence path
until the producer records a result.
No restoration of obsolete evidence or substitution of suite status is allowed.

A real release must validate the existing evidence before rolling the
changelog or creating a bump commit. Failure must leave the original
revision, files and tags intact. Retain the strict post-bump gate.

## Phase 55 — open and recovery observations

Both engines must open independent files and report path identity, absence
of unwanted files, error classes, recovered page sizes, check results and
freelist recovery. Exercise the pinned 1 KiB through 16 MiB page-size
series. Reject truncated input and compare the complete surviving page.
Measure growth against the reference five-page bound after reopen.
Never substitute a successful test invocation for a storage observation.
Compare bucket-only iteration before and after commit, callback early
termination, cursor bytes after appending to an owned copy, nested data
after a split, committed bucket statistics, inspection and rollback under
both freelist sync policies. Use the original nesting and record counts.
Cursor replay must cover both traversal directions after repeated end
positions, lower-bound seeks, deleting records and trying to delete a
subbucket, and first/last after emptying pages. Run five deterministic
quick-check inputs (32-item cap, 1 KiB key/value limits) through both
engines. Compare full records or all reads after each commit. For failed
exports inject at byte zero or after three pages, check accepted bytes
against a complete retry, and compare the complete retry across engines.
No public API or on-disk changes are planned.

## Phase 56 — bounded recovery and cursor checks

FR-049 includes a bounded model of file probing before metadata selection.
Check every supported power of two from 512 B through 16 MiB, truncation
at both slots, corrupt or valid copies and relative transaction order.
Require counterexamples for the former 64 KiB probe limit, a prefix-only
length test, and selection by physical position. For ERF-005 and ERF-006,
compare leaf traversal and lower-bound search to an independent ordered set
with empty leaves. Require detected defects and named Rust regressions.
Begin with either physical metadata slot active. Record the physical
slot of each generation and require consecutive publications to alternate
even if txid parity disagrees. Inject parity-based publication in both
core models. Keep the previous sole valid slot intact on failure.
Enumerate the actual run bounds and gaps in the feature map. Clean runs
and inert defect controls must be counted separately.

## Phase 57 — freelist recovery and differential evidence

CLI comparison processes must hold a shared lock during execution of
either oracle. Builders must hold an exclusive lock on the same file
until both executables exist. Concurrent readers may proceed together.

Reload must remove pending page IDs from the reusable set while preserving
ownership and cache membership. Reader gaps must exclude both endpoints.
The maximum transaction ID has no successor. It must never wrap to zero or
panic. With no readers all pending pages, including those at the maximum
transaction ID, are reclaimable. Neither backend may reuse a pinned page.

After reset or reload, cache membership must equal free plus pending,
including when the reusable set is empty. Keep the Go v1.4.0 stale cache
observation visible as a compatibility difference. Never retain a live page
in the cache to match a reference implementation defect.

The hashmap enumerator must return an empty list for zero free count,
including the pinned enumeration benchmark with only the span map seeded.

Run the pinned internal freelist operations on both native backends. Record
actual page sets, allocation results, rejection classes and codec outputs.
For nondeterministic map choices compare the allocation guarantees that
the reference asserts. Use full cardinalities for benchmark inputs and
compare the resulting IDs independently of elapsed time.

## Phase 58 — statistics observations

Replay bbolt v1.4.0 database and transaction statistics operations. Compare
all twelve transaction counters in native units (nanoseconds for durations).
Database differences copy free-page gauges from the receiver. Compare Go
increment/get operations to accumulation into an owned Rust snapshot. This
checks counter values only. Thread safety requires separate concurrency tests.

### Phase 59 — Node operations

For rows 197–202 compare ordered keys, values and flags, decode an independently
constructed leaf, check the complete serialized page and its decoded records,
and compare split groups and parent presence at 100, 20 and 4096 bytes.
Keep the upstream branch-node defaults for all three split cases. Missing,
truncated or malformed outputs must fail closed.

### Phase 60 — Batch retry ownership (FR-037)

A callback error or panic aborts the grouped attempt. Return the same callback
to its submitting thread for one solo update. Propagate the solo result or
panic payload to that caller. Other submissions must survive the rollback.
A commit failure outside a callback is a group result. Compare rows 136–139
and 144–146 using actual concurrent operations and persisted observations.

### Phase 61 — Database lifecycle observations

Compare 30 rounds of 30 concurrent opens on one path, writer progress with
a pinned reader and 1 GiB initial map, close blocked by pending read and
write transactions, released mapping and size, and three preload modes with
page-zero queries (100, 113, 122, 123, 140, 147, 148). Use the upstream
100 ms early-close check and five-second completion bounds.

### Phase 62 — Database isolation and namespace moves

For rows 193–196 run 100 independent databases concurrently with 100
committed writes each. Reopen and compare every 16-byte key and empty value.
Cover all ten pinned bucket moves, both read/write handle orders and different
databases. Compare the actual error category and both namespaces before the
move, immediately afterwards and after reopen. A rejected move must preserve
data. A successful move must transfer every record exactly once.

### Phase 63 — Surgery and scoped integrity checks

For rows 188–192 and 245–246 use separate copies of the same bbolt file
per engine. Compare values before and after metadata reversion, complete
paths and leaf bounds for record and bucket searches, and exact ordered
diagnostics on misplaced and corrupted pages. Scoped checks must find the
bad leaf without flagging its healthy siblings and accept a nested subtree.

### Phase 64 — Snapshot export order (RF-021, FR-036)

For either transaction parity, export the current generation in physical
slot zero and the preceding transaction ID in slot one. Match the pinned
Go WriteTo and CopyFile bytes on the same source files. Reopening the
snapshot must select its current generation. Keep the live commit protocol
independent of export ordering.

### Phase 65 — Recovery and cross-process locking

Corrupt the checksum of one metadata slot at a time. Both engines must
reopen the same bytes read-only, choose the surviving transaction and
return its data without rewriting either slot. While another process owns
the write lock, both second opens must return Timeout at the configured
50 ms limit. Release the owner and confirm access resumes.

## Out of Scope

- Remote or distributed database access.
- Alternative database file formats or a migration format beyond corresponding Bolt compatibility.
- Replacing the Bolt transaction model with a different consistency model.
- Application-level schemas, indexing, querying, or data transformations above the key/value and bucket contract.
- A shipped command-line product, repair tooling, and device-mapper-based robustness rigs (the reference CLI is ported as `examples/bbolt.rs`, surgery as the opt-in `surgery` feature, and dmflakey/power-loss scenarios as deterministic `open_file` fault injection — CD-15, FR-068).
- Raw page/FFI access and low-level durable-layout bindings outside the opt-in `surgery` feature (FR-068b).

### Phase 66 — seeded module replay

For ordered-model-10k and the key-order, nested-buckets, records-cursors,
sequences, split-rebalance-spill, freelist-reopen and transaction-export
datasets, derive one deterministic input stream from the declared seed, count,
domains and checkpoint interval. Run both engines on separate 4096-byte page
databases. Check every step against ordered Rust maps and inspect consistency,
including pinned reads across writes and reopened snapshots. Compare actual
ordered responses and state per checkpoint. Missing, truncated or malformed
outputs cannot count. Keep physical layout out of semantic observations.
No public API, storage format or version change.

### Phase 67 — allocation, pinned readers and page statistics

Exercise the pinned allocation delta for both freelists, DB gauges after
creating widgets, page classification after ten updates and the two-reader
releaseRange schedule. Compare all thirteen BucketStats fields after overflow,
seeded random fill and large writes. Exercise Unix mlock at open and after
small and large growth in disposable files. Preserve differences in layout.
Never change host resource limits or run destructive filesystem tests here.

### Phase 68 — size and growth limits

Compare MaxValueSize+1 rejection via demand-zero memory without copying
the payload. Compare the two 200000-entry commits with 500-byte values.
Check the file-size threshold at every commit in both freelist sync modes
and record whether the first crossing preallocated at least two allocation units.

### Phase 69 — bounded split storage

Splitting n ordered inodes into k nodes must retain O(n + k) inode slots.
Every entry appears once in order with its value, original left handle,
separator, parent ownership, callback count and bbolt fill boundary intact.
The old split_off loop kept each suffix allocation and was killed on the
first 200000-key commit. No page format or public API changes.

### Phase 70 — isolated fault injection

Enable gofail only in an archive of the pinned Go tree. Inject map,
memory-lock, resize and space failures. Require a real failure before
collecting retry observations from a new process without hooks. Retain raw
file bytes for resize comparison. Never simulate failure by filling a disk.

### Phase 71 — reserve one page past a rising high-water mark

When spill raises pgid, cover (pgid + 1) pages as in bbolt allocate and
grow, even if an interrupted spill left a file ending exactly at pgid.
Keep the committed high-water mark and export length at pgid. Reject
arithmetic overflow. Retain old mappings until their readers release them.

### Phase 72 — malformed metadata

Use the declared mutation seed and count to vary header, metadata body
and checksum bytes on a shared two-generation fixture. Include both-slot
magic damage and single-slot fallback. Open separate copies read-only and
compare actual generations, data and invalid errors. Check every source
byte after each open, including rejected opens.

### Phase 73 — raw page diagnostics and page-ID multiplicity

Match bbolt's raw type label including hexadecimal unknown flags while
retaining strict validation and the existing generic type classification.
Compare the first 16 dump bytes. Preserve duplicate IDs in sorted merges,
then deduplicate only at the reusable-set boundary. Verify both pinned
examples and 100 seeded pairs, with empty inputs and repeated IDs.

### Phase 74 — concurrent snapshot observations

Compare mixed readers/writers at 1, 10, 50, 100 and 200 workers with
a deterministic operation budget instead of scheduler-dependent counts.
Use disjoint writer keys, check monotonic transaction IDs and verify both
repeat reads and the last write visible per key. Test ten staggered readers
through 100 writes in all four freelist configurations. Compare five
concurrent read snapshots per round for 50 writer rounds and reopen each
copy. Use barriers to ensure acquisition before committing. A race or
failed worker must fail the capture. Keep the remap scheduling difference
observable when growth exceeds the mapping.

### Phase 75 — rollback and key ownership

Compare actual on-disk free IDs before and after a failed metadata write
following reopen. Replay issue 72 by changing the original key at the Go
beforeBucketPut seam and immediately after the safe Rust put borrow ends.
Compare the entire resulting ordered inventory after further splits.
Record unmap failure and successful lock reacquisition. Go attempts unmap
during open, Rust first unmaps on close. Keep the phase difference explicit.

### Phase 76 — full volume fixtures

Use the upstream operation counts with 4096-byte pages in separate scratch
files. Reopen after ten million inserts and measure whether the file exceeds
one GiB and grows by at most five pages on a small update. Delete via a
cursor after 8192 batches of 1000 records. Record exact free and pending
counts before and after reopen. Create one million bucket names in the
benchmark's numeric insertion order, run one measured lookup transaction
and check the resulting namespace. Do not substitute smaller fixtures.

### Phase 77 — large growth granularity

After ten million inserts the file lengths were 1536778240 (Go) and
2147483648 (Rust) despite both satisfying the upstream minimum-size test.
Use the rounded mapping size only up to AllocSize. Beyond that threshold
reserve the requested end plus one AllocSize, with checked arithmetic and
without shrinking existing files. Compare physical lengths before and after
the small update. Preserve logical file size, reader pins and export bytes.

### Phase 78 — test harness settings and remap scheduling

For quick_test.go only, exercise real TestMain flag parsing with an explicit
seed. Use qconfig to generate input records. Run each corpus in both engines
and compare the observed configuration and ordered database contents.
The other TestMain rows require their own Linux environments.
Measure whether the growth commit finishes while an old reader is held.
Release the old reader after a bounded wait, join the writer and check both
generations. Preserve the observed scheduling result in the comparator.

### Phase 79 — inline empty bucket after deep deletion

An emptied deep child bucket must serialize inline when it has no nested
buckets. Preserve its sequence. Release all obsolete pages exactly once,
leave old readers intact and preserve the freelist across reopen. Before
deletion the trees matched. Afterwards Rust retained a physical page where
Go produced a 16-byte inline leaf. Require exact counts at full scale.

### Phase 80 — supplementary initialization failure

Upstream TestOpen_MetaInitWriteError only calls t.Skip("pending"). Exercise
the real write boundary with each public file hook returning a read-only
descriptor for an empty file. Verify the write fails with EBADF, the empty
file is untouched and a writable retry succeeds. Keep this supplementary
test separate from the mined skip until its reference mapping is reviewed.

### Phase 81 — separate functional coverage from native fault rigs

Audit all 282 pinned entries and the 17 additional boundaries. Preserve
the strict comparator and distinguish the original dataset from an
adaptation. TestOpen_MetaInitWriteError has no executable upstream body.
Compare EBADF, untouched length and successful retry through both engines'
public hooks under a separate functional identity. Never treat t.Skip as
a successful metadata write test.

Run both real Linux TestMain entry points without opt-in, with opt-in as
an unprivileged user, and with opt-in as uid 0 in isolated containers.
Use test listing to exercise dispatch without touching devices. Compare
exit codes, diagnostics and the exact dispatched test inventory against
the Rust permission harness. Never infer dispatch from exit zero alone.

For FR-068d compare actual Go DB.ops.writeAt and Rust OpenFile schedules.
Cover ordinary reopen, dropped writes, failed writes followed by a durable
retry, and multi-generation restarts under both fault families. Check
every key and value and walk the page graph after each restart. Reject
partial generations, missing injections and missing probes. Keep these
results separate from ext4/XFS kernel-level evidence. Preserve the three
known behavior differences and the release gate.

### Phase 82 — native fault evidence

Only run physical fault probes on disposable Linux guests without host
disks. Retain upstream filesystem parameters, mount options, kill windows,
batch size and check operations. Run the unmodified pinned Go tests as
controls. For reproducible paired runs fix the random panic selector at
a real sync boundary on both sides and record which boundary was armed.
Instrument only scratch copies. Require real kernel drop/error targets,
successful retries, observed file contents and failed reads, and successful
post-restart graph checks. A missing subtest, premature child failure,
ignored fault, timeout or unchecked database must fail closed.

### Phase 83 — inventory completeness

Compare the unique (source path, entry point) set from all pinned
*_test.go files to the 282 numbered ledger rows before running any
captures. Repeated TestMain names in different packages are distinct.
Reject duplicated mappings, missing declarations and extra entries even
when the totals agree. Report original and supplemental evidence separately.

### Phase 84 — Caller-visible compatibility and evidence provenance

Validate the pinned symbol ledger from an external Rust consumer. Classification alone
does not establish reachability or behavioral equivalence. Keep paired results and
upstream skips separate. Ordinary opens, including custom openers, must leave adjacent
files untouched. Portable write faults require explicit per-open test options in memory,
with no file format change or ambient sidecar protocol. Verify durable reopen and injected failures.
Bind skip-free Kani and fuzz results to clean guarded inputs before and after execution.
Refresh only after recording Kani. A release updates both lockfiles and ignores only
the local package version in lockfile digests. Reject stale status and dependency changes.

### Phase 85 — open-time fault parity

For TestFailpoint_UnmapFail_DbClose, arm a private test-only failure on
the initial mapping transition after locking and before publication. The
reference invokes its unmap hook even with no previous mapping. Rust must
not perform a fictitious OS unmap. Require the injected error at open,
followed by bounded lock reacquisition and a valid database. Keep independent
coverage of failure when closing a live mapping. No release API or format change.

TestOpen_MetaInitWriteError is a pending upstream skip. Keep the original
mined dataset and never certify it as an executed write. Add a separately
identified derived workload using the pinned Go library and Rust open hooks.
Require the original pending skip to be observed, then compare EBADF on the
first write, zero residual length and a successful four-page retry. Bind
both observations to the derived workload only. Keep the distinction visible
in the inventory. Preserve strict comparison of cache and scheduling differences.

Bound the opening model to one failed attempt and one fault-free retry.
Model an initially empty or four-page file, descriptor rejection on first
write, failure before first mapping and failure on close. Check that errors
return ownership of the lock, a rejected first write leaves no bytes, and
no handle is exposed on mapping failure. Require named witnesses for all three.

### Phase 86 — maintainer-approved per-engine acceptance

The maintainer approved two narrowly scoped per-engine acceptance rules.
Keep all raw observations. Report exact matches and per-engine passes separately.
Only the following pinned workload digests may use these rules. Other rows
still require exact equality. A changed dataset must undergo review again.

* TestFreeList_init must emit all twelve array/hash events with the exact
  serialized IDs 5, 6 and 8 and empty allocations and pending sets. Both
  backends must report zero free pages on reset. Only the final Go hashmap
  cache retains those IDs. The Rust cache must be empty (Phase 57).
* The remap boundary must retain the old value and publish the 1 MiB value.
  Go waits for the old reader. Rust must finish within the two-second
  observation window while that reader remains open (FR-043).

Reject identical-but-wrong outputs, swapped roles, wrong types, missing or
extra samples and all other deviations. Expose the rule in the release
report and independently recompute acceptance in the strict validator.

Historical weekly fuzz markers must verify against the exact recorded
revision with the digest algorithm used at generation. Version 1 includes
the raw fuzz lockfile Git object. Version 2 normalizes only the local
package version there. Require version 2 for new fuzz runs and never
rewrite a historical weekly result to match current sources.

### Phase 87 — offline release and evidence provenance

Version-only changes may reuse validated pinned datasets after strict checks
on both sides of the bump. Keep release recovery offline and require the
recorded weekly revision and current v2 fuzz digest (T463–T465).

### Phases 88–96 — backup, compaction and workload boundaries

* FR-036 (88–90). Within an application-controlled directory, concurrent
  copies must each own an exclusively created sibling. No copy may truncate
  the source, a pre-existing temporary alias or the destination. Reject final
  symlinks and source aliases. Clean up only the owned sibling on pre-publish
  error. Apply source permissions before file sync and atomic replacement.
  Sync the Unix parent after publication. A parent-sync error reports uncertain
  durability after publication. Export both freelist encodings regardless of
  read-only preload settings. Bound write calls and avoid database-sized heap
  copies while retaining the transaction mapping.
* FR-066i (91). Traverse one snapshot in order. Keep only the traversal path
  and current item beyond engine state. Commit on overflow of the byte budget
  and retain completed batches on later failure. Zero permits a single batch.
* FR-068a (92). Exercise random and sequential writes and reads, flat and nested
  keys and configurable fill. Reject unsupported runtime-specific profiling
  explicitly. Validate retained data and invalid modes in addition to headings.
* FR-043/046 (93). Reapply supported Linux populate flags on growth. Multiple
  pinned generations must remain readable and release on last reference.
* FR-065 (94). Distinguish exact observations, Rust equivalents, adaptations,
  partial and unsupported capabilities from derived evidence. Cross opening
  mode, producer, page size, freelist and export options in executable tests.
* SC-036 (95–96). Check bounded models of backup ownership, snapshot export,
  compaction prefixes and mapping lifetimes with named counterexamples.
  Require current release evidence on committed inputs.

### Phases 97–99 — checked traversal and compaction

FR-002/FR-066i. An exhausted, valid path is the only normal end of a
read-only scan. Page identity, child lookup, page span or record decoding
failures must propagate through Tx::for_each, Bucket::for_each,
Bucket::for_each_bucket and compact. Keep the existing Option cursor API
for source compatibility. A fallible bulk traversal must never infer EOF
from that API. Check must report invalid ordinary value spans, including
inline data, without changing valid-file behavior or existing bbolt key
ordering messages. For corrupt input Rust may report additional diagnostics.

Guard the second leaf of a multileaf source with bad length and bad page
identity. Verify intact controls independently by generated key and value,
plus single-transaction and batched compaction. On failure roll back the
open batch. Previously committed batches can remain but the caller must
discard that partial destination. No file-format or version change.

### Phase 100 — proving the regression harness detects silent omissions

FR-002, FR-066i, FR-060 and SC-030. A successful copy of a readable
prefix can pass a destination consistency check. Acceptance therefore
requires a generated source oracle, an intact control and negative tests
that exercise the public APIs. Keep the format, public API and existing
per-engine compatibility decisions unchanged.

| Injected Rust defect | Required failing transaction regression | Observable failure |
| --- | --- | --- |
| Convert a mapped advance error to EOF | damaged_top_level_leaf_aborts_transaction_iteration | Tx::for_each returns success on a damaged later leaf |
| Skip ordinary value span validation | damaged_inline_value_fails_check_and_compaction | Tx::check misses a malformed inline value |
| Ignore a failed bucket walk in compact | damaged_scan_never_commits_a_successful_prefix | The destination exposes an uncommitted prefix |

Run each mutation independently in a disposable checkout of the same
commit. Each named test must pass on the original and fail at its intended
assertion on the mutant. A missing target, ambiguous edit, build failure,
timeout, crash or unrelated failure cannot satisfy this check. Run the
control again after restoring the source. Record the commit, tests and
outcomes in the release job log. Keep this check separate from the
scheduled mutation budget and from the historical report format.

BoltCompact's Complete invariant and ReadErrorAsEof counterexample cover
the bounded design. The Rust regressions check specific implementations
and fixtures. Neither proves all possible page graphs or storage faults.
Strict evidence validation establishes freshness and structure. Pending
or automated reviewer entries do not satisfy FR-060 or SC-030. Before
publication record the human reviewer, date, reviewed revision, scope,
compatibility decision and supporting evidence in the review ledger.

### Phase 101 — mutation baseline and historical evidence

FR-053 / SC-032. Run the weekly fuzz digest rejection contract once per
mutation invocation in the source checkout with the recorded Git history.
Require the exact test to execute and pass before starting cargo-mutants.
Its scratch copy cannot resolve historical revisions. Keep the validator
and test assertions intact. A failed preflight or unmutated baseline must
fail both local and shard runs before any score or evidence publication.

Gamma 0.4 injects a runtime dependency and rewrites source positions. Run
the release, verification, API and documentation contracts on the actual
checkout first. Only move the six source-sensitive cases that fail under
instrumentation out of the Gamma test binaries. Require the complete
preflight before starting Gamma. Keep its baseline enabled and its score
separate from the pinned cargo-mutants campaign.

### Phase 102 — mutation evidence completeness and read-only seed replay

SC-032. Before publishing a score or accepting a shard, require successful
baseline results and exactly one classified outcome for every assigned
mutant. Unknown, duplicated or missing assignments and mismatched summary
lists invalidate the run. List files cannot supply missing outcomes.
FR-052. Replay committed fuzz seeds before exercising generation in a
temporary directory. A test run must neither replace a missing fixture
nor rewrite guarded corpus bytes on hosts with different page sizes.

The unmutated suite must finish successfully before measurements count.
Use a measured timeout for mutant runs under contention. Failed, timed out
or missing baselines cannot count as detected mutants.

### Phase 103 — focused mutation checks for reported survivors

FR-002, FR-052, SC-032. Before promotion to full mutation campaigns, check
duplicate and descending cursor keys, closed snapshots, invalid open
options before I/O, zero-length existing files, malformed statistics
records, nested inline counts and Gregorian leap boundaries. Require
specific errors without panic and independently calculated valid results.
No production API, storage layout or compatibility policy changes.

Provide module-scoped runs for cursor, db, tx and logger with three jobs
by default and four at most. Use only focused tests for rapid feedback,
retain full checkout, differential and release gates separately, and
never publish a module score as the complete campaign. Preserve verified
Gamma scheduling hints across builds. Document each equivalence claim
with its input domain and a falsification condition. Do not suppress
survivors or count timeouts as proof of correctness.

### Phase 104 — verify surviving Gamma cases

SC-032. An ID alone cannot certify equivalence. Validate each reviewed
survivor against its source, operator and replacement. Recheck its input
domain and reject changes to the reviewed assumptions. Report raw kills,
reviewed equivalents and unexplained survivors separately. Retain all
mutants and keep both full mutation budgets unchanged.

### Phase 105 — storage mutation witnesses

SC-032. Add a separate fast run for transaction publication and rollback,
freelist ownership, node structure, mapped page bounds, metadata selection
and integrity checks. Require a real test failure for each selected mutant.
Run unmodified baselines, retain raw reports and refuse omissions, timeouts
and survivors. Preserve the original 57 cases and the full budgets.

### Phase 106 — bounded local cargo-mutants builds

SC-032. Keep the full release population, baseline and test filters. Allow
parallel local compile/test workers with a shared compiler job limit.
Respect explicit resource choices and avoid multiplying existing CI shards.

### Phase 107 — distinguish mutation progress from a completed budget

SC-032. Inspect incomplete runs without publishing a score or changing
the assignment. Separate detections, compile failures, timeouts and misses.
Exercise viable bad initial states for both freelist backends separately
from unbuildable Default replacements. Do not add a default backend.

### Phase 108 — executable constructor replacements

SC-032. Exercise both generated Freelist Default replacements against
explicit backend selection in isolated library tests. Require a passing
baseline and a failing backend assertion for each. Preserve the production
API, file format, full assignment and raw release outcomes.

### Phases 109–118 — production readiness contract

These are acceptance requirements for the next candidate. Open tasks
indicate missing implementation or evidence. Keep the existing release
checks, report format, public API, storage format and package version.
A green development run alone cannot authorize publication or deployment.

#### Phase 109 — bidirectional traceability (FR-065, SC-036)

Enumerate upstream symbols, tests, examples and benchmarks at the pinned
revision and exported Rust APIs independently of the ledger. Link each
entry to a requirement, implementation, observable result, positive and
negative tests, applicable invariant and evidence. Check both directions.
Reject duplicates, orphaned links, empty selections and unexplained gaps.
Distinguish direct executions, representative workloads, platform limits,
derived faults and per-engine results. Preserve the two scoped exceptions
for freelist cache reset and reader remapping. Record the skipped upstream
TestOpen_MetaInitWriteError separately from the derived fault. Record
short-mode omissions and their replacements. An inventory match alone
cannot certify execution.

#### Phase 110 — mutation quality (SC-032)

Keep the existing named and overall budgets as historical checks. Add a
separate production decision from raw outcomes. Require a clean baseline
and exactly one result per assigned identity across disjoint, complete
shards. Count only observed kills as detections. Divide by all assigned
mutants except documented compiler failures and independently reviewed
equivalents. Require a nonempty denominator, at least 90% overall and 100%
on viable non-equivalent P0 sites. Block unresolved timeouts, unknowns,
uncovered P0 sites and unexplained P0 survivors. Preserve failed attempts
when replaying. Bind exclusions to source, operator, replacement, tool,
diagnostic or equivalence argument and assumptions. Invalidate on change.
Fast samples and isolated constructor controls cannot replace full runs.

#### Phase 111 — critical invariants (FR-045, SC-023)

Register these P0 obligations with stable identifiers and owning modules.

| ID | Required observation |
|---|---|
| INV-01 | A transaction publishes a complete old or new state. |
| INV-02 | Acknowledged synchronous commits survive recovery under the documented storage assumptions. |
| INV-03 | A reader retains one consistent snapshot across commits. |
| INV-04 | Reachable pages have valid ownership within each snapshot. |
| INV-05 | No page visible to a live reader is reallocated. |
| INV-06 | Recovery selects the newest valid eligible meta or reports a defined error. |
| INV-07 | Tree separators and cursor traversal preserve key order. |
| INV-08 | Bucket moves and deletion preserve unique namespace ownership. |
| INV-09 | Ownership and bounds checks cover every overflow page. |
| INV-10 | Pinned mappings outlive all views and are reclaimed on last release. |
| INV-11 | Closed or managed handles cannot perform prohibited transitions. |
| INV-12 | Read, decode and write failures reach the caller under the API contract. |
| INV-13 | Supported Go and Rust files round-trip with equivalent logical data. |
| INV-14 | Repeated recovery preserves state and cannot double-free pages. |
| INV-15 | Malformed input cannot escape checked bounds or cause undefined behavior. |
| INV-16 | Every published branch separator is paired with its child page and routes the minimum key to that page. |

Require three independent checks per invariant, including a real Rust
execution and a negative control that detects the intended violation.
Record model bounds, OS assumptions and alternative checks for domains
outside the proof tools. Repeating one oracle in several runners counts once.

#### Phases 112–114 — independent oracles, models and recovery

Replay seeded operations against Go, Rust and a simple independent ordered
map with nested namespaces, sequences and transaction snapshots. Compare
observable results, errors, cursor order, active readers and reopened data
at each applicable step. Retain minimized failing traces and seeds.

Map each applicable TLA+ transition to executable operations and state
observations. Require the intended invariant to fail on each declared
defect and the corrected replay to pass. Document abstract steps with no
concrete counterpart. Feed Rust failures back into the model or record
a checked model limitation. Require current Verus, Kani and TLC evidence.

Inject short, lost and failed writes, ENOSPC, sync errors and termination
at applicable allocation, data, freelist, meta, publication and reclamation
boundaries. Exercise both freelists, overflow, nested buckets and pinned
readers. Reopen twice and check ownership, data and transaction IDs.
Permit only documented outcomes for uncertain commits. Distinguish
no-sync, process termination, simulated faults and device-level recovery.

#### Phases 115–116 — operational qualification

Before production promotion, run at least 24 hours of mixed load on the
target filesystem and representative database sizes. Predeclare latency,
memory, disk growth and recovery budgets. Include long readers, remapping,
concurrent writers, repeated restarts and reclamation after reader exit.
Verify Go → Rust → Go on disposable copies of approved representative
data, including backup, restore and rollback. Check logical contents,
sequences, integrity and recovery time. Keep originals untouched.
Require zero unexplained divergence, corruption or sanitizer findings.

#### Phases 117–118 — evidence and decisions

Use the event and dependency matrix in plan.md. Bind every required result
to candidate revision, relevant input digests (including harness, policy
and model), platform, tools, parameters, seed and log checksum. Validate
before execution and publication. Reuse only explicitly equivalent inputs
with original provenance. Unknown impact requires full verification.

Return FAIL for a demonstrated violation, BLOCKED for missing, stale,
skipped, cancelled, incomplete or untrusted required results, and PASS
only for a complete successful set. FAIL takes precedence. Both non-pass
states must return nonzero. Verify the candidate before tagging, pushing
or publishing. A tag-triggered job cannot substitute for preflight.
Require an additional production decision after operational qualification
and a reversible 24–72 hour canary with monitored integrity, latency,
resource usage and rollback triggers. Never infer readiness from a
different revision or a successful artifact upload.

### Phase 119 — library crate qualification

For boltdb-rs, publication means consumers can resolve the package,
import boltdb and use the supported API from the actual Cargo archive.
Before publication require locked library checks at the declared MSRV and
project toolchain with default and all features, verified cargo package,
archive inventory, and a fresh external consumer for both feature sets.
Exercise create, commit, close, reopen and read without repository fixtures.
Compare public APIs against v0.0.1 including lifetime-sensitive compile
fixtures. Require migration notes and a compatible version decision for
breaking changes. Run cargo publish --locked --dry-run on the clean,
unpublished candidate before any push or upload. A development package
check cannot replace this decision. Production workload and canary checks
belong to consuming deployments and are separate from crate publication.

### T568 — Windows interoperability boundaries

Match bbolt's Windows lock byte at offset u64::MAX on 64-bit Windows.
Require conflict in both engines without denying ordinary data reads,
and reacquisition after close. Retain existing fs4 locking elsewhere.
The selected safe range API uses usize offsets, so 32-bit Windows
cross-engine locking remains unqualified. Compare exact backup bytes
before any writable reopen can grow the Windows file. Reopen both copies
read-only for content validation. Preserve transaction and format contracts.

### Candidate API delta and release policy

For the first candidate after v0.0.1, treat the 0.0.x version boundary as
source breaking. Keep the managed transaction error, generic writer and
receiver-bound views. Check both Cargo feature sets against the published
tag. Record patch-level diagnostics separately from the release decision.
Allow only the documented TxManaged addition and the generic writer change
in the machine-readable diagnostic inventory. Fail on unknown diagnostics,
missing baseline, tool errors or unreviewed API changes. Compile migrated
consumer examples. Do not change the version during verification.

The candidate qualification job runs on explicit dispatch. Require a
successful dispatch on the implementation revision before bumping, and
verify the same revision again on resume. Revalidate the version-only
change and run Cargo publication dry-run before tagging. Deployment
requires site-specific budgets and approved snapshot and canary evidence.

Local publication is a bounded exception for a host without a qualified
dispatch runner: `scripts/release.sh --local` skips only the dispatch
receipt, keeps the tag and diff verification, the strict evidence
validation before and after the bump, and every local gate, and announces
the skipped check on stderr. The default path is unchanged and the
exception is an operator decision recorded in the release notes; it never
turns a local run into a hosted approval.

#### Malformed metadata recovered like bbolt

A strict-mode page read derives its span from the untrusted overflow
field, so the file path must bound the span by the real file before any
allocation and report `Invalid`, exactly like the mapping path. The
on-disk transaction id wraps on the writable path like Go's `txid += 1`;
a wrapped publication may lose the reopen vote to the retained slot and
readers then see the retained snapshot. A recovery commit rewrites exactly
one meta slot, and the retained slot stays byte-identical whatever its
header says, because bbolt validates the meta body and never the inactive
page header. Every persisted crash input replays as a regression.

#### Phase 117 runner boundary

The Linux x86_64 proof installer and the Apple Silicon VM launcher require
different hosts. Keep the Linux proof job and require a second job on the
same commit with fresh, diskless control, Go and Rust guests. A release
dispatch or tag must fail on missing virtualization prerequisites. A cached
native transcript cannot replace a run. Only use isolated release runners
for trusted dispatches and protected tags. No storage or API change.

### Phase 120 — lossless report storage

Track only verify/evidence/verification-report.json.gz. Retain the existing
UTF-8 JSON schema, rows, raw observations and hash validation. Publish the
same bytes as the plain report under the run output directory. Consumers
must decode on demand without a working-tree cache. A missing, corrupt or
truncated archive must block validation even if old raw JSON exists.
Exclude timestamps and source filenames from gzip headers and replace the
archive atomically. No database, crate API, version or history change.

### Phase 121 — correctness and compatibility for the 0.0.2 candidate

Keep the crate pre-beta and defer the version bump to release. Prioritize
durability, snapshot isolation, malformed input handling and bbolt v1.4.0
interoperability. Retain the existing performance budget. Defer tuning until
correctness gates pass. No API, engine or file format changes in this slice.

Require all 299 reference cases with their existing acceptance rules. Keep
paired results separate from per-engine checks for freelist cache reset and
remap with a live reader. Identify derived fault coverage for the skipped
TestOpen_MetaInitWriteError separately. A new difference blocks release.

Compare exact mutation identities independently of terminal colors. Reject
missing, extra or surviving focused mutations. Audit both the crate and fuzz
lockfiles against RustSec during CI qualification. A failed audit or missing
advisory database must block qualification. Retain the full candidate gates
and require a successful dispatch on the final pre-bump commit.

Deny RustSec unsoundness notices even when the audit tool classifies them
as warnings. Disable the development logger's unused
timestamp dependency. Requalify guarded inputs
after dependency changes, including file locking, remap and recovery tests.

For the candidate, raise the memmap2 floor to 0.9.12 and resolve rustix
1.x to 1.1.7 in both lockfiles. Keep tempfile's unaffected rustix 0.38
line. Audit the independently resolved packaged consumer in CI as well,
because library consumers do not inherit this repository's lockfile.

### Phase 122 — nested publication and bounded corruption tests

Preserve bbolt's child-before-parent spill order and all clean ancestors
needed to publish a dirty descendant. Walk each dirty path toward the root
until the first previously collected prefix. That prefix already owns its
ancestor chain. Clone only unique paths. Avoid an arbitrary nesting limit
or a wire format change. Check commit allocation growth when depth doubles.

Exercise a deep reader across rollback and a committed remap with both
Shuttle schedulers. Check old and new generations, sibling contents and
reopened state. Keep sparse-file and extreme depth checks in time-limited
subprocesses rather than allocating gigabytes per fuzz input. Exercise
multi-page cycles during scans, checking and compaction. In the existing
fuzz targets, vary nested depth and mutate the actual bbolt flags, relative
position and bucket header. Reject invalid mutation spans without writing
outside the target record. Retain existing target identities and replay.

The reader pin witness must run in both debug and optimized builds.
Replace the debug-only environment and file parking protocol with a
thread-local, one-shot test channel in the library test target. Confirm
the exact snapshot-to-pin transition before testing writer exclusion and
resume. Production readers must not consult process environment or files
to execute this test.

For metadata fuzzing, preserve magic, format version, flags and root
sequence. Rewrite only the five requested fields and the FNV-1a checksum
in both slots. A known-good image must survive an identity mutation.

Cover every nonzero u32 page size in the mapped-span Kani harness,
including pages above 4 KiB. Compare the exclusive end and start with a
wider arithmetic oracle and require rejection on overflow.

## Phase 123 — Local recovery and release checks

For v0.0.2, opening an existing image does not certify its page graph.
Start each observation from the same bytes. Record open and view errors,
transaction ID, check findings and bounded visible state. Exercise strict
publication so an inconsistent graph cannot be published. A rejected write
must preserve the prior snapshot on reopen. A successful write must sync,
advance exactly one transaction, retain existing records, expose the new
bucket and pass the structural sweep. Test default mode separately on the
known damaged fixtures. Do not infer automatic repair from an ordinary commit.

Constrain each structured edit to a complete declared table and page span,
including extended freelist counts. No production format or API change.
Track local checks in tasks.md separately from clean candidate evidence.

## Phase 124 — Mutation outcome integrity

Only a test detection counts as caught. Timeouts stay in the viable
denominator and block acceptance. Keep compiler failures and reviewed
equivalent changes visible. Never merge a focused retry into a full
campaign. Preserve original logs for investigating hung traversal and
re-run affected operators against deterministic boundary cases. For
storage tests cover exact capacity, element offsets, page ownership,
branch separators and progress of bounded iteration.

A freshly constructed branch inherits its first child's separator so the
next level can reference the branch. Verify at least two branch levels.
For decoding and encoding, limit each field read or write to its own
element slice. Validate the complete table before allocating decoded
entries. Keep the existing header-only inline bucket and page layout.

Each range-release step either keeps one pinned page and advances its
index or moves one eligible page out by swapping in the unvisited tail.
The number of unvisited pages decreases by one in both cases. Bound the
iteration by the initial pending count and preserve bbolt's swap order,
allocation transaction pairing, and reader pin semantics on both backends.

## Phase 125 — Compiler diagnostics for storage mutations

A compiler exclusion requires cargo-mutants 27.1.0, an exact reviewed
replacement identity in the independent inventory, a matching source
digest, a single failing Cargo build (exit 101), and the expected E0277
for the missing Default implementation on the changed expression.
Any additional compiler error blocks qualification. Test failures,
timeouts, unexplained misses and equivalence decisions remain separate.
Do not add Default to a storage type to satisfy a generated replacement.

#### Phase 126 — independent mutation decisions

SC-032. The production checker currently cannot consume a reviewed
equivalence. Keep both raw misses and the historical budget unchanged.
Limit possible exclusions to the exact two documented NodeArena edits
under cargo-mutants 27.1.0. Pin the source and minimum-key definition.
Require an explicit GitHub approval of the recorded argument on an open
upstream PR whose head is the tested commit. Require a different human
account from the PR author with owner, member or collaborator association.
A generic approval, stale head, dismissal, later change request or missing
review cannot qualify the pair. Record the review URL in the job log.
Exclude only matching misses from the production denominator. Keep P0
coverage nonempty and reject any other miss or timeout. Test both approval
and rejection with fixtures. No storage, API or on-disk changes.

#### Phase 127 — release dispatch recovery and bounded scans

A recovery commit publishes the generation in its parity slot. Require
that slot to classify as metadata. A previously unreadable opposite slot
may remain unreadable only with the same error and unchanged physical
bytes. Preserve the clean database checks, transaction increment, graph,
statistics, visible records and probe-bucket checks. Replay the observed
CI case before campaigns. Bound both performance scans by their seeded
cardinality and verify exhaustion. Both hosted fuzz jobs require nightly
and cargo-fuzz with ASan. Never accept a fallback as hosted evidence.
No change to the storage engine, file format or API.

The key-value, nested bucket and regime reference models must advance
sequence numbers modulo 2^64, including the transition from u64::MAX to
zero. Compare against the observed NextSequence return and persisted state.

#### Phase 128 — split bounds and root ownership

Keep bbolt v1.4.0 node.go semantics with one calculation for the largest
permitted left sibling. Reserve the right sibling's minimum first using
saturating subtraction. Split only when the remaining capacity exceeds
the left minimum and the node does not fit. Use that same capacity to
bound the split index. This preserves the strict threshold for zero,
four and five entries without computing a separate doubled constant.

After rebalance's fill check, delegate a root directly to collapse_root,
which already owns leaf and cardinality checks. A leaf or a branch with
other than one entry must not materialize or free a page. A single-child
branch propagates materialization errors and frees its child exactly once
after a successful collapse. No change to public API, data format,
transaction publication or ownership policy.

Keep the original two unresolved mutation results in the historical
record. No waiver, score transfer or equivalence approval is granted.
Re-inventory the complete new tree. Require a test failure for every
viable P0 replacement, including both sides of the split threshold,
root eligibility and forward traversal across leaves. Revalidate compiler
diagnostics against the changed sources and retain the full timeout gate.

Hosted compiler diagnostics can contain ANSI SGR codes even when the
JSON assignment contains plain names. Ignore SGR styling only while
matching the reviewed compiler diagnostic. Preserve original logs,
hashes, line and replacement checks. Additional or unrelated colored
diagnostics must still invalidate the exclusion.

#### Phase 129 — distinguish tool output from review

Fuzz and Kani markers describe automated executions. Do not stamp the
repository owner as their reviewer. Permit automated provenance only on
run markers, require evidence paths and disallow reviewer fields there.
Keep human and LLM-assisted provenance requirements for conversion and
formal ledgers. Preserve historical markers and the separate requirement
for human review of the implementation and conversion mappings (T580).
Record the actual nightly compiler for an ASan run, keep hosted artifacts
separate from checked-in markers and run persisted regressions in lint.

### Phase 130 — B+tree branch ownership and separator verification

A branch inode is a pair consisting of its separator key and its child
page ID. This ordered sequence is distinct from the possibly sparse,
out-of-order cache of materialized child handles. In bbolt v1.4.0
node.go, splitTwo reserves at least two entries on each side, rebalance
chooses a neighbour by separator order and del removes the entire right
inode. The old Verus parent model deleted a key but retained its page
ID. Checking sorted keys alone could accept that model. The two-key
BoltBtree abstraction also omits the leftmost separator.

Require a proof that a split of more than four entries leaves both
minimums, an adjacent merge preserves order given ordered disjoint
ranges, and parent deletion removes the matching pair and leaves every
other pair in place relative to its neighbours. A missing key must
leave the parent unchanged. Prove the lower bound with the bbolt loop
including its exhausted-loop result. Do not assume a sorted result.

At publication every nonempty child, including the leftmost, must be
routed by its own minimum key and page ID. Check multiple siblings,
empty removal, first-key replacement, merge, singleton root collapse
and changed cache order. Require clean TLC runs, individual defective
variants, corresponding Rust checks on the production arena and
persisted trees, and comparison with the pinned Go implementation.
Keep the existing commit and reader models. This slice changes no API,
allocation policy or disk format.

For the production split index, use Kani to compare every uniform leaf
length through seven entries and every threshold through 255 bytes
with the closed-form number of entries that fit, subject to bbolt's
minimum and exhausted-loop rule. For a singleton branch, preserve the
child record, invalidate its handle and release its original page once.
This bound complements the unbounded sequence lemmas in Verus.

Require an executable negative control for each BoltBranch defect.
Run the unchanged Rust test before and after each set of isolated edits.
Only the named test failing at the expected assertion counts as detection.
Missing tests, compilation failures, timeouts and unrelated panics block
the check. Keep fault edits out of the library and out of mutation scores.

### Phase 131 — bbolt fill thresholds on deletion

The reference at 0d51685 uses different rules in node.splitTwo and
node.rebalance. Clamp the split fill to [0.1, 1.0]. For rebalancing use
the transaction-local fill directly. For positive finite page budgets
representable in the reference integer type, truncating half the product
gives the same threshold as Go integer division after truncation. Preserve
the separate minimum-key test, root handling, transaction-local aliases,
and default 0.5. This corrects the prior assumption of one clamp for
both operations. It changes the layout of some future delete commits.
Existing bytes, API signatures and the split policy remain compatible.

A 4096-byte Go fixture with 600 five-byte keys and 64-byte values has
23 records in the first leaf. Deleting the first 21 leaves 186 bytes.
At fill 0.05 the reference threshold is 102 and the leaf survives.
Clamping prematurely sets it to 204 and causes an extra merge. Compare
both engines on copies of the same image, including the equality boundary,
the clamped split controls, exact survivor values, Go Check and page
statistics after reopen. Exercise above-maximum fill on the arena too.

Bind the raw page budget to a numeric BoltRebalance invariant. Compare
the production condition with twice the serialized size and the minimum
entry count, including cases just above and below the byte boundary.
Require the ClampRebalance defect to violate that invariant and the
same edit in the disposable Rust copy to fail the Go comparison.

### Phase 132 — native recovery on isolated release runners

The current hosted macOS runner cannot provide the virtualization
prerequisites for Phase 117. Keep the dedicated Apple Silicon path and
add a Linux x86_64 path using hardware KVM. Use a fresh Ubuntu runner
by default, with an explicit runner label for a dedicated host. Never
register the developer machine or attach a host drive. Missing hardware,
guest image, build input, guest completion or observations must block
the job. Do not substitute a container, a software emulator or saved
output for a guest.

Both hosts build the pinned reference, identical test overlays and
Linux binaries for the guest architecture. Run control, Go and Rust in
separate diskless guests, each with 3 vCPUs and 5 GiB RAM. On Linux run
serially to bound memory. No host device, network, shared filesystem or
persistent guest disk is allowed. Retain the existing test durations,
19 named passes per guest and all paired observations. Check runner
selection and negative cases locally and require actual guest results
on the candidate dispatch. No change to the crate, file format or API.

### Phase 133 — machine-checked B+tree proof scope

The Kani split harness, its inventory and the coverage ledger described
three different domains. Require the inventory and bounded frontier to
agree with the production harness on both axes. Retain the T210 entry
for its scope limit and link it to the current frontier. List the
production proofs and model checks separately from the sequence lemmas.
Cross-check the same finite split domain against the production helper
in ordinary Rust tests, including exhaustion and equality at the byte
threshold. Keep the checked ranges out of secondary documentation.
Changes to the proof inventory must invalidate affected evidence even
when the library and disk format are unchanged.

### Phase 134 — comparable single-edit timings

ED8 limits the wall time of an edit with twenty buckets relative to
five on the same host. Two sequential batches and unrelated minima
made a single fast sync in either batch decide the result. Twelve
order-reversed trials with four pages and five writes on both sides
produced ratios of minima from 0.78 to 1.48. An unusually fast edit in
the larger database can also mask a sustained slowdown.

Run the same two warmups and nineteen timed, durable edits on each
database. Interleave them and alternate which database goes first.
Compare median wall times under the existing 20% bound and 2 ms floor.
Check page counts and writes for each measured pair, verify untouched
root IDs, record values and the reopened edit. Require deterministic
controls for a single fast sample, equality and a sustained regression.
Keep sync enabled, the sample count fixed and every failure visible.
This changes the measurement only. Preserve the original baseline file,
storage implementation, file format and public API.
