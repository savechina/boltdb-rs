# Phase 52 local release review

Historical observations only. The build directory was cleared during Phase 53.
See the [current release decision](phase53-release.md) for subsequent runs.

The candidate remains blocked. This review records local observations for
bbolt v1.4.0 at `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb` on macOS arm64.
Only independently regenerated, revision-bound evidence may close FR-069.

## Why earlier checks missed these defects

The original transaction model treated completion as a single operation.
It could not distinguish the callback, a cloned handle and the manager.
The tree model's release check protected only a root. It could not detect a
reused child of a still-pinned generation. The namespace was absent, and the
lock release transition required the lock set to change and remain unchanged
at the same time. A passing bounded run could therefore coexist with these
Rust failures.

| Observed failure | Repair | Regression or control |
|---|---|---|
| A bucket value or cursor entry escaped a dropped handle | Tie public borrows to their owner. Keep the page pin and file lease through the last handle | Compile failures, forced writes after close, conflicting open |
| A clone finished a managed write before callback failure | Share manager authority in RawTx | View, update, batch and bucket tests, BoltRecovery |
| Dropped write or failed fsync left live pages marked free | Roll back staged frees after spill restoration and rebuild even an empty cache | Both freelist backends, retry and reopen, BoltRecovery |
| Moving c out of p/m then deleting p freed c's page | Resolve staged child roots during recursive deletion | Go previously reported `page 4: reachable freed`. Recheck after reuse, BoltNamespace |
| CopyFile added 4096 bytes for a top-level leaf | Use the same inline rule for all named buckets | 1024-byte limit, adjacent size and rollback/reopen tests, whole-file replay |
| A full queue could lose a group before its trigger fired | Take the group while holding the queue mutex, execute outside it | Capacity change, concurrent stress, BoltBatch |

The [model bounds](../../../verify/specs/README.md) limit these findings.
TLC checks the transition systems. A Rust implementation still needs the
paired regression tests. Kani's bounded checks treat atomics sequentially.
Verus checks selected codec properties. Neither establishes all interleavings
or all durable states of the engine.

## Blocking findings

1. The reference ledger has 299 rows. The 14 concrete examples can run
   against both engines. The remaining 263 tests, 9 benchmarks and 13 module
   boundaries need executable input adapters and observations. A reference
   call name and line number do not supply its operands or expected result.
   When an input is missing, the report records a failure even if both
   suites passed independently.
2. All seven release tests passed on the pre-change revision and again
   with the new release script on that fixture using an offline registry stub. In the modified tree the version commit is created, then the
   recorded report digest fails validation. No evidence commit is created.
   This explains the local two-versus-three count. The original stderr
   alone cannot establish that an earlier run had the same cause.
3. The narrower public borrows and the new managed-transaction error need
   the [0.0.2 migration](../../unsafe.md#migrating-borrowed-reads-002).
   Retaining a closed handle may delay page reuse and file reopening.

Do not refresh old PASS metadata, lower the expected commit count, or
retry publication to resolve the blocked checks. Regenerate the evidence
on the final clean implementation revision and rerun both test profiles.

## Verification scope

- The clean isolated report ran every named Rust target. All 299 rows
  recorded passing Rust targets, yet only 13 semantic-event pairs and one
  byte comparison matched. The blocked set is 256 semantic-event rows,
  23 error-kind rows and 6 file-byte rows. The separate suite-level
  release failures also count against the verdict.
- TLC matched 31 declared outcomes on five models. The twelve new defect
  configurations each reached the intended counterexample. The older
  configurations include deliberately inert controls.
- The initial quick Criterion comparison exceeded the 5% budget on four
  cases during concurrent verification. The longer same-host comparison
  passed all six checks, including the existing logger alias for the
  update benchmark. Reader point lookup measured 1.002 times baseline,
  scan 0.994 times. Other jobs ended during the comparison, so the large
  write improvements should be remeasured on an idle host before making
  performance claims.
## Candidate test gates

| Gate | Local result |
|---|---|
| Default nextest | 633 of 637 passed, zero skipped |
| Surgery nextest | 647 of 651 passed, zero skipped |
| Pinned Go short suite with caching disabled | Passed |
| Differential and property runs | 16 differential seeds, 1024 property cases passed |
| Shuttle | Nine scenarios, 4096 runs each under random and PCT, passed |
| AddressSanitizer fuzz | Ten targets at 256 runs each passed |
| Formatting, Clippy, allowlists, docs and examples | Passed |
| Verus | Passed with four warnings about implications inside quantified assertions |
| Kani | 29 harnesses passed on the final implementation with no skips |

Both nextest profiles have the same three release failures and one
revision guard failure. The clean isolated report retained the three
release failures. No remote release actions ran.

A subsequent run of the repository's quick profile on a new same-host
baseline failed reader/writer churn at 1.1007 times baseline. Retain that
failure independently of the full-sample rerun. No timing result overrides
the correctness or evidence gates.

Full Criterion sampling against that same baseline passed all six
thresholds. Reader/writer churn measured 0.9527 times baseline and the
largest ratio was 1.0363 for ordered scans. The quick-profile artifact
remains failed.
