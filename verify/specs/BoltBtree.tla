--------------------------- MODULE BoltBtree ---------------------------
(***************************************************************************
 * Coupled commit + B+tree model of boltdb-rs (bbolt v1.4.0), ED5 /        *
 * task T323. EXTENDS the shared BoltCommon definitions and extends the    *
 * commit state (metadata slots, generations, pending/free pages, reader   *
 * pins, mapping, handles) with a two-level tree: nodes carry a level,     *
 * ordered keys, a parent, a backing page, and a dirty flag. `diskKeys`    *
 * holds the content stored on each page; `SpillNode` writes a dirty node  *
 * to a fresh page; `PublishTree` publishes the root page set as the new   *
 * generation and reads the committed key set back from disk.              *
 *                                                                         *
 * Tree actions: PutKey, DeleteKey, SplitNode, MergeNodes (the             *
 * key-adjacent pair; survivor is the union; the removed page goes to       *
 * `pending`), RemoveEmptyNode, CollapseRoot, SpillNode, PublishTree.      *
 * Invariants: OrderedLeaves, SeparatorIsFirstChild,                       *
 * ReachableEqualsStaged, NoPageZeroReference, LiveFreeDisjoint,           *
 * FreedExactlyOnce, MergedPairAdjacent.                                   *
 *                                                                         *
 * Defective variants, enabled only through the `Defects` constant:        *
 *   SiblingByAccessOrder   -> MergeNodesByAccessOrder   (OrderedLeaves)   *
 *   SurvivorNotRewritten   -> MergeNodesNotRewritten /                    *
 *                             PublishTreeWithDirtySurvivor                *
 *                                             (ReachableEqualsStaged)     *
 *   PlaceholderSeparator   -> PublishTreeWithPlaceholder (NoPageZero...)  *
 *   PagesDroppedOnRemove   -> RemoveEmptyNodeDroppingPage (FreedExactly)  *
 *   FreeFromStaleSnapshot  -> ReleaseFromStaleSnapshot  (NoReuseOfPinned) *
 *   NoDataSync             -> DataSyncLost        (MetaNeverAheadOfData) *
 *   PinAfterSnapshot       -> BeginReadPinOnly + BeginReadSnapshotLate    *
 *                                             (PinWithSnapshot)           *
 ***************************************************************************)
EXTENDS BoltCommon

CONSTANTS MaxNodes

NodeIds == 1..MaxNodes

VARIABLES
  held, meta, sel, gens, free, pending, dataOnDisk,
  rpins, rroots, rmaps, dbMap, dbOpen,
  handleGen, handleOpen, handleView, txActive,
  rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent, nodeDirty,
  diskKeys, mergeSeen, mergeAdjacent, saved, step

vars == <<held, meta, sel, gens, free, pending, dataOnDisk,
          rpins, rroots, rmaps, dbMap, dbOpen,
          handleGen, handleOpen, handleView, txActive,
          rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent, nodeDirty,
          diskKeys, mergeSeen, mergeAdjacent, saved, step>>

MaxStep == 12

BtreeGen == [slot : Slots, txid : 0..MaxTxid, root : Pages \cup {Nil},
             pages : SUBSET (Pages \cup {Nil}), keys : SUBSET Keys]

LastGen == Len(gens)

