------------------------------ MODULE Bolt ------------------------------
(***************************************************************************
  Design-level TLA+ model for the boltdb-rs (bbolt v1.4.0) foundation.

  This model is deliberately finite. It abstracts the B+tree to key sets and
  abstracts pages to a small identifier set, but it keeps the hidden-state
  actions named by FR-049:

    * metadata A/B publication, torn-write failure, parity-free selection;
    * atomic logical commit and rollback;
    * duplicate/torn committed-key prevention;
    * freelist pending/free transitions with live reader pins;
    * immutable mapping snapshots and non-blocking remap;
    * fixed lock acquisition order;
    * stale handles and close/reopen;
    * split/merge/rebalance/spill/repair for an ordered, unique, reachable tree.

  It is checked by TLC with Bolt.cfg. It is NOT a Go-equivalence proof.
 ***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS Pages, Nil, Readers, Keys, Handles

Slots == {0, 1}
Leafs == {0, 1}
Status == {"valid", "invalid", "torn"}
Kinds == {"record", "bucket"}
KindsW == Kinds \cup {"torn"}
Resources == {"writer", "meta", "mmap"}

MaxGen == 2
MaxTxid == 1
MaxMapGen == 2
MaxStep == 10

VARIABLES
  held, meta, sel, gens, free, pending,
  rpins, rroots, rmaps, dbMap,
  dbOpen, handleGen, handleOpen, handleView,
  txActive, staging,
  leaves, linked, dirty, repairNeeded,
  step

vars == <<held, meta, sel, gens, free, pending,
          rpins, rroots, rmaps, dbMap,
          dbOpen, handleGen, handleOpen, handleView,
          txActive, staging,
          leaves, linked, dirty, repairNeeded, step>>

\* -----------------------------------------------------------------------------
\* Basic helpers
\* -----------------------------------------------------------------------------
Present(S) == {e \in S : e.kind \in Kinds}
HasTorn(S) == \E e \in S : e.kind = "torn"
UniqueStore(S) == \A a, b \in S : a.key = b.key => a = b
StoreKeys(S) == {e.key : e \in S}
MaxKey(S) == CHOOSE k \in S : \A x \in S : x <= k
MinKey(S) == CHOOSE k \in S : \A x \in S : k <= x
AllLinkedKeys == UNION {leaves[l] : l \in linked}
LockPrefix == held \in {{}, {"writer"}, {"writer", "meta"}, {"writer", "meta", "mmap"}}
AllDataUnchanged ==
  UNCHANGED <<meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
              dbOpen, handleGen, handleOpen, handleView, txActive, staging,
              leaves, linked, dirty, repairNeeded>>

\* -----------------------------------------------------------------------------
\* Initial state
\* -----------------------------------------------------------------------------
Init ==
  /\ held = {}
  /\ meta = [s \in Slots |->
        [txid |-> 0,
         gen |-> IF s = 0 THEN 1 ELSE 0,
         status |-> IF s = 0 THEN "valid" ELSE "invalid"]]
  /\ sel = 0
  /\ gens = << [txid |-> 0, root |-> 1, store |-> {}] >>
  /\ free = {2}
  /\ pending = {}
  /\ rpins = [r \in Readers |-> 0]
  /\ rroots = [r \in Readers |-> Nil]
  /\ rmaps = [r \in Readers |-> 0]
  /\ dbMap = 0
  /\ dbOpen = TRUE
  /\ handleGen = [h \in Handles |-> 1]
  /\ handleOpen = [h \in Handles |-> TRUE]
  /\ handleView = [h \in Handles |-> 0]
  /\ txActive = FALSE
  /\ staging = {}
  /\ leaves = [l \in Leafs |-> IF l = 0 THEN Keys ELSE {}]
  /\ linked = {0}
  /\ dirty = {0}
  /\ repairNeeded = FALSE
  /\ step = 0

\* -----------------------------------------------------------------------------
\* Fixed lock order: writer -> meta -> mmap. Only prefixes are reachable.
\* -----------------------------------------------------------------------------
AcquireWriter ==
  /\ held = {}
  /\ held' = {"writer"}
  /\ AllDataUnchanged

AcquireMeta ==
  /\ held = {"writer"}
  /\ held' = {"writer", "meta"}
  /\ AllDataUnchanged

AcquireMmap ==
  /\ held = {"writer", "meta"}
  /\ held' = {"writer", "meta", "mmap"}
  /\ AllDataUnchanged

ReleaseLocks ==
  /\ ~txActive
  /\ held /= {}
  /\ held' = {}
  /\ AllDataUnchanged

\* -----------------------------------------------------------------------------
\* Reader snapshot and remap
\* -----------------------------------------------------------------------------
BeginRead(r) ==
  /\ r \in Readers
  /\ rpins[r] = 0
  /\ dbOpen
  /\ rpins' = [rpins EXCEPT ![r] = meta[sel].gen]
  /\ rroots' = [rroots EXCEPT ![r] = gens[meta[sel].gen].root]
  /\ rmaps' = [rmaps EXCEPT ![r] = dbMap]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive, staging,
                 leaves, linked, dirty, repairNeeded>>

EndRead(r) ==
  /\ r \in Readers
  /\ rpins[r] /= 0
  /\ rpins' = [rpins EXCEPT ![r] = 0]
  /\ rroots' = [rroots EXCEPT ![r] = Nil]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive, staging,
                 leaves, linked, dirty, repairNeeded>>

Remap ==
  /\ dbMap < MaxMapGen
  /\ dbMap' = dbMap + 1
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps,
                 dbOpen, handleGen, handleOpen, handleView, txActive, staging,
                 leaves, linked, dirty, repairNeeded>>

\* -----------------------------------------------------------------------------
\* Logical write transaction (atomic commit / rollback)
\* -----------------------------------------------------------------------------
BeginWrite ==
  /\ ~txActive
  /\ dbOpen
  /\ held = {}
  /\ txActive' = TRUE
  /\ staging' = gens[Len(gens)].store
  /\ held' = {"writer"}
  /\ UNCHANGED <<meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView,
                 leaves, linked, dirty, repairNeeded>>

Put(k, kind) ==
  /\ txActive
  /\ k \in Keys
  /\ kind \in Kinds
  /\ staging' = (staging \ {e \in staging : e.key = k}) \cup {[key |-> k, kind |-> kind]}
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive,
                 leaves, linked, dirty, repairNeeded>>

DeleteKey(k) ==
  /\ txActive
  /\ k \in Keys
  /\ staging' = {e \in staging : e.key /= k}
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive,
                 leaves, linked, dirty, repairNeeded>>

TornWrite(k) ==
  /\ txActive
  /\ k \in Keys
  /\ staging' = (staging \ {e \in staging : e.key = k}) \cup {[key |-> k, kind |-> "torn"]}
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive,
                 leaves, linked, dirty, repairNeeded>>

CommitSuccess ==
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ ~HasTorn(staging)
  /\ Len(gens) < MaxGen
  /\ meta[sel].txid < MaxTxid
  /\ \E newRoot \in free :
       \E target \in Slots :
         LET T == meta[sel].txid + 1
             oldRoot == gens[Len(gens)].root
             newGen == [txid |-> T, root |-> newRoot, store |-> Present(staging)]
         IN
           /\ gens' = Append(gens, newGen)
           /\ meta' = [meta EXCEPT ![target] =
                [txid |-> T, gen |-> Len(gens) + 1, status |-> "valid"]]
           /\ sel' = target
           /\ free' = free \ {newRoot}
           /\ pending' = pending \cup (IF oldRoot = Nil THEN {} ELSE {oldRoot})
           /\ txActive' = FALSE
           /\ staging' = {}
           /\ held' = {}
           /\ UNCHANGED <<rpins, rroots, rmaps, dbMap,
                          dbOpen, handleGen, handleOpen, handleView,
                          leaves, linked, dirty, repairNeeded>>

