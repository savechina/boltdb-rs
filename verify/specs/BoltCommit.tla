--------------------------- MODULE BoltCommit ---------------------------
(***************************************************************************
 * Commit-protocol model of boltdb-rs (bbolt v1.4.0), ED5 / task T322.     *
 *                                                                         *
 * Either physical slot can hold the only valid starting state. A commit       *
 * publishes the next transaction into the non-active                      *
 * slot. `MaxTxid = 3` allows three commits and `MaxGen = 4` generations;  *
 * two readers may hold snapshots. Data durability is explicit:            *
 * `dataOnDisk` is the set of generation indexes whose data reached        *
 * stable storage, and `MetaNeverAheadOfData` requires every published     *
 * generation to be in it.                                                 *
 *                                                                         *
 * Retained FR-049/B5 actions: BeginRead, EndRead, CommitSuccess,          *
 * CommitFailure (before the metadata sync) and CommitFailurePostMeta      *
 * (after it), CommitResizeFailure, DataSyncLost, Rollback, Remap,         *
 * BatchQueue, BatchCommit, BatchRetry, ReleasePending, UseHandle,         *
 * CloseDB, ReopenDB. There is no tree action here and no repair: the      *
 * tree state lives in BoltBtree (ERF-012, ERF-023).                       *
 *                                                                         *
 * Defective variants, enabled only through the `Defects` constant:        *
 *   NoDataSync            -> DataSyncLost           (MetaNeverAheadOfData)
 *   FreeFromStaleSnapshot -> ReleaseFromStaleSnapshot (NoReuseOfPinned)   *
 *   PinAfterSnapshot      -> BeginReadPinOnly + BeginReadSnapshotLate     *
 *                                                     (PinWithSnapshot)   *
 ***************************************************************************)
EXTENDS BoltCommon

VARIABLES
  held, meta, sel, gens, free, pending, dataOnDisk,
  rpins, rroots, rmaps, dbMap, dbOpen,
  handleGen, handleOpen, handleView, txActive,
  batchQueued, batchCommits, batchRetries, step

vars == <<held, meta, sel, gens, free, pending, dataOnDisk,
          rpins, rroots, rmaps, dbMap, dbOpen,
          handleGen, handleOpen, handleView, txActive,
          batchQueued, batchCommits, batchRetries, step>>

MaxStep == 10

LastGen == Len(gens)

\* ----------------------------------------------------------------------------
\* Initial state: generation 1 (txid 0) is published and durably written;
\* it has no root page yet (Nil). Every page is free.
\* ----------------------------------------------------------------------------
Init ==
  /\ held = {}
  /\ sel \in Slots
  /\ meta = [s \in Slots |->
        [txid |-> 0, gen |-> 1, status |-> IF s = sel THEN "valid" ELSE "invalid"]]
  /\ gens = << [slot |-> sel, txid |-> 0, root |-> Nil] >>
  /\ free = Pages
  /\ pending = {}
  /\ dataOnDisk = {1}
  /\ rpins = [r \in Readers |-> 0]
  /\ rroots = [r \in Readers |-> Nil]
  /\ rmaps = [r \in Readers |-> 0]
  /\ dbMap = 0
  /\ dbOpen = TRUE
  /\ handleGen = [h \in Handles |-> 1]
  /\ handleOpen = [h \in Handles |-> TRUE]
  /\ handleView = [h \in Handles |-> 0]
  /\ txActive = FALSE
  /\ batchQueued = {}
  /\ batchCommits = 0
  /\ batchRetries = 0
  /\ step = 0

\* ----------------------------------------------------------------------------
\* Fixed lock order: writer -> meta -> mmap.
\* ----------------------------------------------------------------------------
AcquireWriter ==
  /\ held = {}
  /\ held' = {"writer"}
  /\ UNCHANGED <<meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 batchQueued, batchCommits, batchRetries>>

AcquireMeta ==
  /\ held = {"writer"}
  /\ held' = {"writer", "meta"}
  /\ UNCHANGED <<gens, free, pending, dataOnDisk, sel, meta,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 batchQueued, batchCommits, batchRetries>>

AcquireMmap ==
  /\ held = {"writer", "meta"}
  /\ held' = {"writer", "meta", "mmap"}
  /\ UNCHANGED <<gens, free, pending, dataOnDisk, sel, meta,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 batchQueued, batchCommits, batchRetries>>

ReleaseLocks ==
  /\ ~txActive
  /\ held # {}
  /\ held' = {}
  /\ UNCHANGED <<gens, free, pending, dataOnDisk, sel, meta,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 batchQueued, batchCommits, batchRetries>>