\* ----------------------------------------------------------------------------
\* Derived tree operators.
\* ----------------------------------------------------------------------------
LiveNodes == {n \in NodeIds : live[n]}
LeafNodes == {n \in LiveNodes : nodeLevel[n] = 0}
BranchNodes == {n \in LiveNodes : nodeLevel[n] = 1}
Children(b) == {n \in LiveNodes : nodeParent[n] = b}
NonEmptyChildren(b) == {n \in Children(b) : nodeKeys[n] # {}}
NonEmptyLeaves == {n \in LeafNodes : nodeKeys[n] # {}}
AllTreeKeys == UNION {nodeKeys[n] : n \in LeafNodes}
OwnedPages == {nodePage[n] : n \in LiveNodes} \ {Nil}
TreeNodes == {rootId} \cup Children(rootId)
PagesReady ==
  \A n \in TreeNodes : nodePage[n] # Nil /\ ~nodeDirty[n]
KeysOnDisk == UNION { (IF nodePage[n] = Nil THEN {} ELSE diskKeys[nodePage[n]]) : n \in TreeNodes}
LeftmostNonEmptyChild(b) ==
  CHOOSE c \in NonEmptyChildren(b) :
    \A x \in NonEmptyChildren(b) : MinKey(nodeKeys[x]) >= MinKey(nodeKeys[c])

\* ----------------------------------------------------------------------------
\* Initial state: one leaf node on page 1; every other page free.
\* ----------------------------------------------------------------------------
Init ==
  /\ held = {}
  /\ sel \in Slots
  /\ meta = [s \in Slots |->
        [txid |-> 0, gen |-> 1, status |-> IF s = sel THEN "valid" ELSE "invalid"]]
  /\ gens = << [slot |-> sel, txid |-> 0, root |-> 1, pages |-> {1}, keys |-> {}] >>
  /\ free = Pages \ {1}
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
  /\ rootId = 1
  /\ live = [n \in NodeIds |-> n = 1]
  /\ nodePage = [n \in NodeIds |-> IF n = 1 THEN 1 ELSE Nil]
  /\ nodeLevel = [n \in NodeIds |-> 0]
  /\ nodeKeys = [n \in NodeIds |-> {}]
  /\ nodeParent = [n \in NodeIds |-> 0]
  /\ nodeDirty = [n \in NodeIds |-> FALSE]
  /\ diskKeys = [p \in Pages |-> {}]
  /\ mergeSeen = FALSE
  /\ mergeAdjacent = TRUE
  /\ saved = [rootId |-> 1, live |-> [n \in NodeIds |-> n = 1], nodePage |-> [n \in NodeIds |-> IF n = 1 THEN 1 ELSE Nil], nodeLevel |-> [n \in NodeIds |-> 0], nodeKeys |-> [n \in NodeIds |-> {}], nodeParent |-> [n \in NodeIds |-> 0], nodeDirty |-> [n \in NodeIds |-> FALSE], pending |-> {}, free |-> Pages \ {1}]
  /\ step = 0

\* ----------------------------------------------------------------------------
\* Locks, readers, mapping, handles (same protocol as BoltCommit).
\* ----------------------------------------------------------------------------
AcquireWriter ==
  /\ held = {}
  /\ held' = {"writer"}
  /\ UNCHANGED <<meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

AcquireMeta ==
  /\ held = {"writer"}
  /\ held' = {"writer", "meta"}
  /\ UNCHANGED <<gens, free, pending, dataOnDisk, sel, meta,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

AcquireMmap ==
  /\ held = {"writer", "meta"}
  /\ held' = {"writer", "meta", "mmap"}
  /\ UNCHANGED <<gens, free, pending, dataOnDisk, sel, meta,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

ReleaseLocks ==
  /\ ~txActive
  /\ held # {}
  /\ held' = {}
  /\ UNCHANGED <<gens, free, pending, dataOnDisk, sel, meta,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

BeginRead(r) ==
  /\ r \in Readers
  /\ dbOpen
  /\ rpins[r] = 0
  /\ rpins' = [rpins EXCEPT ![r] = meta[sel].gen]
  /\ rroots' = [rroots EXCEPT ![r] = gens[meta[sel].gen].root]
  /\ rmaps' = [rmaps EXCEPT ![r] = dbMap]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

\* Defect PinAfterSnapshot, step one: pin without the snapshot.
BeginReadPinOnly ==
  /\ DefectOn("PinAfterSnapshot")
  /\ \E r \in Readers :
       /\ dbOpen
       /\ rpins[r] = 0
       /\ rpins' = [rpins EXCEPT ![r] = meta[sel].gen]
       /\ UNCHANGED <<rroots
                 , saved>>
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

\* Defect PinAfterSnapshot, step two: snapshot after the pin.
BeginReadSnapshotLate ==
  /\ DefectOn("PinAfterSnapshot")
  /\ \E r \in Readers :
       /\ rpins[r] > 0
       /\ rroots[r] = Nil
       /\ rroots' = [rroots EXCEPT ![r] = gens[rpins[r]].root]
       /\ UNCHANGED <<rpins
                 , saved>>
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

EndRead(r) ==
  /\ r \in Readers
  /\ rpins[r] > 0
  /\ rpins' = [rpins EXCEPT ![r] = 0]
  /\ rroots' = [rroots EXCEPT ![r] = Nil]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk, rmaps, dbMap,
                 dbOpen, handleGen, handleOpen, handleView, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

Remap ==
  /\ dbMap < MaxMapGen
  /\ dbMap' = dbMap + 1
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

BeginWrite ==
  /\ ~txActive
  /\ dbOpen
  /\ held = {}
  /\ txActive' = TRUE
  /\ held' = {"writer"}
  /\ saved' = [rootId |-> rootId, live |-> live, nodePage |-> nodePage,
                nodeLevel |-> nodeLevel, nodeKeys |-> nodeKeys,
                nodeParent |-> nodeParent, nodeDirty |-> nodeDirty,
                pending |-> pending, free |-> free]
  /\ UNCHANGED <<meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent>>

\* ----------------------------------------------------------------------------
\* Tree edits (staged, in memory). Keys are Naturals: PutKey appends a key
\* strictly right of everything (into the rightmost non-empty leaf, or an
\* empty leaf which then becomes the rightmost and gains its separator);
\* DeleteKey removes the maximum key of a leaf and, when that empties a
\* non-root leaf, drops the leaf's separator in the same step.
\* ----------------------------------------------------------------------------
PutKey(k) ==
  /\ txActive
  /\ k \in Keys
  /\ k \notin AllTreeKeys
  /\ \A c \in NonEmptyLeaves : k > MaxKey(nodeKeys[c])
  /\ \E n \in LeafNodes :
       /\ \/ ( /\ nodeKeys[n] # {}
               /\ \A c \in NonEmptyLeaves : MinKey(nodeKeys[c]) <= MinKey(nodeKeys[n]) )
          \/ nodeKeys[n] = {}
       /\ LET p == nodeParent[n]
              addSep == /\ nodeKeys[n] = {}
                        /\ p # 0
          IN
          nodeKeys' = IF addSep
            THEN [nodeKeys EXCEPT ![n] = nodeKeys[n] \cup {k},
                  ![p] = nodeKeys[p] \cup {k}]
            ELSE [nodeKeys EXCEPT ![n] = nodeKeys[n] \cup {k}]
       /\ nodeDirty' = [nodeDirty EXCEPT ![n] = TRUE]
       /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                      rpins, rroots, rmaps, dbMap, dbOpen,
                      handleGen, handleOpen, handleView, txActive,
                      rootId, live, nodePage, nodeLevel, nodeParent,
                      diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

DeleteKey(k) ==
  /\ txActive
  /\ k \in Keys
  /\ \E n \in LeafNodes :
       /\ k \in nodeKeys[n]
       /\ k = MaxKey(nodeKeys[n])
       /\ nodeKeys' =
            IF /\ nodeKeys[n] = {k}
               /\ nodeParent[n] # 0
            THEN [nodeKeys EXCEPT ![n] = {},
                  ![nodeParent[n]] = nodeKeys[nodeParent[n]] \ {k}]
            ELSE [nodeKeys EXCEPT ![n] = nodeKeys[n] \ {k}]
       /\ nodeDirty' = [nodeDirty EXCEPT ![n] = TRUE]
       /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                      rpins, rroots, rmaps, dbMap, dbOpen,
                      handleGen, handleOpen, handleView, txActive,
                      rootId, live, nodePage, nodeLevel, nodeParent,
                      diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

\* ----------------------------------------------------------------------------
\* SplitNode: the upper part of a leaf moves to a fresh in-memory node (page
\* Nil) under the branch root, which gains the new separator; splitting the
\* root leaf instead creates a new branch root. A separator enters the parent
\* immediately, but the committed branch entry exists only once every node
\* has a page (the clean PublishTree requires PagesReady; the
\* PlaceholderSeparator defect publishes early).
\* ----------------------------------------------------------------------------
SplitNode ==
  /\ txActive
  /\ rootId \in BranchNodes
  /\ \E L \in LeafNodes :
     \E S \in SUBSET nodeKeys[L] :
       \E slot \in {s \in NodeIds : ~live[s]} :
         /\ nodeParent[L] = rootId
         /\ S # {}
         /\ S # nodeKeys[L]
         /\ MinKey(S) > MaxKey(nodeKeys[L] \ S)
         /\ nodeKeys' = [nodeKeys EXCEPT
              ![L] = nodeKeys[L] \ S,
              ![slot] = S,
              ![rootId] = nodeKeys[rootId] \cup {MinKey(S)}]
         /\ live' = [live EXCEPT ![slot] = TRUE]
         /\ nodeLevel' = [nodeLevel EXCEPT ![slot] = 0]
         /\ nodePage' = [nodePage EXCEPT ![slot] = Nil]
         /\ nodeDirty' = [nodeDirty EXCEPT ![slot] = TRUE, ![L] = TRUE]
         /\ nodeParent' = [nodeParent EXCEPT ![slot] = rootId]
         /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                        rpins, rroots, rmaps, dbMap, dbOpen,
                        handleGen, handleOpen, handleView, txActive,
                        rootId, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