CommitFailure ==
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ LET target == 1 - sel IN
       /\ meta' = [meta EXCEPT ![target] = [meta[target] EXCEPT !.status = "torn"]]
       /\ sel' = sel
       /\ gens' = gens
       /\ free' = free
       /\ pending' = pending
       /\ txActive' = FALSE
       /\ staging' = {}
       /\ held' = {}
       /\ UNCHANGED <<rpins, rroots, rmaps, dbMap,
                      dbOpen, handleGen, handleOpen, handleView,
                      leaves, linked, dirty, repairNeeded>>

Rollback ==
  /\ txActive
  /\ txActive' = FALSE
  /\ staging' = {}
  /\ held' = {}
  /\ UNCHANGED <<meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView,
                 leaves, linked, dirty, repairNeeded>>

ReleasePending ==
  /\ \E p \in pending :
       /\ \A r \in Readers : rpins[r] = 0 \/ rroots[r] /= p
       /\ free' = free \cup {p}
       /\ pending' = pending \ {p}
  /\ UNCHANGED <<held, meta, sel, gens, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive, staging,
                 leaves, linked, dirty, repairNeeded>>

\* -----------------------------------------------------------------------------
\* Handles: pinned generation, close/reopen
\* -----------------------------------------------------------------------------
UseHandle(h) ==
  /\ h \in Handles
  /\ dbOpen
  /\ handleOpen[h]
  /\ handleGen[h] <= Len(gens)
  /\ handleView' = [handleView EXCEPT ![h] = handleGen[h]]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, txActive, staging,
                 leaves, linked, dirty, repairNeeded>>

