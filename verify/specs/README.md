# verify/specs/

`BoltCommon.tla`, `BoltCommit.tla`, and `BoltBtree.tla` are coupled finite TLA+
models of the boltdb-rs (bbolt v1.4.0) foundation. They check the FR-049 safety
actions and invariants at design level and couple tree state to commits,
freelists, and reader pins; they are not a Go-equivalence proof and do not
replace the pinned Go corpus, Rust tests, or the evidence ledgers.

## What the checks establish

The seventeen configurations have 82 declared runs. Each configuration has
one clean run. Sixty-one runs enable a defect in a model where it must
violate the declared invariant. Four other runs enable tree-only defects
in BoltCommit and must remain clean. These inert controls do not increase
the number of detected defects. There are 57 distinct switches.

| Model | Scope and bounds | Expected counterexamples |
|---|---|---:|
| BoltCommit | Two readers, one handle, 4 pages, txid 0–3, 10 steps | 4 |
| BoltBtree | Two keys, 3 nodes, 2 levels, 4 pages, 12 steps | 8 |
| BoltRecovery | One managed writer and one pinned generation | 9 |
| BoltNamespace | One moved grandchild and three inline sizes | 2 |
| BoltBatch | Four callers, capacities 1 and 2, solo retry ownership | 2 |
| BoltOpen | Empty or initialized file, one failure and a fault-free retry | 3 |
| BoltGrowth | Rising high-water mark, file length up to 18 pages, 8-page chunk | 2 |
| BoltRebalance | Four leaves, two siblings, moving descendants and six byte budgets | 2 |
| BoltBranch | Three leaves, six keys and all six cache orders | 5 |
| BoltSplit | 12 ordered entries, all legal prefix cuts, retained slots | 1 |
| BoltProbe | 512 B through 16 MiB, seven file lengths per size, ranks 0–2, export order | 4 |
| BoltFreelist | All subsets of reader IDs 0–3, one pending page and one unrelated page | 4 |
| BoltBackup | Two concurrent copies sharing a destination | 6 |
| BoltSnapshotExport | Two encodings, sync and preload modes, four chunks | 2 |
| BoltCompact | Five unit records, readable prefix 0–5, batch sizes 0–3 | 3 |
| BoltMappingLifetime | Four generations with last-owner release | 2 |
| BoltCursor | All subsets of six keys, three leaves, 14 targets, three operations | 2 |

The runner checks each configuration has a clean run and each modeled
defect has a named witness. It counts distinct states at completion.
A missing witness, timeout, wrong invariant or incomplete search fails the gate.

### Metadata discovery and publication

BoltSplit counts abstract slots held by completed pages. The Rust regression checks actual Vec capacity and payloads. TLC does not model allocator overhead.

BoltProbe treats validity and generation rank as inputs. A valid first
slot gives the size hint. Otherwise the search doubles the offset. The
old 64 KiB ceiling loses a recoverable 128 KiB page. A header-only length
check can accept a truncated second page. Preferring the first slot can
lose a newer generation. See `tests/platform_parity.rs`, the paired
open cases and `verify/formal/kani/meta_format.rs` for executable checks.

For a selected generation, `SnapshotOrder` checks that the exported
transaction is in slot zero and its predecessor in slot one. The
`ExportByParity` control puts an odd transaction in the wrong slot.
The bounded ranks represent odd and even generations. The model
omits actual page encoding and I/O. The interop test in
`tests/reference/boundaries.rs` compares all bytes for both export APIs.

Both core models start in either slot and record the actual publication
slot in each generation. With `PublishByParity`, generation zero can start
in slot one and generation one can overwrite the same slot. The
`AlternatePublication` invariant catches this even when both writes
would have passed checksum checks. Failure before publication tears the
non-active slot. See `parity_free_meta_recovery_does_not_overwrite_sole_valid_slot`.

### Cursor answers