SplitRootLeaf ==
  /\ txActive
  /\ rootId \in LeafNodes
  /\ \E L \in LeafNodes :
     \E S \in SUBSET nodeKeys[L] :
       \E pair \in {<<x, y>> \in NodeIds \X NodeIds :
                      x # y /\ ~live[x] /\ ~live[y]} :
         /\ L = rootId
         /\ S # {}
         /\ S # nodeKeys[L]
         /\ MinKey(S) > MaxKey(nodeKeys[L] \ S)
         /\ LET slot == pair[1]
                bslot == pair[2]
            IN
              /\ nodeKeys' = [nodeKeys EXCEPT
                   ![L] = nodeKeys[L] \ S,
                   ![slot] = S,
                   ![bslot] = {MinKey(S)}]
              /\ live' = [live EXCEPT ![slot] = TRUE, ![bslot] = TRUE]
              /\ nodeLevel' = [nodeLevel EXCEPT ![slot] = 0, ![bslot] = 1]
              /\ nodePage' = [nodePage EXCEPT ![slot] = Nil, ![bslot] = Nil]
              /\ nodeDirty' = [nodeDirty EXCEPT
                   ![slot] = TRUE, ![bslot] = TRUE, ![L] = TRUE]
              /\ nodeParent' = [nodeParent EXCEPT
                   ![L] = bslot, ![slot] = bslot, ![bslot] = 0]
              /\ rootId' = bslot
         /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                        rpins, rroots, rmaps, dbMap, dbOpen,
                        handleGen, handleOpen, handleView, txActive,
                        diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