CloseDB ==
  /\ dbOpen
  /\ dbOpen' = FALSE
  /\ handleOpen' = [h \in Handles |-> FALSE]
  /\ handleView' = [h \in Handles |-> 0]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 handleGen, txActive, staging,
                 leaves, linked, dirty, repairNeeded>>

ReopenDB ==
  /\ ~dbOpen
  /\ dbOpen' = TRUE
  /\ handleGen' = [h \in Handles |-> Len(gens)]
  /\ handleOpen' = [h \in Handles |-> TRUE]
  /\ handleView' = [h \in Handles |-> 0]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 txActive, staging,
                 leaves, linked, dirty, repairNeeded>>

\* -----------------------------------------------------------------------------
\* Abstract ordered B+tree: split -> merge/rebalance -> spill -> repair
\* -----------------------------------------------------------------------------
SplitLeaf ==
  /\ \E l, m \in Leafs :
       /\ l < m
       /\ leaves[l] /= {}
       /\ leaves[m] = {}
       /\ \E k \in leaves[l] :
            /\ \A x \in leaves[l] : x <= k
            /\ leaves' = [leaves EXCEPT ![l] = leaves[l] \ {k}, ![m] = {k}]
  /\ linked' = linked \cup {1}
  /\ dirty' = dirty \cup {0, 1}
  /\ repairNeeded' = TRUE
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive, staging>>

MergeLeaf ==
  /\ 0 \in linked /\ 1 \in linked
  /\ leaves[1] /= {}
  /\ leaves' = [leaves EXCEPT ![0] = leaves[0] \cup leaves[1], ![1] = {}]
  /\ linked' = linked \ {1}
  /\ dirty' = (dirty \ {1}) \cup {0}
  /\ repairNeeded' = TRUE
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive, staging>>

RebalanceLeaf ==
  /\ 0 \in linked /\ 1 \in linked
  /\ leaves[1] /= {}
  /\ \E k \in leaves[1] :
       /\ \A x \in leaves[1] : k <= x
       /\ leaves' = [leaves EXCEPT ![0] = leaves[0] \cup {k}, ![1] = leaves[1] \ {k}]
  /\ dirty' = dirty \cup {0, 1}
  /\ repairNeeded' = TRUE
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive, staging,
                 linked>>

SpillLeaf(l) ==
  /\ l \in Leafs
  /\ l \in linked
  /\ l \in dirty
  /\ dirty' = dirty \ {l}
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive, staging,
                 leaves, linked, repairNeeded>>

RepairTree ==
  /\ repairNeeded
  /\ linked' = {l \in Leafs : leaves[l] /= {}}
  /\ repairNeeded' = FALSE
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, rpins, rroots, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive, staging,
                 leaves, dirty>>