\* ----------------------------------------------------------------------------
\* Reader snapshots and remap. BeginRead takes the snapshot and the page pin
\* in one step; the two-step defect variants are separate actions below.
\* ----------------------------------------------------------------------------
BeginRead(r) ==
  /\ r \in Readers
  /\ dbOpen
  /\ rpins[r] = 0
  /\ rpins' = [rpins EXCEPT ![r] = meta[sel].gen]
  /\ rroots' = [rroots EXCEPT ![r] = gens[meta[sel].gen].root]
  /\ rmaps' = [rmaps EXCEPT ![r] = dbMap]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive,
                 batchQueued, batchCommits, batchRetries>>

\* Defect PinAfterSnapshot, step one: register the pin without the snapshot.
BeginReadPinOnly ==
  /\ DefectOn("PinAfterSnapshot")
  /\ \E r \in Readers :
       /\ dbOpen
       /\ rpins[r] = 0
       /\ rpins' = [rpins EXCEPT ![r] = meta[sel].gen]
       /\ UNCHANGED <<rroots>>
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive,
                 batchQueued, batchCommits, batchRetries>>

\* Defect PinAfterSnapshot, step two: the snapshot lands after the pin.
BeginReadSnapshotLate ==
  /\ DefectOn("PinAfterSnapshot")
  /\ \E r \in Readers :
       /\ rpins[r] > 0
       /\ rroots[r] = Nil
       /\ rroots' = [rroots EXCEPT ![r] = gens[rpins[r]].root]
       /\ UNCHANGED <<rpins>>
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive,
                 batchQueued, batchCommits, batchRetries>>

EndRead(r) ==
  /\ r \in Readers
  /\ rpins[r] > 0
  /\ rpins' = [rpins EXCEPT ![r] = 0]
  /\ rroots' = [rroots EXCEPT ![r] = Nil]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive,
                 batchQueued, batchCommits, batchRetries>>

Remap ==
  /\ dbMap < MaxMapGen
  /\ dbMap' = dbMap + 1
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 batchQueued, batchCommits, batchRetries>>

\* ----------------------------------------------------------------------------
\* Logical write transaction (atomic commit / rollback). The commit publishes
\* txid T into the non-active slot, retires the previous root page to `pending`, and
\* records the new generation as durably written (data sync precedes meta).
\* ----------------------------------------------------------------------------
BeginWrite ==
  /\ ~txActive
  /\ dbOpen
  /\ held = {}
  /\ txActive' = TRUE
  /\ held' = {"writer"}
  /\ UNCHANGED <<meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 batchQueued, batchCommits, batchRetries>>

Publish(T) ==
  \E newRoot \in free :
    LET target == IF DefectOn("PublishByParity") THEN T % 2 ELSE 1 - sel
    IN
      /\ gens' = Append(gens, [slot |-> target, txid |-> T, root |-> newRoot])
      /\ meta' = [meta EXCEPT ![target] =
           [txid |-> T, gen |-> LastGen + 1, status |-> "valid"]]
      /\ sel' = target
      /\ free' = free \ {newRoot}
      /\ pending' = pending \cup
            (IF gens[LastGen].root = Nil THEN {} ELSE {gens[LastGen].root})
      /\ txActive' = FALSE
      /\ held' = {}

CommitSuccess ==
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ LastGen < MaxGen
  /\ meta[sel].txid < MaxTxid
  /\ Publish(meta[sel].txid + 1)
  /\ dataOnDisk' = dataOnDisk \cup {LastGen + 1}
  /\ UNCHANGED <<rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 batchQueued, batchCommits, batchRetries>>

\* Defect NoDataSync: the metadata is published although the data of the new
\* generation never reached stable storage.
DataSyncLost ==
  /\ DefectOn("NoDataSync")
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ LastGen < MaxGen
  /\ meta[sel].txid < MaxTxid
  /\ Publish(meta[sel].txid + 1)
  /\ dataOnDisk' = dataOnDisk
  /\ UNCHANGED <<rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 batchQueued, batchCommits, batchRetries>>

\* Failure before the metadata sync: the target slot is torn, the selected
\* generation and all page state are preserved.
CommitFailure ==
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ LET target == 1 - sel IN
       /\ meta' = [meta EXCEPT ![target] = [meta[target] EXCEPT !.status = "torn"]]
       /\ sel' = sel
       /\ gens' = gens
       /\ free' = free
       /\ pending' = pending
       /\ dataOnDisk' = dataOnDisk
       /\ txActive' = FALSE
       /\ held' = {}
       /\ UNCHANGED <<rpins, rroots, rmaps, dbMap, dbOpen,
                      handleGen, handleOpen, handleView,
                      batchQueued, batchCommits, batchRetries>>