\* ----------------------------------------------------------------------------
\* MergeNodes: merge the key-adjacent pair into the left survivor (the
\* union), mark the survivor dirty (it must be rewritten), retire the
\* removed page to `pending`, and drop the removed leaf's separator.
\* ----------------------------------------------------------------------------
AdjacentPair(a, b) ==
  /\ a # b
  /\ nodeKeys[a] # {}
  /\ nodeKeys[b] # {}
  /\ MaxKey(nodeKeys[a]) < MinKey(nodeKeys[b])
  /\ \A c \in NonEmptyLeaves :
       ~ /\ MaxKey(nodeKeys[a]) < MinKey(nodeKeys[c])
         /\ MaxKey(nodeKeys[c]) < MinKey(nodeKeys[b])

\* Merge b into a. Both leaves are children of the branch root, so the
\* removed leaf's separator is dropped in the same step.
MergeInto(a, b) ==
  /\ live' = [live EXCEPT ![b] = FALSE]
  /\ nodeDirty' = [nodeDirty EXCEPT ![a] = TRUE]
  /\ pending' = IF nodePage[b] = Nil
                  THEN pending
                  ELSE pending \cup {nodePage[b]}
  /\ nodeKeys' = IF nodeParent[b] # 0
       THEN [nodeKeys EXCEPT
               ![a] = nodeKeys[a] \cup nodeKeys[b],
               ![nodeParent[b]] =
                 nodeKeys[nodeParent[b]] \ {MinKey(nodeKeys[b])}]
       ELSE [nodeKeys EXCEPT ![a] = nodeKeys[a] \cup nodeKeys[b]]

MergeNodes ==
  /\ txActive
  /\ \E a, b \in LeafNodes :
       /\ AdjacentPair(a, b)
       /\ MergeInto(a, b)
       /\ mergeSeen' = TRUE
       /\ mergeAdjacent' = TRUE
       /\ UNCHANGED <<held, meta, sel, gens, free, dataOnDisk,
                      rpins, rroots, rmaps, dbMap, dbOpen,
                      handleGen, handleOpen, handleView, txActive,
                      rootId, nodePage, nodeLevel, nodeParent,
                      diskKeys
                 , saved>>

