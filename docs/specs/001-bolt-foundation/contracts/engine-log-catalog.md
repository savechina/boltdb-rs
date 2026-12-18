# Engine diagnostics catalog (FR-067c, CD-14)

Reference: etcd-io/bbolt `v1.4.0` (`0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`). Every log
site of the pinned oracle, in reference order, with the level and format string the Rust port
MUST emit through the single dispatch helper (`src/logger.rs`: installed logger, otherwise the
`log` facade at `target: "boltdb"`). The oracle `log` mode of `tests/go/interop/main.go`
(T375) reproduces the sites marked ✓ in the evidence column; the remaining sites are covered by
Rust recording-logger tests with the reference text. `%q` of byte keys uses
`go_quote_bytes`; `runtime.GOOS`/`GOARCH` use `go_os()`/`go_arch()`.

## `db.go`

| Reference | Level | Go format string | Rust owner (T372) | Evidence |
|---|---|---|---|---|
| `db.go:208` | Info | `Opening db file (%s) with mode %s and with options: %s` | `DB::open_with` start (mode via `file_mode_string`, options via `options_go_string`) | ✓ oracle |
| `db.go:211` | Error | `Opening bbolt db (%s) failed: %v` | `DB::open_with` failure | ✓ oracle |
| `db.go:213` | Info | `Opening bbolt db (%s) successfully` | `DB::open_with` success | ✓ oracle |
| `db.go:236` | Error | `failed to open db file (%s): %v` | `RawDB::new` open step | ✓ oracle |
| `db.go:250` | Error | `failed to lock db file (%s), readonly: %t, error: %v` | `RawDB::new` lock step | ✓ oracle |
| `db.go:265` | Error | `failed to get db file's stats (%s): %v` | `RawDB::new` size step | recording test |
| `db.go:272` | Error | `failed to initialize db file (%s): %v` | `RawDB::new` init step | recording test |
| `db.go:279` | Error | `failed to get page size from db file (%s): %v` | `discover_meta` failure | recording test |
| `db.go:294` | Error | `failed to map db file (%s): %v` | mapping construction failure | recording test |
| `db.go:314` | Error | `starting readwrite transaction failed: %v` | initial writable transaction failure | recording test |
| `db.go:459` | Error | `getting file size failed: %w` | `mmap` size step | recording test |
| `db.go:468` | Error | `getting map size failed: %w` | `mmap` map-size step | recording test |
| `db.go:493` | Error | `[GOOS: %s, GOARCH: %s] mmap failed, size: %d, error: %v` | `mmap` failure (`go_os`/`go_arch`) | failpoint test |
| `db.go:524` | Error | `both meta pages are invalid, meta0: %v, meta1: %v` | `discover_meta` invalid-metas branch | recording test |
| `db.go:547` | Error | `[GOOS: %s, GOARCH: %s] munmap failed, db.datasz: %d, error: %v` | — (CD-13 deviation: `memmap2` unmaps in `Drop` without a `Result`) | not observable |
| `db.go:595` | Error | `[GOOS: %s, GOARCH: %s] munlock failed, fileSize: %d, db.datasz: %d, error: %v` | `munlock` at close | failpoint test |
| `db.go:605` | Error | `[GOOS: %s, GOARCH: %s] mlock failed, fileSize: %d, db.datasz: %d, error: %v` | `mlock` at open and remap | failpoint test |
| `db.go:656` | Error | `writeAt failed: %w` | data write failure | failpoint test |
| `db.go:660` | Error | `[GOOS: %s, GOARCH: %s] fdatasync failed: %w` | data sync failure | failpoint test |
| `db.go:745` | Debug | `Starting a new transaction [writable: %t]` | `DB::begin` start | ✓ oracle |
| `db.go:748` | Error | `Starting a new transaction [writable: %t] failed: %v` | `DB::begin` failure | ✓ oracle |
| `db.go:750` | Debug | `Starting a new transaction [writable: %t] successfully` | `DB::begin` success | ✓ oracle |
| `db.go:1083` | Debug | `Syncing bbolt db (%s)` passed to `Debug` (Sprint) — the literal line is `Syncing bbolt db (%s)<path>` | `DB::sync` start (reproduced literally) | ✓ oracle |
| `db.go:1086` | Error | `[GOOS: %s, GOARCH: %s] syncing bbolt db (%s) failed: %v` | `DB::sync` failure | recording test |
| `db.go:1088` | Debug | `Syncing bbolt db (%s) successfully` | `DB::sync` success | ✓ oracle |
| `db.go:1186` | Error | `getting file size failed: %w` | `grow` size step | recording test |
| `db.go:1208` | Error | `[GOOS: %s, GOARCH: %s] truncating file failed, size: %d, db.datasz: %d, error: %v` | `grow` truncate step | failpoint test |
| `db.go:1213` | Error | `[GOOS: %s, GOARCH: %s] syncing file failed, db.datasz: %d, error: %v` | `grow` sync step | failpoint test |

