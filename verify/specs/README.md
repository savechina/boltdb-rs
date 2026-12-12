# verify/specs/

`Bolt.tla` is a finite TLA+ model of the boltdb-rs (bbolt v1.4.0) foundation.
It checks the FR-049 safety actions and invariants at design level; it is not a
Go-equivalence proof and does not replace the pinned Go corpus, Rust tests, or
the formal/evidence ledgers.

## Model coverage

The model keeps the hidden state small but explicit:

- two metadata slots with `valid` / `invalid` / `torn` status;
- selection of the highest-valid generation with **no physical-slot parity
  rule** (RF-021); a commit may publish an odd txid into slot 0;
- atomic logical commit visibility and rollback;
- torn staging writes never become committed records;
- duplicate committed keys are rejected by the generation store invariant;
- reader-pinned roots and no freelist reuse while pinned;
- immutable reader mapping generations and non-blocking remap;
- fixed lock order `writer -> meta -> mmap`;
- handles pinned to a generation, close/reopen, and no observation after close;
- `CloseDB` only completes after active transactions and reader pins drain;
- interrupted publication (`CommitFailure`) and ENOSPC/resize failure
  (`CommitResizeFailure`) preserve the selected generation;
- batch queue, coalesced commit, and bounded retry actions;
- abstract ordered B+tree leaves with split, merge, rebalance, spill, and repair;
- key ordering, uniqueness, reachability, and repaired-at-rest invariants.

Actions include `BeginRead`, `EndRead`, `CommitSuccess`, `CommitFailure`,
`CommitResizeFailure`, `Rollback`, `Remap`, `BatchQueue`, `BatchCommit`,
`BatchRetry`, `ReleasePending`, `UseHandle`, `CloseDB`, `ReopenDB`,
`SplitLeaf`, `MergeLeaf`, `RebalanceLeaf`, `SpillLeaf`, and `RepairTree`.
The `Safety` invariant bundles the metadata, history, freelist, reader,
mapping, lock, handle, close-wait, and B+tree invariants.

## Bounds

`Bolt.cfg` fixes the finite domains:

```tla
Pages = {1, 2}
Readers = {r1}
Keys = {1, 2}
Handles = {h1}
MaxBatchCommits = 1
MaxBatchRetries = 1
```

`StateConstraint` bounds the step counter (`MaxStep = 10`); the model stutters
at the bound so TLC terminates without a false deadlock. This is a bounded
design model, not an unbounded proof.

## Pinned TLC

The toolchain is pinned in `tla2tools.json`:

- version: `v1.7.4`
- asset: `https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar`
- SHA-256: `936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88`

Run the fail-closed gate:

```sh
scripts/verify.sh tla
```

The script verifies Java is present, downloads the pinned jar if needed,
verifies its SHA-256, and then runs TLC. There is no `releases/latest` fallback
and no silent skip. Set `TLA2TOOLS_JAR` only to a jar with the same checksum.

Expected result: no invariant violation, no deadlock, TLC reports
`Model checking completed. No error has been found.`

## Mapping to Rust

| Model | Rust boundary |
|---|---|
| metadata slots/selection | `src/common/meta.rs`, `src/db.rs` |
| generations / atomic publication | `src/tx.rs`, `src/db.rs` |
| freelist free/pending/pins | `src/freelist.rs`, `src/tx.rs` |
| mapping snapshots/remap | `src/db.rs`, `src/tx.rs` |
| lock order | `src/db.rs`, `src/tx.rs` |
| handles/close | `src/db.rs`, `src/bucket.rs`, `src/cursor.rs` |
| ordered tree split/merge/spill/repair | `src/node.rs`, `src/cursor.rs` |