\* Defect SiblingByAccessOrder: the sibling is chosen by access order, so a
\* non-adjacent pair can be merged and the committed key ranges interleave.
MergeNodesByAccessOrder ==
  /\ DefectOn("SiblingByAccessOrder")
  /\ txActive
  /\ \E a, b \in LeafNodes :
       /\ a # b
       /\ nodeKeys[a] # {}
       /\ nodeKeys[b] # {}
       /\ MergeInto(a, b)
       /\ mergeSeen' = TRUE
       /\ mergeAdjacent' = FALSE
       /\ UNCHANGED <<held, meta, sel, gens, free, dataOnDisk,
                      rpins, rroots, rmaps, dbMap, dbOpen,
                      handleGen, handleOpen, handleView, txActive,
                      rootId, nodePage, nodeLevel, nodeParent,
                      diskKeys
                 , saved>>

\* Defect SurvivorNotRewritten: an adjacent merge that never marks the
\* survivor dirty, so the absorbed keys are never written to its page.
MergeNodesNotRewritten ==
  /\ DefectOn("SurvivorNotRewritten")
  /\ txActive
  /\ \E a, b \in LeafNodes :
       /\ AdjacentPair(a, b)
       /\ live' = [live EXCEPT ![b] = FALSE]
       /\ pending' = IF nodePage[b] = Nil
                       THEN pending
                       ELSE pending \cup {nodePage[b]}
       /\ nodeKeys' = IF nodeParent[b] # 0
            THEN [nodeKeys EXCEPT
                    ![a] = nodeKeys[a] \cup nodeKeys[b],
                    ![nodeParent[b]] =
                      nodeKeys[nodeParent[b]] \ {MinKey(nodeKeys[b])}]
            ELSE [nodeKeys EXCEPT ![a] = nodeKeys[a] \cup nodeKeys[b]]
       /\ mergeSeen' = TRUE
       /\ mergeAdjacent' = TRUE
       /\ UNCHANGED <<held, meta, sel, gens, free, dataOnDisk,
                      rpins, rroots, rmaps, dbMap, dbOpen,
                      handleGen, handleOpen, handleView, txActive,
                      rootId, nodePage, nodeLevel, nodeParent, nodeDirty,
                      diskKeys
                 , saved>>

\* ----------------------------------------------------------------------------
\* RemoveEmptyNode / CollapseRoot. The clean actions return the removed page
\* to `pending`; the PagesDroppedOnRemove variant drops it.
\* ----------------------------------------------------------------------------
RemoveEmptyNodeBody(dropPage) ==
  \E n \in LeafNodes :
    /\ nodeKeys[n] = {}
    /\ n # rootId
    /\ Cardinality(Children(nodeParent[n])) >= 2
    /\ live' = [live EXCEPT ![n] = FALSE]
    /\ pending' = IF dropPage \/ nodePage[n] = Nil
                    THEN pending
                    ELSE pending \cup {nodePage[n]}

RemoveEmptyNode ==
  /\ txActive
  /\ RemoveEmptyNodeBody(FALSE)
  /\ UNCHANGED <<held, meta, sel, gens, free, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 rootId, nodePage, nodeLevel, nodeKeys, nodeParent, nodeDirty,
                 diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

RemoveEmptyNodeDroppingPage ==
  /\ DefectOn("PagesDroppedOnRemove")
  /\ txActive
  /\ RemoveEmptyNodeBody(TRUE)
  /\ UNCHANGED <<held, meta, sel, gens, free, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 rootId, nodePage, nodeLevel, nodeKeys, nodeParent, nodeDirty,
                 diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

CollapseRoot ==
  /\ txActive
  /\ rootId \in BranchNodes
  /\ Cardinality(Children(rootId)) = 1
  /\ \E c \in Children(rootId) :
       /\ live' = [live EXCEPT ![rootId] = FALSE]
       /\ nodeParent' = [nodeParent EXCEPT ![c] = 0]
       /\ rootId' = c
       /\ pending' = IF nodePage[rootId] = Nil
                       THEN pending
                       ELSE pending \cup {nodePage[rootId]}
       /\ UNCHANGED <<held, meta, sel, gens, free, dataOnDisk,
                      rpins, rroots, rmaps, dbMap, dbOpen,
                      handleGen, handleOpen, handleView, txActive,
                      nodePage, nodeLevel, nodeKeys, nodeDirty,
                      diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

