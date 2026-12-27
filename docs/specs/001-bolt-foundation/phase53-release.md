# v0.0.2 release decision

**Hold.** The published baseline is v0.0.1. Use a patch bump only after
the implementation passes the gates below. The lifetime change affects
source compatibility. See [migration](../../unsafe.md#migrating-borrowed-reads-002).
No page conversion is planned.

## Phase 84 local verification on 2026-12-27

The external caller probe resolves the Rust forms of all 241 pinned ledger
rows. It caught a missing public export for DEFAULT_FILL_PERCENT. Public
CheckOptions members are fields. Compilation establishes reachability only.
The five portable recovery comparisons matched after fault injection moved
to per-handle options. The 299-row counts below are from the previous run.
This phase did not repeat native VM capture or the formal toolchains.

Applying the patch to a clean HEAD archive passed locked test compilation,
Clippy in both configurations, nine API tests and five doctests. The isolated
version edit updated both lockfiles and passed locked offline fuzz metadata.
All 24 Python checks passed. Default nextest passed 669/676 with one leaky
child report. All three commit-order tests passed on isolated rerun. Surgery
passed 685/692. The same seven failures block release in both configurations.
Four release tests stop at stale evidence preflight. The ledger reports a
pending row at 248, the Kani marker still records 29 of 30 harnesses, and
the strict validator rejects uncommitted guarded changes. No release marker
was regenerated from local diagnostics.

## Phases 81–83 local verification on 2026-12-27

The pinned v1.4.0 Git tree and the conversion ledger both contain exactly
282 unique (path, entry point) pairs. The 17 additional rows are project
workflows and module boundaries. No upstream entry is excluded.

| Scope | Matched | Different | Missing original observation |
|---|---:|---:|---:|
| Tests | 260 | 2 | 1 |
| Examples | 10 | 0 | 0 |
| Benchmarks | 9 | 0 | 0 |
| Additional workflows and boundaries | 16 | 1 | 0 |
| Total | 295 | 3 | 1 |

All 288 previous matches held. The local full run included both Linux
TestMain probes and matched 290 rows. Five separately executed native
pairs brought the local diagnostic total to 295. The production report
builder now supports the complete capture with BOLTDB_NATIVE_VM=1.
The merged diagnostic is not a clean-revision release report.

### Linux and recovery evidence

- Rows 230 and 242 compare the exact package-qualified dispatch lists,
  disabled root opt-in and non-root denial. The Linux containers received
  no capabilities and no devices.
- Rows 231–233 compare actual file bytes on ext4 and XFS, loss of the
  unsynced file, EIO, and the synced retry after re-enabling writes.
- Rows 243–244 compare six ext4 and six XFS restarts. Both engines
  passed their own graph checks after the kernel drop-writes transition,
  unmount and remount. The paired runs use two deterministic pre-sync
  faults and three ext4 process kills. The original Go control keeps its
  random fault selection. See the [guest procedure](../../../tests/reference/native/README.md).
- Two native runs produced identical paired observations. Removing any
  single file or restart observation failed validation. Changing Rust
  output and removing Go output on copies of the seven new pairs made
  all seven classify as different and missing respectively.
- The portable recovery test used to accept a missing first key with a
  surviving later key. A failing regression exposed this. The checker
  now requires zero or all 20 keys and verifies every surviving value.
  Separate portable schedules compare recovered and retried generations.
- Row 111 has only an upstream pending skip. Both public open hooks
  independently observed EBADF, zero length after failure and 16,384
  bytes after retry. This is supplemental evidence for the intended
  behavior. The original skip remains missing.

### Remaining release conditions

The same three differences described in Phases 66–80 remain in the raw
outputs. A stale freelist cache, earlier unmap error and writer scheduling
are distinct behaviors. None was normalized away. Native Linux evidence
supersedes the earlier environment limitation. It does not establish
all possible device failures or all six failpoint sites on Rust.

Default nextest passed 667/674 and surgery passed 683/690. Both had the
same seven remaining release and verification failures as Phases 66–80.
Formatting, both Clippy configurations and 20 Python checks passed.
The strict validator rejected the dirty guarded tree. Keep v0.0.1 and
follow FR-069 before publishing any evidence or version change.

## Phases 66–80 local verification on 2026-12-27

The candidate stays at v0.0.1. These observations are local diagnostics
against bbolt v1.4.0 at 0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb.
No release marker, version commit or tag was generated.

The full comparison matched **288 of 299** rows, with **three differences**
and **eight missing**. All 248 previous matches held. Changing each of the
40 new Rust outputs on a copy made the comparator detect all 40 differences.
Removing their Go outputs made it report all 40 missing. The original
comparison exited with status 1.

- bbolt-test-164. After empty initialization both freelists enumerate no
  pages. Go's hash map still reports pages 5, 6 and 8 as freed. Rust
  clears membership to protect live pages.
- bbolt-test-235. With unmap failure enabled before opening the DB, the
  pinned Go test fails during open. Rust reports the error at close.
  Both release the lock and reopen with a 4,096-byte page size.
- module-boundary-reader-writer-remap. Within two seconds Go's writer
  waited for the old reader and Rust's writer finished. Rust retains the
  old immutable mapping. Both readers saw the old value and both engines
  exposed the new 1 MiB value after the writer joined.

The eight missing rows are bbolt-test-111, 230–233 and 242–244. The
limitations below apply even though the supplemental Unix check passed.

### Storage repairs

- A 1,024-entry split retained 175,270 inode slots. The first 200,000-entry
  commit was killed. The owning iterator now moves consecutive prefixes,
  retains bounded capacity and preserves payload order, separator keys and
  split counts. The two 200,000-entry commits finished on both engines.
- After an injected resize failure, a 10,000-record retry left 2,609,152
  bytes in Rust and 4,194,304 in Go. Reserving a spare page on a rising
  high-water mark fixed the byte comparison. The snapshot still ends at
  the logical high-water mark.
- Ten million inserts produced 2,147,483,648 bytes in Rust before correcting
  large-file allocation. Both engines now produced 1,536,778,240 bytes,
  unchanged by reopen and a small update.
- Before cursor deletion, both trees had 8,192,000 records, 130,031 leaves,
  2,096 branches and six pending pages. The first Rust run retained one
  physical leaf after deleting all records. A parent merge could move an
  unvisited subtree into an already visited sibling. The arena now records
  a postorder traversal before mutations and checks each handle generation.
  The small regression also checks the pinned reader and bucket sequence.
  Both engines now produced a 16-byte inline leaf, 132,134 free pages
  on reopen and zero pending pages.

### Scope of the new comparisons

- Eight seeded corpora replay 118,000 operations per engine. Ordered maps
  check Rust answers and state. Independent Go and Rust observations are
  compared by digest at each checkpoint. Metadata recovery separately
  checks 20,000 read-only mutations and source immutability.
- Concurrent checks use deterministic operation counts for 1, 10, 50, 100
  and 200 workers. Ten long readers span 100 updates in each freelist mode.
  Fifty writer rounds produce 250 independently reopened copies. This
  schedule does not exhaust thread interleavings.
- The quick_test.go TestMain uses an explicit seed and the pinned generator.
  Its flag values and ordered inventories cover only that package. The
  million-bucket benchmark uses a single lookup iteration for semantic
  comparison. It supplies no latency or throughput claim.
- Go fault injection uses a disposable archive. The issue 72 observer
  changes the caller's buffer at the existing beforeBucketPut hook. The
  Rust test changes it after the put borrow ends. The ordered contents
  match after further splits. A failed metadata write also preserves the
  same six persisted free IDs on both sides.

### Release checks

The pinned Go short suite for the root and internal packages passed with
verification enabled and the array freelist. All 30 Rust interop tests
and all 30 bounded Kani harnesses passed locally. All six performance
budget checks passed against the saved same-host v0.0.1 zero-copy-v1
baseline with a 5% regression limit. Five workloads were measured because
put_path_discard_logger uses the update_commit sample. These local
measurements do not replace the clean revision performance profile.

Default nextest passed 665 of 672. Surgery passed 681 of 688. There were
no skipped tests or leaked processes. The same seven failures remain in
each profile. Four release tests fail the evidence preflight before the
simulated push. The other three report pending conversion rows 248 and
266, an older 29-harness marker for the 30-harness manifest and a dirty
guarded source tree. The manifest is bound to an earlier implementation.
Retain the FR-069 implementation and evidence boundaries.

### Limits

- TestOpen_MetaInitWriteError is a pending upstream skip. The separate Unix
  regression returns a read-only descriptor from both public open hooks,
  compares EBADF and file length, and retries successfully. The mined row
  remains missing until its reference mapping is resolved.
- The dmflakey and robustness packages need an isolated privileged Linux
  environment with device mapper, ext4 and XFS. Neither the local Docker
  endpoint nor the OrbStack endpoint was available on this macOS host.
- The 11 bounded TLC configurations matched 54 declared outcomes. There
  were 11 clean runs, 39 named counterexamples and four inert controls.
  BoltSplit accounts for abstract slots, BoltGrowth covers small capacity
  classes, and BoltRebalance models moved descendants. The real allocator,
  filesystem, scheduler and Rust ownership are outside these abstractions.
- Formatting, both Clippy profiles, rustdoc with warnings denied, five doc
  tests, the allowlists, examples, dependency audit, Verus (four warnings)
  and the v0.0.1 cross-version smoke passed. Ten local ASan fuzz targets ran
  256 executions each at seed 20261208 in an isolated source snapshot.

## Phases 62–65 local verification on 2026-12-27

The pinned bbolt v1.4.0 run matched **248 of 299** rows. The previous 234
matches were retained. Fifty pairs are missing and the bbolt-test-164
cache discrepancy is unchanged. The comparator returned status 1. Each
of the 14 new matches failed comparison when its Rust output was changed
and was classified as missing when the Go observation was removed.

| New coverage | Evidence |
| --- | --- |
| 193–196 | 100 concurrent files with 100 commits each and ordered keys after reopen. Ten moves with before, after and reopened contents. Cross-file and cross-transaction errors. |
| 188–192, 245–246 | Identical input files on independent copies. Metadata reversion, record and bucket paths, complete ordered page diagnostics, healthy siblings and a nested subtree. |
| Export | Full WriteTo and CopyFile bytes at txids 2 and 3, then reopen and read. |
| Recovery | Corrupt each metadata slot in turn, compare the selected generation and value and verify no writes on read-only reopen. |
| Locking | Independent Go and Rust processes opening a locked file with a 50 ms timeout, followed by successful opens after release. |

The original Rust export of transaction 3 differed at byte offset 64.
Ordering by transaction parity selected the older metadata for physical
page zero. Exports now encode the pinned generation there and the prior
transaction ID on page one. Live commits continue to write the inactive
slot. The page checks exercise both engines on files generated by bbolt.
They do not establish parity of independent page allocation strategies.

| Remaining evidence | Count | Reference rows |
| --- | ---: | --- |
| Allocation, buckets and concurrent access | 10 | 001, 009, 015, 039–041, 046, 050, 079–080 |
| Database operations | 5 | 109, 111, 120, 133–134 |
| Page helpers and quick-test initialization | 5 | 149–152, 203 |
| Fault injection, device mapper and filesystem recovery | 15 | 230–244 |
| Transactions and memory locking | 5 | 274, 279–282 |
| Functional module boundaries | 10 | ordered model, eight fuzz workloads and reader/writer remap |

### Gate results

All 47 TLC runs matched their declared outcomes. The clean BoltProbe run
visited 3,816 states. ExportByParity violated SnapshotOrder as expected.
The eight bounded models do not prove Rust implementation equivalence.
Verus passed with four warnings. Formatting, both Clippy profiles, docs,
doc tests, allowlists, the twelve comparator tests and the v0.0.1 file
upgrade smoke check passed.

With six nextest workers, the default run passed 651/658 and surgery passed
666/673. Neither run skipped tests or reported leaks. Four release tests
failed on stale preflight evidence. The other three failures concern pending
ledger entries, the guarded worktree and the Kani proof count. Strict
validation rejected the dirty tree. Kani, fuzz and performance evidence must
still be regenerated for the candidate under FR-069. No local observation
was promoted to a release pass.

## Phases 59–61 local verification

The pinned v1.4.0 comparison matched **234 of 299** rows. Every previous
match was retained. The remaining 64 missing pairs and the cache difference
in bbolt-test-164 keep the release blocked. The comparison exited with status
1 as required for incomplete coverage.

| Phase | New observations | Matched | Missing | Different |
| --- | --- | ---: | ---: | ---: |
| 59 | Node order, page decode, full 4096-byte write and three split cases | 220 | 78 | 1 |
| 60 | Four batch cases and three 1000-key workloads | 227 | 71 | 1 |
| 61 | Concurrent open, pinned read, pending close, unmap and preload | 234 | 64 | 1 |

| Remaining evidence | Count | Reference rows |
| --- | ---: | --- |
| Allocation, buckets and concurrent access | 10 | 001, 009, 015, 039–041, 046, 050, 079–080 |
| Database operations | 5 | 109, 111, 120, 133–134 |
| Page helpers, surgery and page checks | 9 | 149–152, 188–192 |
| Multiple databases, moves and quick checks | 5 | 193–196, 203 |
| Fault injection, device mapper and filesystem recovery | 15 | 230–244 |
| Transactions and memory locking | 7 | 245–246, 274, 279–282 |
| Functional module boundaries | 13 | all `module-boundary-*` entries |

Two regressions reproduced incorrect error delivery and lost peer results
when a callback panicked. The grouped attempt now rolls back and transfers
the callback to its submitter for the solo update. The tests cover captured
state, the solo error, panic payload, rollback and the peer commit. The
benchmark rows compare stored records, deletion and rollback for one
iteration per strategy. They establish no throughput guarantee.

All 46 TLC outcomes matched across eight configurations. The clean BoltBatch
run explored 1,534 distinct states. WrongRetryOwner violated RetryOwnership
as expected. The model abstracts rollback and callback code. Runtime tests
exercise both. The strict validator rejected the dirty guarded tree. Kani,
fuzz and performance results below predate this batch change.

### Local checks on 2026-12-26

The separate nextest runs passed 647/654 default and 661/668 with surgery,
with zero skips. The same four release tests failed during stale evidence
preflight and three evidence contracts failed on ledger freshness, the
guarded tree and the Kani marker. Default reported one leak warning and
surgery reported none. Earlier concurrent runs flagged two other child
helpers. The three helpers passed ten repetitions each at two threads
without warnings. The cause of the intermittent warnings remains open.

Formatting, both Clippy configurations, Rust documentation and doc tests,
both allowlists, comment checks, file upgrade smoke, Verus (four warnings)
and nine comparator tests passed. Local negative controls changed one Rust
observation per new row and then removed the Go side. All twenty changes
and twenty omissions were detected, including a single changed byte at
the end of the serialized leaf page.

## Phases 57–58 local verification

The pinned local run observed both engines for 215 of 299 rows. Of these,
214 matched and one differed. The 84 absent pairs still block release.
The new observations cover 35 internal freelist cases and four statistics
cases. These are deterministic semantic comparisons. The large release
inputs exercise up to 10 million IDs and measure output, not throughput.

**Open difference — bbolt-test-164**. After the hashmap reads pages 5, 6
and 8 and receives an empty list, both engines enumerate zero free pages.
In bbolt v1.4.0, `hashMap.Init` returns before `reindex`, so `Freed` still
reports the three pages. Rust rebuilds the cache, preserving pending entries
and clearing stale ones. Retaining stale IDs would undermine rollback
recovery. The comparison retains this difference in the raw observations.
The reference test checks enumeration, while the extra probe checks cache
membership. See [the rollback analysis](phase52-review.md).

| Missing paired evidence | Count | Reference row numbers |
| --- | ---: | --- |
| Allocation, buckets and concurrent access | 10 | 001, 009, 015, 039–041, 046, 050, 079–080 |
| Database operations and internal state | 19 | 100, 109, 111, 113, 120, 122–123, 133–134, 136–140, 144–148 |
| Page helpers, surgery and page checks | 9 | 149–152, 188–192 |
| Multiple databases, moves, nodes and quick checks | 11 | 193–203 |
| Fault injection, device mapper and filesystem recovery | 15 | 230–244 |
| Transactions and memory locking | 7 | 245–246, 274, 279–282 |
| Functional module boundaries | 13 | all `module-boundary-*` entries |

All 45 TLC outcomes matched across eight configurations, with eight clean
runs, 33 expected invariant violations and four inert controls. BoltFreelist
reached 1,920 states. Rust replayed its 640 input combinations on each of
two backends. The separate Kani check covered arbitrary u64 reader gaps.
Neither check proves the entire database correct or resolves the observed
reference difference.

### Local gates on 2026-12-26

The skip-free Kani runner completed all 30 declared proofs. Verus exited
successfully with four warnings. The isolated fuzz run passed ten targets
with AddressSanitizer, seed 20261208 and a budget of 256 runs per target.
All targets recorded oracle checks. Seven recorded model comparison.
The file-upgrade smoke test passed across v0.0.1, the candidate and Go.
Formatting, both Clippy configurations, the two allowlists, documentation
checks and comparator tests passed.

The default nextest run passed 642 of 649 tests. With surgery enabled,
656 of 663 passed. Neither final run skipped tests or reported leaks.
Both failed the same four release tests and three evidence checks.
The release preflight rejects older evidence before the simulated push.
The guarded tree is dirty, ledger rows 248 and 266 remain pending and
the previous Kani marker records 29 proofs. Do not promote local results
to release evidence. Follow FR-069 after resolving the compatibility gaps.
The CLI tests now coordinate execution and rebuilds with shared and exclusive
locks. Both missing-executable failures disappeared on the final runs.

## Phase 56 bounded verification

The 2026-12-26 local TLC run matched all 40 declared outcomes. Seven clean
runs reached the following numbers of distinct states. Twenty-nine injected
faults violated their named invariants. Four inert controls stayed clean.

| Configuration | Distinct states |
| --- | ---: |
| BoltCommit | 357,360 |
| BoltBtree | 6,113,148 |
| BoltRecovery | 27 |
| BoltNamespace | 21 |
| BoltBatch | 538 |
| BoltProbe | 3,816 |
| BoltCursor | 6,536 |

The earlier parity rule could overwrite the only valid metadata copy.
Both publication models now check alternating physical slots starting
from either slot. The probe and cursor models cover previously omitted
transitions. [Model scope and limits](../../../verify/specs/README.md)
describe the bounded assumptions. Two targeted Kani harnesses passed
for slot selection and length arithmetic. Verus exited successfully with
four warnings. The full Kani and fuzz gates remain open.

Both complete profiles failed the same six report consumers. Default
passed 636 of 642. Surgery passed 650 of 656. A process leak warning
for `go_reads_rust_copy_file` did not recur in three isolated runs.
The cross-version smoke test passed.

The isolated candidate passed all six same-host budget labels on a
full Criterion rerun with the saved v0.0.1 baseline. The current Rust
source, benchmarks and other guarded performance inputs matched the
measured snapshot. No release marker was promoted.

| Current measurement | Candidate / v0.0.1 |
| --- | ---: |
| Point lookup | 0.8960 |
| Ordered scan | 0.6253 |
| Update commit and its logger alias | 0.9543 |
| Remap churn | 0.8433 |
| Reader/writer churn | 0.8111 |

## Phase 55 local replay

The isolated bbolt v1.4.0 report recorded 176 matches from 299 rows.
The 36 new matches cover file opens, bucket and cursor behavior, rollback
and failed exports. The 123 missing outputs still block release.

| Comparator | Equal | Different | Missing |
| --- | ---: | ---: | ---: |
| Semantic events | 151 | 0 | 120 |
| Error kinds | 19 | 0 | 2 |
| Complete file bytes | 6 | 0 | 1 |

The 128 KiB reopen regression exposed the previous 64 KiB discovery limit.
The paired size sweep reaches 16 MiB. Quick-check replay uses five batches,
seed 55 and a 32-item limit. Failed exports check the injected error and
the accepted prefix, then compare a complete retry. The report predates
the Phase 56 model changes and cannot serve as release evidence.

## Phase 54 local replay

The callback and rollback probes added 20 matches. Rows 248 and 266 now
compare successful events. Both remain pending in the working ledger
until fresh evidence is produced. The prior manifest still binds the old
datasets. Strict validation checks the source revision first, then the
dataset hashes. The release command checks evidence before changing
the version. A regression test checks
that rejection preserves the version, HEAD and tags.

The local paired run on 2026-12-26 used bbolt v1.4.0 at
`0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`.

| Comparator | Equal | Different | Missing |
| --- | ---: | ---: | ---: |
| Semantic events | 120 | 0 | 151 |
| Error kinds | 17 | 0 | 4 |
| Complete file bytes | 3 | 0 | 4 |
| Total | 140 | 0 | 159 |

These counts describe matched observations only. The release report also
requires each named Rust target and the Go and interop suites to pass.
A representative workflow can omit paths in the original test. In particular,
the deterministic simulation checks valid reads and compares reopened state,
with sync disabled on both sides. It does not establish crash durability.
The CLI benchmark compares observed phases and exit code. The performance
budget is a separate gate.

## Phase 53 baseline

The Go short suite and the 24 bidirectional interop tests passed locally.
The upgrade smoke test passed with a nested bucket, a persisted sequence
and a 16 KiB value. The released and candidate clients alternated writes.
Go checked the file after each write and added a key that both Rust clients
then read. This is one migration scenario.

Default passed 633/638 and surgery passed 647/652 with zero skipped.
Both failed the same four release workflow tests and the revision guard.
A concurrent run also exceeded the commit-cost timing threshold and
reported a logger child process leak. Neither recurred in the standalone
surgery run. The release command rejected the old digest before the
injected push failure could run. Resume now validates evidence before
publishing, which also blocks a tagged fixture with stale evidence.
The release script passed seven orchestration tests on a historical fixture.
That control does not validate the candidate.

## Earlier model and performance results

TLC matched 31 configured outcomes, including 22 expected violations.
The extended Kani leaf-span harness passed. The other proofs, fuzz and
extended scheduling results from Phase 52 predate the final Rust changes.
The cursor changes preserve the abstract movement transition. The checked
Rust code moves within an immutable leaf without copying the descent path
and uses the validated count for slot decoding. A malformed slot still
goes through checked offset arithmetic, span bounds and flag validation.

Against the v0.0.1 tag on this host, quick sampling passed all six budget
labels. Full sampling exceeded the 1.05 limit in four labels. Disk space
fell below 1 GiB during the run. Keep the failed result until the I/O
paths have been measured under controlled conditions.

| Full Criterion measurement | Candidate / v0.0.1 |
| --- | ---: |
| Point lookup | 0.8642 |
| Ordered scan | 0.6146 |
| Update commit | 1.1469 |
| Remap churn | 2.1264 |
| Reader/writer churn | 1.2783 |

The logger label reuses the update measurement. There are five independent
timings. Both scan probes visited the same 1,000 ordered keys. The final
mean fell from 12.81 to 7.87 microseconds. Quick evidence alone cannot
clear the failed full budget.

## Conditions for release

1. Translate the remaining pinned inputs and compare independently emitted
   results. Prioritize transaction failure, page ownership, freelist reuse,
   stale readers, corrupt metadata, truncated copies and restart behavior.
   Both generators now use the same explicit comparator mapping.
   `TestTx_ForEach_NoError` and `TestTx_Check_ReadOnly` compare successful
   events. Check new mappings against the Go test body.
2. Require all 299 rows to match. Preserve raw bytes for byte comparisons
   and error identity for negative cases. Include cross-version file checks,
   bidirectional Go reads and writes, and both freelist modes. Exercise
   injected faults independently of normal reopen.
3. Confirm the bounded TLC models and their negative controls, Kani, Verus,
   deterministic scheduling, fuzz targets and controlled performance budget
   against the guarded inputs. Model success alone cannot establish the Rust
   implementation or the persistence behavior of a particular filesystem.
4. Generate fresh evidence from a clean implementation revision under FR-069.
   Run both complete profiles after report generation, including every release
   and freshness test. Require strict validation with fuzz evidence, formatting,
   Clippy, docs, examples and allowlist checks. Preserve the evidence-only
   commit boundary. Never relabel old PASS results.
5. Verify the 0.0.1 to 0.0.2 bump, notes, evidence commit and tag in an
   isolated repository. Exercise interrupted pushes and registry retries
   without duplicating commits. A dry run alone cannot authorize publication.

See [local commands](../../../scripts/README.md#local-release-diagnostics).