BoltCursor compares a leaf scan to a lower bound or strict neighbor over
all live keys. `StopAtLeafEnd` misses an answer on a later leaf and
`StopAtEmpty` misses a neighbor beyond a deleted leaf. Both have dynamic
regressions in `tests/cursor_contract.rs`. This model checks one answer
at a time. The paired cursor cases exercise repeated movement and mutation.

### Freelist reload and reader gaps

BoltFreelist checks the reusable set after reload and release. It compares
gap enumeration with an independent predicate over the closed interval
from allocation to retirement. A pending page present on disk must stay
out of the free set until the interval contains no reader. The unrelated
page must retain its disk membership. The four controls admit a pending
page on reload, wrap the maximum reader ID, release across a reader, or retain stale cache entries.
The model treats duplicate pins as one for a single release decision.
It checks cache reconstruction on reload. Individual pin removal and later cache mutations are outside this model.
The Kani proof `freelist_reader_gap_membership` checks the Rust arithmetic
over arbitrary u64 inputs. The Rust test `bounded_freelist_matches_reload_and_release_model` exercises all 640 inputs on each backend.

### Remaining limits

The models assume decoded metadata, discrete commit and sync transitions,
and bounded schedules. They cannot establish OS lock fairness, arbitrary
tree shape and values, exact filesystem crash semantics, Rust borrow
soundness or equivalence of the implementation to the specifications.
See the [coverage map](../../docs/specs/001-bolt-foundation/contracts/engine-feature-map.md#12-tla-model-coverage).

## Model coverage

- `BoltCommon.tla` — shared keys, generations, page sets, pending/free rules,
  reader pins, metadata slots, handles, and the `Defects` constant.
- `BoltCommit.tla` + `BoltCommit.cfg` — metadata selection without physical-slot
  parity, alternating non-active publication, atomic commit/rollback, data-sync
  ordering, reader-pin atomicity, remap, handle/close/reopen, batch queue and
  retries, lock order, and failure outcomes (`CommitFailure`,
  `CommitResizeFailure`).
- `BoltBtree.tla` + `BoltBtree.cfg` — ordered nodes with level, parent, page,
  and dirty state; `PutKey`, `DeleteKey`, `SplitNode`, `MergeNodes`,
  `RemoveEmptyNode`, `CollapseRoot`, `SpillNode`, and `PublishTree`, coupled
  with commit/freelist/reader state.
- `BoltBranch.tla` and `BoltBranch.cfg` check three logical leaf pages,
  six keys and all six cache orders. Delete and merge permit old separators
  until publication. At publication every separator, including the leftmost,
  must equal its child's minimum. Routing a stored key must recover its
  owner. Separate defective runs retain a removed page, choose a cache
  neighbour, retain an old separator, leak the collapsed child or route an
  equal key left. Page identities here are logical. `BoltBtree` covers
  publication generations, and the Rust interop test checks actual files.

Actions in `BoltCommit.tla` retain `BeginRead`, `EndRead`, `CommitSuccess`,
`CommitFailure`, `CommitResizeFailure`, `Rollback`, `Remap`, `BatchQueue`,
`BatchCommit`, `BatchRetry`, `ReleasePending`, `UseHandle`, `CloseDB`, and
`ReopenDB`. Its invariants include `MetaNeverAheadOfData`, `PinWithSnapshot`,
`SelectionHighestValid`, `NoReuseOfPinned`, `FixedLockOrder`,
`CloseRequiresIdle`, `HandlePinned`, and `ClosedHandlesDisabled`.

`BoltBtree.tla` invariants include `OrderedLeaves`, `SeparatorIsFirstChild`,
`ReachableEqualsStaged`, `NoPageZeroReference`, `LiveFreeDisjoint`,
`FreedExactlyOnce`, and `MergedPairAdjacent`.

## Defect matrix and bounds

The original defect matrix exercised `{SiblingByAccessOrder,
SurvivorNotRewritten, PlaceholderSeparator, PagesDroppedOnRemove,
FreeFromStaleSnapshot, NoDataSync, PinAfterSnapshot}`. Both core models now also check `PublishByParity`.
`outcomes.json` declares
the expected violation per defect; `scripts/verify.sh tla` runs both models
clean and once per defect and fails unless a defective run violates the named
invariant and a clean run reports no violation.

The checked-in core configurations use 2 keys, 4 pages, up to two levels, `MaxTxid = 3`, two readers, and
10 minutes / 50 million states per run. `StateConstraint` bounds the step
counter so TLC terminates without a false deadlock.

## Pinned TLC

The toolchain is pinned in `tla2tools.json` (v1.7.4, SHA-256
`936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88`). Run:

```sh
scripts/verify.sh tla
```

The script verifies Java, downloads the pinned jar if needed, verifies its
checksum, and runs the defect matrix. There is no `releases/latest` fallback and
no silent skip. Expected result: all declared outcomes match.

## Mapping to Rust

| Model | Rust boundary |
|---|---|
| shared page/key/freelist rules | `src/common/types.rs`, `src/common/meta.rs`, `src/freelist.rs` |
| metadata slots/selection | `src/common/meta.rs`, `src/db.rs` |
| generations / atomic publication | `src/tx.rs`, `src/db.rs` |
| freelist free/pending/pins | `src/freelist.rs`, `src/tx.rs` |
| mapping snapshots/remap | `src/db.rs`, `src/tx.rs` |
| lock order | `src/db.rs`, `src/tx.rs` |
| handles/close | `src/db.rs`, `src/bucket.rs`, `src/cursor.rs` |
| ordered tree split/merge/collapse/spill | `src/node.rs`, `src/cursor.rs` |

## Phase 52 focused checks

The earlier matrix included 31 runs across five models. BoltBtree protects every
page in a pinned generation. The previous root-only rule could release a
leaf still being read. ReleaseLocks in both core models can now change held.

BoltRecovery starts after staging the release of one branch and one leaf.
One managed writer can replace pages 1 and 2 with 3 and 4. One reader can
close at any step. The model checks finalizer identity and count, callback
and sync history before publication, rollback, cache contents, generation
pins and the persisted child pointer. See tests/transaction_safety.rs and
db::tests::failed_fsync_then_retry_preserves_page_ownership.

BoltNamespace fixes one path root/p/m/c. It checks moving c to root before
deleting p and rollback against the saved ownership map. DeleteMoved selects
the stale parent relation. The production regression also forces reuse and
runs Go check. Arbitrary depth, inline transitions, byte encoding, scheduling
fairness and a refinement proof against Rust are outside these bounds.

BoltNamespace also checks 1023, 1024 and 1025 serialized leaf bytes on a
4096-byte page. BoltBatch uses four caller IDs, capacities one and two and
a timer. It checks that admission, detachment and notification conserve
callers across changes in capacity. A failed grouped callback transfers to
a solo retry. RetryOwnership checks that its recipient is the original
submitter. WrongRetryOwner allows a different recipient as a negative
control. The model abstracts callback execution and
does not prove eventual scheduling. Tests cover both the size-cap race
and changing capacity while a sender is waiting.

BoltOpen models a rejected first write, failure before publishing an initial
mapping and failure on close. It checks retry enablement after failure and
a four-page closed file. It does not model partial device writes, arbitrary
OS errors or fairness. See the read-only descriptor regression in
`tests/reference/boundaries.rs` and the ownership test in
`tests/reference/storage.rs`.

### Backup and resource bounds

BoltBackup interleaves two staging operations on one destination, including
pre-publication failures. BoltSnapshotExport checks 1–4 chunks with both
freelist encodings, sync and preload options. BoltCompact uses five unit
records and budgets 0–3 to check prefix preservation and reject success after a read error. BoltMappingLifetime
tracks the last pin on each of four mapping generations. The executable
counterparts are the backup, compact failure and mapping generation tests.
These abstractions do not model OS directory crash semantics, arbitrary
filesystem interference, physical memory consumption or scheduler fairness.