## `tx.go`

| Reference | Level | Go format string | Rust owner (T372) | Evidence |
|---|---|---|---|---|
| `tx.go:174` | Debug | `Committing transaction %d` | `commit_write` start | ✓ oracle |
| `tx.go:177` | Error | `Committing transaction failed: %v` | `commit_write` failure | ✓ oracle |
| `tx.go:179` | Debug | `Committing transaction %d successfully` | `commit_write` success | ✓ oracle |
| `tx.go:205` | Error | `spilling data onto dirty pages failed: %v` | spill step | recording test |
| `tx.go:222` | Error | `committing freelist failed: %v` | freelist step | recording test |
| `tx.go:236` | Error | `growing db size failed, pgid: %d, pagesize: %d, error: %v` | grow step | failpoint test |
| `tx.go:245` | Error | `writing data failed: %v` | data write step | failpoint test |
| `tx.go:268` | Error | `writeMeta failed: %v` | meta write step | failpoint test |
| `tx.go:463` | Error | `allocating failed, txid: %d, count: %d, error: %v` | `allocate` | recording test |
| `tx.go:504` | Error | `writeAt failed, offset: %d: %w` | page write loop | failpoint test |
| `tx.go:527` | Error | `[GOOS: %s, GOARCH: %s] fdatasync failed: %w` | page sync | failpoint test |
| `tx.go:565` | Error | `writeAt failed, pgid: %d, pageSize: %d, error: %v` | `write_meta` | failpoint test |
| `tx.go:571` | Error | `[GOOS: %s, GOARCH: %s] fdatasync failed: %w` | meta sync | failpoint test |

## `bucket.go`

| Reference | Level | Go format string | Rust owner (T372) | Evidence |
|---|---|---|---|---|
| `bucket.go:150/153/155` | Debug/Error/Debug | `Creating bucket %q` / `Creating bucket %q failed: %v` / `Creating bucket %q successfully` | `Tx::create_bucket` | ✓ oracle |
| `bucket.go:207/210/212` | Debug/Error/Debug | `Creating bucket if not exist %q` / `… failed: %v` / `… successfully` | `Tx::create_bucket_if_not_exists` | ✓ oracle |
| `bucket.go:275/278/280` | Debug/Error/Debug | `Deleting bucket %q` / `… failed: %v` / `… successfully` | `Tx::delete_bucket` | ✓ oracle |
| `bucket.go:339/342/344` | Debug/Error/Debug | `Moving bucket %q` / `… failed: %v` / `… successfully` | `Tx::move_bucket` / `Bucket::move_bucket` | recording test |
| `bucket.go:356` | Error | `The source and target buckets are not in the same db file, source bucket in %s and target bucket in %s` | move precondition | recording test |
| `bucket.go:370` | Error | `An incompatible key %s exists in the source bucket` | move precondition (`%s` of a byte key: raw bytes) | recording test |
| `bucket.go:377` | Error | `The source bucket (%s) and the target bucket (%s) are the same bucket` | move precondition (`%s` of `*Bucket` prints a pointer address; normalized in tests) | recording test |
| `bucket.go:390` | Error | `An incompatible key %s exists in the target bucket` | move precondition | recording test |
| `bucket.go:454/457/459` | Debug/Error/Debug | `Putting key %q` / `… failed: %v` / `… successfully` | `Bucket::put` | ✓ oracle |
| `bucket.go:501/504/506` | Debug/Error/Debug | `Deleting key %q` / `… failed: %v` / `… successfully` | `Bucket::delete` | ✓ oracle |

## Deviations (CD-13/CD-14)

- `munmap failed` (`db.go:547`) cannot be observed through `memmap2`'s infallible drop.
- Timestamps in `DefaultLogger` are UTC; the reference uses local time.
- The engine emits Debug/Info/Warn/Error only; `fatal`/`panic` are user-invoked `DefaultLogger` methods.
- OS-error `%v` text is compared after normalizing Go's `open <path>: ` prefix and Rust's ` (os error N)` suffix (Session 2026-12-18b).
