# verify/specs/

`BoltCommon.tla`, `BoltCommit.tla`, and `BoltBtree.tla` are coupled finite TLA+
models of the boltdb-rs (bbolt v1.4.0) foundation. They check the FR-049 safety
actions and invariants at design level and couple tree state to commits,
freelists, and reader pins; they are not a Go-equivalence proof and do not
replace the pinned Go corpus, Rust tests, or the evidence ledgers.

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

Each model takes a `Defects` subset of `{SiblingByAccessOrder,
SurvivorNotRewritten, PlaceholderSeparator, PagesDroppedOnRemove,
FreeFromStaleSnapshot, NoDataSync, PinAfterSnapshot}`. `outcomes.json` declares
the expected violation per defect; `scripts/verify.sh tla` runs both models
clean and once per defect and fails unless a defective run violates the named
invariant and a clean run reports no violation.

Bounds are at most 6 keys, 12 pages, two levels, `MaxTxid = 3`, two readers, and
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