\* Failure after the metadata sync: the new generation is already
\* authoritative, so the state change equals CommitSuccess and only the
\* caller-visible outcome differs.
CommitFailurePostMeta ==
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ LastGen < MaxGen
  /\ meta[sel].txid < MaxTxid
  /\ Publish(meta[sel].txid + 1)
  /\ dataOnDisk' = dataOnDisk \cup {LastGen + 1}
  /\ UNCHANGED <<rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 batchQueued, batchCommits, batchRetries>>

CommitResizeFailure ==
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ (free = {} \/ dbMap = MaxMapGen)
  /\ txActive' = FALSE
  /\ held' = {}
  /\ UNCHANGED <<meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 batchQueued, batchCommits, batchRetries>>

Rollback ==
  /\ txActive
  /\ txActive' = FALSE
  /\ held' = {}
  /\ UNCHANGED <<meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 batchQueued, batchCommits, batchRetries>>

\* ----------------------------------------------------------------------------
\* Batch coalescing with bounded retry.
\* ----------------------------------------------------------------------------
BatchQueue(k) ==
  /\ dbOpen
  /\ ~txActive
  /\ k \in Keys
  /\ batchQueued' = batchQueued \cup {k}
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 batchCommits, batchRetries>>

BatchCommit ==
  /\ dbOpen
  /\ ~txActive
  /\ held = {}
  /\ batchQueued # {}
  /\ batchCommits < MaxBatchCommits
  /\ LastGen < MaxGen
  /\ meta[sel].txid < MaxTxid
  /\ Publish(meta[sel].txid + 1)
  /\ dataOnDisk' = dataOnDisk \cup {LastGen + 1}
  /\ batchQueued' = {}
  /\ batchCommits' = batchCommits + 1
  /\ batchRetries' = 0
  /\ UNCHANGED <<rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive>>

BatchRetry ==
  /\ dbOpen
  /\ ~txActive
  /\ held = {}
  /\ batchQueued # {}
  /\ batchRetries < MaxBatchRetries
  /\ batchRetries' = batchRetries + 1
  /\ UNCHANGED <<batchQueued, batchCommits>>
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive>>

\* ----------------------------------------------------------------------------
\* Pending-page release. The clean action releases only pages no reader pins;
\* the stale variant (defect FreeFromStaleSnapshot) ignores the pins.
\* ----------------------------------------------------------------------------
ReleasePending ==
  /\ \E p \in Releasable(pending, rpins, rroots) :
       /\ free' = free \cup {p}
       /\ pending' = pending \ {p}
  /\ UNCHANGED <<held, meta, sel, gens, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 batchQueued, batchCommits, batchRetries>>

ReleaseFromStaleSnapshot ==
  /\ DefectOn("FreeFromStaleSnapshot")
  /\ pending # {}
  /\ \E p \in pending :
       /\ free' = free \cup {p}
       /\ pending' = pending \ {p}
  /\ UNCHANGED <<held, meta, sel, gens, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 batchQueued, batchCommits, batchRetries>>

\* ----------------------------------------------------------------------------
\* Handles: pinned generation, close/reopen.
\* ----------------------------------------------------------------------------
UseHandle(h) ==
  /\ h \in Handles
  /\ dbOpen
  /\ handleOpen[h]
  /\ handleGen[h] <= LastGen
  /\ handleView' = [handleView EXCEPT ![h] = handleGen[h]]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, txActive,
                 batchQueued, batchCommits, batchRetries>>

CloseDB ==
  /\ dbOpen
  /\ ~txActive
  /\ \A r \in Readers : rpins[r] = 0
  /\ dbOpen' = FALSE
  /\ handleOpen' = [h \in Handles |-> FALSE]
  /\ handleView' = [h \in Handles |-> 0]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, handleGen,
                 txActive, batchQueued, batchCommits, batchRetries>>

ReopenDB ==
  /\ ~dbOpen
  /\ dbOpen' = TRUE
  /\ handleGen' = [h \in Handles |-> LastGen]
  /\ handleOpen' = [h \in Handles |-> TRUE]
  /\ handleView' = [h \in Handles |-> 0]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap,
                 txActive, batchQueued, batchCommits, batchRetries>>