\* -----------------------------------------------------------------------------
\* Next / specification
\* -----------------------------------------------------------------------------
Next ==
  \/ ( step < MaxStep
       /\ \/ AcquireWriter \/ AcquireMeta \/ AcquireMmap \/ ReleaseLocks
          \/ \E r \in Readers : BeginRead(r) \/ EndRead(r)
          \/ Remap
          \/ BeginWrite
          \/ \E k \in Keys : Put(k, "record") \/ Put(k, "bucket") \/ DeleteKey(k) \/ TornWrite(k)
          \/ CommitSuccess \/ CommitFailure \/ Rollback
          \/ ReleasePending
          \/ \E h \in Handles : UseHandle(h)
          \/ CloseDB \/ ReopenDB
          \/ SplitLeaf \/ MergeLeaf \/ RebalanceLeaf
          \/ \E l \in Leafs : SpillLeaf(l)
          \/ RepairTree
       /\ step' = step + 1 )
  \/ ( step = MaxStep /\ UNCHANGED vars )

Spec == Init /\ [][Next]_vars

StateConstraint == step <= MaxStep

\* -----------------------------------------------------------------------------
\* Safety invariants
\* -----------------------------------------------------------------------------
TypeOK ==
  /\ held \in SUBSET Resources
  /\ meta \in [Slots -> [txid : 0..MaxTxid, gen : 0..MaxGen, status : Status]]
  /\ sel \in Slots
  /\ gens \in Seq([txid : 0..MaxTxid, root : Pages \cup {Nil},
                   store : SUBSET [key : Keys, kind : Kinds]])
  /\ Len(gens) \in 1..MaxGen
  /\ free \in SUBSET Pages
  /\ pending \in SUBSET Pages
  /\ rpins \in [Readers -> 0..MaxGen]
  /\ rroots \in [Readers -> Pages \cup {Nil}]
  /\ rmaps \in [Readers -> 0..MaxMapGen]
  /\ dbMap \in 0..MaxMapGen
  /\ dbOpen \in BOOLEAN
  /\ handleGen \in [Handles -> 1..MaxGen]
  /\ handleOpen \in [Handles -> BOOLEAN]
  /\ handleView \in [Handles -> 0..MaxGen]
  /\ txActive \in BOOLEAN
  /\ staging \in SUBSET [key : Keys, kind : KindsW]
  /\ leaves \in [Leafs -> SUBSET Keys]
  /\ linked \in SUBSET Leafs
  /\ dirty \in SUBSET Leafs
  /\ repairNeeded \in BOOLEAN
  /\ step \in 0..MaxStep

SelectionHighestValid ==
  /\ meta[sel].status = "valid"
  /\ \A s \in Slots : meta[s].status = "valid" => meta[s].txid <= meta[sel].txid

SelectionIsLatest ==
  /\ meta[sel].gen = Len(gens)
  /\ meta[sel].txid = gens[Len(gens)].txid

HistoryMonotone ==
  \A i, j \in 1..Len(gens) : i < j => gens[i].txid < gens[j].txid

NoDuplicateCommittedKeys ==
  \A i \in 1..Len(gens) : UniqueStore(gens[i].store)

CurRootAllocated ==
  gens[Len(gens)].root = Nil \/ gens[Len(gens)].root \notin free

FreelistDisjoint == free \cap pending = {}

NoReuseOfPinned ==
  \A r \in Readers : rpins[r] > 0 => rroots[r] \notin free

ReaderPinned ==
  \A r \in Readers :
    rpins[r] > 0 => rpins[r] <= Len(gens) /\ rroots[r] = gens[rpins[r]].root

ReaderMapMonotone ==
  \A r \in Readers : rmaps[r] <= dbMap

FixedLockOrder == LockPrefix

HandlePinned ==
  \A h \in Handles : handleView[h] = 0 \/ handleView[h] = handleGen[h]

HandleNotAhead ==
  \A h \in Handles : handleGen[h] <= Len(gens) /\ handleView[h] <= Len(gens)

ClosedHandlesDisabled ==
  ~dbOpen => \A h \in Handles : ~handleOpen[h]

LeavesDisjoint ==
  \A i, j \in Leafs : i /= j => leaves[i] \cap leaves[j] = {}

OrderedLeaves ==
  \A i, j \in linked :
    i < j => \A a \in leaves[i], b \in leaves[j] : a < b

NoLostKeys ==
  \A l \in Leafs : leaves[l] \subseteq AllLinkedKeys

RepairedAtRest ==
  ~repairNeeded => linked = {l \in Leafs : leaves[l] /= {}}

TornNeverCommitted ==
  \A i \in 1..Len(gens) :
    \A e \in gens[i].store : e.kind \in Kinds

Safety ==
  /\ TypeOK
  /\ SelectionHighestValid
  /\ SelectionIsLatest
  /\ HistoryMonotone
  /\ NoDuplicateCommittedKeys
  /\ CurRootAllocated
  /\ FreelistDisjoint
  /\ NoReuseOfPinned
  /\ ReaderPinned
  /\ ReaderMapMonotone
  /\ FixedLockOrder
  /\ HandlePinned
  /\ HandleNotAhead
  /\ ClosedHandlesDisabled
  /\ LeavesDisjoint
  /\ OrderedLeaves
  /\ NoLostKeys
  /\ RepairedAtRest
  /\ TornNeverCommitted

============================================================================