\* ----------------------------------------------------------------------------
\* SpillNode: a dirty node is rewritten to a fresh page; its old page goes to
\* `pending`; the on-disk content of the fresh page becomes the node's keys.
\* ----------------------------------------------------------------------------
SpillNode(n) ==
  /\ txActive
  /\ n \in LiveNodes
  /\ nodeDirty[n]
  /\ \E p \in free :
       /\ free' = free \ {p}
       /\ pending' = IF nodePage[n] = Nil
                       THEN pending
                       ELSE pending \cup {nodePage[n]}
       /\ nodePage' = [nodePage EXCEPT ![n] = p]
       /\ diskKeys' = [diskKeys EXCEPT ![p] = nodeKeys[n]]
       /\ nodeDirty' = [nodeDirty EXCEPT ![n] = FALSE]
       /\ UNCHANGED <<held, meta, sel, gens, dataOnDisk,
                      rpins, rroots, rmaps, dbMap, dbOpen,
                      handleGen, handleOpen, handleView, txActive,
                      rootId, live, nodeLevel, nodeKeys, nodeParent,
                      mergeSeen, mergeAdjacent
                 , saved>>

\* ----------------------------------------------------------------------------
\* PublishTree: the root page set becomes the generation's root; the committed
\* key set is read back from disk. The clean action requires every reachable
\* node spilled and clean; the defect variants publish without that.
\* ----------------------------------------------------------------------------
PublishBody(sync) ==
  \E target \in Slots :
    LET T == meta[sel].txid + 1
    IN
      /\ target = (IF DefectOn("PublishByParity") THEN T % 2 ELSE 1 - sel)
      /\ gens' = Append(gens,
             [slot |-> target, txid |-> T, root |-> nodePage[rootId],
              pages |-> {nodePage[n] : n \in TreeNodes},
              keys |-> KeysOnDisk])
      /\ meta' = [meta EXCEPT ![target] =
           [txid |-> T, gen |-> LastGen + 1, status |-> "valid"]]
      /\ sel' = target
      /\ dataOnDisk' = IF sync THEN dataOnDisk \cup {LastGen + 1}
                                  ELSE dataOnDisk
      /\ txActive' = FALSE
      /\ held' = {}

PublishTree ==
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ LastGen < MaxGen
  /\ meta[sel].txid < MaxTxid
  /\ PagesReady
  /\ PublishBody(TRUE)
  /\ UNCHANGED <<free, pending, rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

\* Defect PlaceholderSeparator: publish while some reachable node has no
\* page, so a committed branch entry points to page zero.
PublishTreeWithPlaceholder ==
  /\ DefectOn("PlaceholderSeparator")
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ LastGen < MaxGen
  /\ meta[sel].txid < MaxTxid
  /\ \E n \in TreeNodes : nodePage[n] = Nil
  /\ PublishBody(TRUE)
  /\ UNCHANGED <<free, pending, rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

\* Defect SurvivorNotRewritten: publish while a reachable node is still
\* dirty, so the committed key set (read from disk) misses its staged keys.
PublishTreeWithDirtySurvivor ==
  /\ DefectOn("SurvivorNotRewritten")
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ LastGen < MaxGen
  /\ meta[sel].txid < MaxTxid
  /\ \A n \in TreeNodes : nodePage[n] # Nil
  /\ \E n \in TreeNodes : nodeDirty[n]
  /\ PublishBody(TRUE)
  /\ UNCHANGED <<free, pending, rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

\* Defect NoDataSync: publish without the data sync.
DataSyncLost ==
  /\ DefectOn("NoDataSync")
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ LastGen < MaxGen
  /\ meta[sel].txid < MaxTxid
  /\ PagesReady
  /\ PublishBody(FALSE)
  /\ UNCHANGED <<free, pending, rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

\* ----------------------------------------------------------------------------
\* Pending release (clean and stale), commit failure, rollback, handles.
\* ----------------------------------------------------------------------------
PinnedPages == UNION {gens[rpins[r]].pages : r \in {x \in Readers : rpins[x] > 0}}

