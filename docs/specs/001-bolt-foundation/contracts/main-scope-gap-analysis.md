# bbolt `main` Scope Gap Analysis (Non-Claim Inventory)

**Status**: Informative boundary record; not a parity claim  
**Oracle for this foundation**: etcd-io/bbolt **v1.4.0** @ `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`  
**Compared snapshot**: etcd-io/bbolt `origin/main` @ `36ef9cea73224e21519e3874e83bac3004097443` (fetched 2026-12-11)

## 1. Purpose

The specification pins bbolt v1.4.0. This document records what changed on
`main` after that pin so no reader mistakes the v1.4.0 compatibility claim for
a claim against bbolt `main`, later releases, or unreleased API. Nothing in
this document is implemented, tested, or claimed by the Rust foundation. A
future main-branch parity effort requires a separate specification with its
own FRs, fixtures, and tests.

Reproduce the public-API delta with:

```sh
git -C /path/to/bbolt grep -hE '^func (\([^)]*\) )?[A-Z][A-Za-z0-9_]*\(' v1.4.0 -- '*.go' \
  | grep -v _test.go | sed -E 's/ \{$//' | sort > /tmp/api-v140.txt
git -C /path/to/bbolt grep -hE '^func (\([^)]*\) )?[A-Z][A-Za-z0-9_]*\(' origin/main -- '*.go' \
  | grep -v _test.go | sed -E 's/ \{$//' | sort > /tmp/api-main.txt
comm -13 /tmp/api-v140.txt /tmp/api-main.txt   # added on main
comm -23 /tmp/api-v140.txt /tmp/api-main.txt   # removed on main
```

## 2. Public API added on `main`

| Symbol | Kind | Status in this foundation |
|---|---|---|
| `Options.MaxSize`, `DB.MaxSize`, `ErrMaxSizeReached`, `DB.growSize` | Data-file size limit and growth policy | Not implemented; out of scope |
| `Options.NoStatistics` | Optional statistics collection | Not implemented; out of scope |
| `(*Page).IsValidPage` | Exported page-validity helper | Not implemented; main-only helper (v1.4.0 `Tx::page` is provided by FR-066e) |
| `(*Pgids).Merge` (pointer receiver) | Receiver change on an exported helper | Not implemented; internal page accounting remains private |
| `(*Bucket).String` | Bucket formatting | Not implemented; main-only diagnostic formatting (v1.4.0 `DB` presentation is provided by FR-066b) |
| `noCopy`, `(*Bucket).Lock/Unlock` | Copy-prevention guard for `Bucket` | Not implemented; Rust ownership makes the value-copy hazard unrepresentable |
| `openBucket`, `bucketContainsBucket`, `sameFile`, `newBucket`, `initializeBucket` | Internal helpers | Not public API; no port obligation |
| `cmd/bbolt bench` command and option structs | CLI surface | Not claimed beyond v1.4.0; the pinned v1.4.0 CLI including `bench` is ported in `examples/bbolt.rs` (FR-068a) |

## 3. Behavior and edge-case changes on `main`

| Change | Main-only test evidence | Status |
|---|---|---|
| Cyclic `MoveBucket` protection (`bucketContainsBucket`) | `TestTx_MoveBucket_Cyclic`, `TestTx_MoveBucket_Cyclic_WithInlineBucket`, `TestTx_MoveBucket_MultipleTimes_Cyclic` | Not claimed; v1.4.0 move semantics remain the oracle |
| Operations after a bucket move in the same transaction | `TestBucket_Write_after_MoveBucket`, `TestBucket_MoveBucket_PreservesSequence` | Not claimed |
| `DeleteBucket` no longer skips child buckets | `d0fa177` | Not claimed; v1.4.0 behavior is pinned |
| `Tx.Check` hardening: fast check, reachable freed overflow, empty branch, writable-transaction discouragement | `TestTx_Check_*`, `TestFindPathsToKey_*`, `TestTx_RecursivelyCheckBucket` | Not claimed; v1.4.0 `Tx::check` is provided by FR-066f, while this main-only hardening is outside scope |
| Meta-page update lock (`tx: add missing lock on meta page update`, #989) | Concurrent meta update paths | Not claimed; the Rust engine has its own documented publication boundary |
| `MaxSize` open/grow rejection and Windows mmap-with-max-size behavior | `TestDB_MaxSize*`, `TestDB_WindowsMMapReadsAndWritesWithMaxSize` | Not claimed |
| Large-object limits moved to `internal/common` (`MaxMapSize`, `MaxAllocSize`); huge-value regression | `TestDB_HugeValue` | Not claimed |
| `Tx.WriteTo` reuses the already-open file when `WriteFlag` is unset | `TestDB_WriteTo_and_Overwrite` | Not claimed |
| Statistics made optional | `NoStatistics` | Not claimed |

## 4. Concurrency edge cases on `main`

- **Meta-page update lock** (`#989`): `main` serializes meta-page updates that
  v1.4.0 could race. The Rust foundation uses a different publication boundary
  (writer serialization plus the mapping write lock); this is an implementation
  difference, not a claimed v1.4.0 behavior change.
- **Bucket copy prevention** (`noCopy`): `main` prevents copying a `Bucket` by
  value. Rust's ownership and `Clone`-only handle model makes the hazard
  unrepresentable, so no API is added.
- **Windows `MaxSize` growth**: `main` added Windows-specific mmap-with-max-size
  tests. The Rust foundation does not claim `MaxSize` at all.
- No new `concurrent_test.go` cases were added between v1.4.0 and the compared
  `main` snapshot; the concurrency-relevant changes are the meta lock and the
  copy guard above.

## 5. Conclusion

- The v1.4.0 corpus (282 entry points: 238 in-scope before Phase 44, with the 44 formerly FR-010-excluded rows ported in Phase 44) remains the only behavioral oracle for this foundation. Phase 43 (CD-12,
  FR-067) adds the 32 non-engine library symbols without changing these
  counts: the Go corpus has no test for them. Phase 44 (CD-15, FR-068) has
  ported all 44 formerly excluded non-library entry points (CLI example,
  `surgery` feature, failpoint and power-loss tests), leaving the matrix at
  282 mapped / 0 excluded.
- None of the `main`-only symbols, behaviors, or tests above is implemented or
  claimed. The 100% v1.4.0 claim explicitly excludes them.
- If main-branch parity becomes a requirement, open a new feature specification
  that adds FRs for `MaxSize`, cyclic move protection, write-after-move,
  `DeleteBucket` descendant behavior, the `Tx.Check` *hardening* items (the
  v1.4.0 `Tx.Check` itself is in scope since CD-10, FR-066f), and the meta-lock
  semantics, with their own fixtures and
  differential tests. Do not fold them into this foundation silently.