\* ----------------------------------------------------------------------------
\* Next / specification
\* ----------------------------------------------------------------------------
Next ==
  \/ ( /\ step < MaxStep
       /\ ( \/ AcquireWriter \/ AcquireMeta \/ AcquireMmap \/ ReleaseLocks
          \/ (\E r \in Readers : BeginRead(r)) \/ (\E r \in Readers : EndRead(r))
          \/ BeginReadPinOnly \/ BeginReadSnapshotLate
          \/ Remap \/ BeginWrite
          \/ CommitSuccess \/ DataSyncLost \/ CommitFailure
          \/ CommitFailurePostMeta \/ CommitResizeFailure \/ Rollback
          \/ (\E k \in Keys : BatchQueue(k))
          \/ BatchCommit \/ BatchRetry
          \/ ReleasePending \/ ReleaseFromStaleSnapshot
          \/ (\E h \in Handles : UseHandle(h))
          \/ CloseDB \/ ReopenDB )
       /\ step' = step + 1 )
  \/ ( step = MaxStep /\ UNCHANGED vars )

Spec == Init /\ [][Next]_vars

StateConstraint == step <= MaxStep

\* ----------------------------------------------------------------------------
\* Safety invariants (checked individually so TLC names the violated one)
\* ----------------------------------------------------------------------------
TypeOK ==
  /\ held \in SUBSET Resources
  /\ meta \in [Slots -> [txid : 0..MaxTxid, gen : 1..MaxGen, status : Status]]
  /\ sel \in Slots
  /\ gens \in Seq([slot : Slots, txid : 0..MaxTxid, root : Pages \cup {Nil}])
  /\ Len(gens) \in 1..MaxGen
  /\ free \in SUBSET Pages
  /\ pending \in SUBSET Pages
  /\ dataOnDisk \in SUBSET (1..MaxGen)
  /\ rpins \in [Readers -> 0..MaxGen]
  /\ rroots \in [Readers -> Pages \cup {Nil}]
  /\ rmaps \in [Readers -> 0..MaxMapGen]
  /\ dbMap \in 0..MaxMapGen
  /\ dbOpen \in BOOLEAN
  /\ handleGen \in [Handles -> 1..MaxGen]
  /\ handleOpen \in [Handles -> BOOLEAN]
  /\ handleView \in [Handles -> 0..MaxGen]
  /\ txActive \in BOOLEAN
  /\ batchQueued \in SUBSET Keys
  /\ batchCommits \in 0..MaxBatchCommits
  /\ batchRetries \in 0..MaxBatchRetries
  /\ step \in 0..MaxStep

MetaNeverAheadOfData ==
  \A s \in Slots : meta[s].status = "valid" => meta[s].gen \in dataOnDisk

SelectionHighestValid ==
  /\ meta[sel].status = "valid"
  /\ \A s \in Slots : meta[s].status = "valid" => meta[s].txid <= meta[sel].txid

SelectionIsLatest ==
  /\ meta[sel].gen = LastGen
  /\ meta[sel].txid = gens[LastGen].txid

NoReuseOfPinned ==
  \A r \in Readers : rpins[r] > 0 => rroots[r] \notin free

PinWithSnapshot ==
  \A r \in Readers :
    rpins[r] > 0 => rroots[r] = gens[rpins[r]].root /\ rroots[r] \notin free

AlternatePublication ==
  /\ gens[LastGen].slot = sel
  /\ \A i \in 2..LastGen : gens[i].slot # gens[i-1].slot

HistoryMonotone ==
  \A i, j \in 1..Len(gens) : i < j => gens[i].txid < gens[j].txid

FreelistDisjoint == PendingFreeDisjoint(free, pending)

FixedLockOrder == LockPrefixOk(held)

HandlePinned ==
  \A h \in Handles : handleView[h] = 0 \/ handleView[h] = handleGen[h]

HandleNotAhead ==
  \A h \in Handles : handleGen[h] <= LastGen /\ handleView[h] <= LastGen

ClosedHandlesDisabled ==
  ~dbOpen => \A h \in Handles : ~handleOpen[h]

CloseRequiresIdle ==
  dbOpen \/ (~txActive /\ \A r \in Readers : rpins[r] = 0)

Safety ==
  /\ TypeOK
  /\ MetaNeverAheadOfData
  /\ SelectionHighestValid
  /\ SelectionIsLatest
  /\ NoReuseOfPinned
  /\ PinWithSnapshot
  /\ AlternatePublication
  /\ HistoryMonotone
  /\ FreelistDisjoint
  /\ FixedLockOrder
  /\ HandlePinned
  /\ HandleNotAhead
  /\ ClosedHandlesDisabled
  /\ CloseRequiresIdle

=============================================================================