ReleasePending ==
  /\ ~txActive
  /\ \E p \in (pending \ PinnedPages) :
       /\ free' = free \cup {p}
       /\ pending' = pending \ {p}
  /\ UNCHANGED <<held, meta, sel, gens, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

ReleaseFromStaleSnapshot ==
  /\ DefectOn("FreeFromStaleSnapshot")
  /\ pending # {}
  /\ \E p \in pending :
       /\ free' = free \cup {p}
       /\ pending' = pending \ {p}
  /\ UNCHANGED <<held, meta, sel, gens, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

CommitFailure ==
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ LET target == 1 - sel IN
       /\ meta' = [meta EXCEPT ![target] = [meta[target] EXCEPT !.status = "torn"]]
       /\ sel' = sel
       /\ gens' = gens
       /\ dataOnDisk' = dataOnDisk
       /\ txActive' = FALSE
       /\ held' = {}
  /\ rootId' = saved.rootId
  /\ live' = saved.live
  /\ nodePage' = saved.nodePage
  /\ nodeLevel' = saved.nodeLevel
  /\ nodeKeys' = saved.nodeKeys
  /\ nodeParent' = saved.nodeParent
  /\ nodeDirty' = saved.nodeDirty
  /\ pending' = saved.pending
  /\ free' = saved.free
       /\ UNCHANGED <<rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 diskKeys, mergeSeen, mergeAdjacent, saved>>

CommitResizeFailure ==
  /\ txActive
  /\ held = {"writer", "meta", "mmap"}
  /\ (free = {} \/ dbMap = MaxMapGen)
  /\ txActive' = FALSE
  /\ held' = {}
  /\ rootId' = saved.rootId
  /\ live' = saved.live
  /\ nodePage' = saved.nodePage
  /\ nodeLevel' = saved.nodeLevel
  /\ nodeKeys' = saved.nodeKeys
  /\ nodeParent' = saved.nodeParent
  /\ nodeDirty' = saved.nodeDirty
  /\ pending' = saved.pending
  /\ free' = saved.free
  /\ UNCHANGED <<meta, sel, gens, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 diskKeys, mergeSeen, mergeAdjacent, saved>>

Rollback ==
  /\ txActive
  /\ txActive' = FALSE
  /\ held' = {}
  /\ rootId' = saved.rootId
  /\ live' = saved.live
  /\ nodePage' = saved.nodePage
  /\ nodeLevel' = saved.nodeLevel
  /\ nodeKeys' = saved.nodeKeys
  /\ nodeParent' = saved.nodeParent
  /\ nodeDirty' = saved.nodeDirty
  /\ pending' = saved.pending
  /\ free' = saved.free
  /\ UNCHANGED <<meta, sel, gens, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, handleView,
                 diskKeys, mergeSeen, mergeAdjacent, saved>>

UseHandle(h) ==
  /\ h \in Handles
  /\ dbOpen
  /\ handleOpen[h]
  /\ handleGen[h] <= LastGen
  /\ handleView' = [handleView EXCEPT ![h] = handleGen[h]]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, dbOpen,
                 handleGen, handleOpen, txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

CloseDB ==
  /\ dbOpen
  /\ ~txActive
  /\ \A r \in Readers : rpins[r] = 0
  /\ dbOpen' = FALSE
  /\ handleOpen' = [h \in Handles |-> FALSE]
  /\ handleView' = [h \in Handles |-> 0]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap, handleGen,
                 txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

ReopenDB ==
  /\ ~dbOpen
  /\ dbOpen' = TRUE
  /\ handleGen' = [h \in Handles |-> LastGen]
  /\ handleOpen' = [h \in Handles |-> TRUE]
  /\ handleView' = [h \in Handles |-> 0]
  /\ UNCHANGED <<held, meta, sel, gens, free, pending, dataOnDisk,
                 rpins, rroots, rmaps, dbMap,
                 txActive,
                 rootId, live, nodePage, nodeLevel, nodeKeys, nodeParent,
                 nodeDirty, diskKeys, mergeSeen, mergeAdjacent
                 , saved>>

\* ----------------------------------------------------------------------------
\* Next / specification
\* ----------------------------------------------------------------------------
Next ==
  \/ ( /\ step < MaxStep
       /\ ( \/ AcquireWriter \/ AcquireMeta \/ AcquireMmap \/ ReleaseLocks
          \/ (\E r \in Readers : BeginRead(r)) \/ (\E r \in Readers : EndRead(r))
          \/ BeginReadPinOnly \/ BeginReadSnapshotLate
          \/ Remap \/ BeginWrite
          \/ (\E k \in Keys : PutKey(k)) \/ (\E k \in Keys : DeleteKey(k))
          \/ SplitNode \/ SplitRootLeaf
          \/ MergeNodes \/ MergeNodesByAccessOrder \/ MergeNodesNotRewritten
          \/ RemoveEmptyNode \/ RemoveEmptyNodeDroppingPage
          \/ CollapseRoot
          \/ (\E n \in NodeIds : SpillNode(n))
          \/ PublishTree \/ PublishTreeWithPlaceholder
          \/ PublishTreeWithDirtySurvivor \/ DataSyncLost
          \/ ReleasePending \/ ReleaseFromStaleSnapshot
          \/ CommitFailure \/ CommitResizeFailure \/ Rollback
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
  /\ gens \in Seq(BtreeGen)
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
  /\ rootId \in NodeIds \cup {Nil}
  /\ live \in [NodeIds -> BOOLEAN]
  /\ nodePage \in [NodeIds -> Pages \cup {Nil}]
  /\ nodeLevel \in [NodeIds -> {0, 1}]
  /\ nodeKeys \in [NodeIds -> SUBSET Keys]
  /\ nodeParent \in [NodeIds -> 0..MaxNodes]
  /\ nodeDirty \in [NodeIds -> BOOLEAN]
  /\ diskKeys \in [Pages -> SUBSET Keys]
  /\ mergeSeen \in BOOLEAN
  /\ mergeAdjacent \in BOOLEAN
  /\ step \in 0..MaxStep

NoPageZeroReference ==
  \A i \in 1..Len(gens) : gens[i].root # Nil /\ Nil \notin gens[i].pages

OrderedLeaves ==
  \A a, b \in NonEmptyLeaves :
    a # b => \/ MaxKey(nodeKeys[a]) < MinKey(nodeKeys[b])
             \/ MaxKey(nodeKeys[b]) < MinKey(nodeKeys[a])

SeparatorIsFirstChild ==
  \A b \in BranchNodes :
    LET S == nodeKeys[b]
        C == NonEmptyChildren(b)
    IN
      /\ ( C = {} => S = {} )
      /\ \A s \in S : \E c \in C : MinKey(nodeKeys[c]) = s
      /\ \A c \in C :
           ( MinKey(nodeKeys[c]) > MinKey(nodeKeys[LeftmostNonEmptyChild(b)]) )
             => MinKey(nodeKeys[c]) \in S

\* At rest (no write transaction), every reachable node's on-disk content
\* equals its staged keys: what is reachable from the published tree is
\* exactly what the transaction staged.
ReachableEqualsStaged ==
  txActive \/ (\A n \in LeafNodes :
                 /\ (nodeKeys[n] = {} \/ nodePage[n] # Nil)
                 /\ (nodeKeys[n] = {} \/ diskKeys[nodePage[n]] = nodeKeys[n]))

LiveFreeDisjoint ==
  /\ OwnedPages \cap (free \cup pending) = {}
  /\ PendingFreeDisjoint(free, pending)

FreedExactlyOnce ==
  /\ PendingFreeDisjoint(free, pending)
  /\ \A p \in Pages : p \in (OwnedPages \cup pending \cup free)

MergedPairAdjacent == ~mergeSeen \/ mergeAdjacent

MetaNeverAheadOfData ==
  \A s \in Slots : meta[s].status = "valid" => meta[s].gen \in dataOnDisk

SelectionHighestValid ==
  /\ meta[sel].status = "valid"
  /\ \A s \in Slots : meta[s].status = "valid" => meta[s].txid <= meta[sel].txid

SelectionIsLatest ==
  /\ meta[sel].gen = LastGen
  /\ meta[sel].txid = gens[LastGen].txid

NoReuseOfPinned ==
  PinnedPages \cap free = {}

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
  /\ NoPageZeroReference
  /\ OrderedLeaves
  /\ SeparatorIsFirstChild
  /\ ReachableEqualsStaged
  /\ LiveFreeDisjoint
  /\ FreedExactlyOnce
  /\ MergedPairAdjacent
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
