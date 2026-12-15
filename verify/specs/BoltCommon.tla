--------------------------- MODULE BoltCommon ---------------------------
(***************************************************************************
 * Shared definitions for the two coupled boltdb-rs TLA+ models            *
 * (BoltCommit and BoltBtree, ED5 / tasks T322-T324).                      *
 *                                                                         *
 * This module owns the shared key order, the generation record, the page  *
 * set, and the pending/free rule with reader pins. It declares every      *
 * CONSTANT both models need so each .cfg binds one complete constant      *
 * assignment.                                                             *
 *                                                                         *
 * Non-vacuity is by construction: each model takes a CONSTANT `Defects`   *
 * (a subset of AllDefects). A defective action variant is enabled only    *
 * when its defect is selected, and `scripts/verify.sh tla` requires a     *
 * violation of the invariant declared in outcomes.json exactly when the   *
 * defect is enabled, and a clean run with none.                           *
 ***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Pages, Nil, Readers, Keys, Handles,
          MaxTxid, MaxGen, MaxMapGen,
          MaxBatchCommits, MaxBatchRetries, Defects

Slots == {0, 1}
Status == {"valid", "invalid", "torn"}
Kinds == {"record", "bucket"}
Resources == {"writer", "meta", "mmap"}

\* The seven review defects (ERF-001 to ERF-004, ERF-007 to ERF-009).
AllDefects ==
  {"SiblingByAccessOrder", "SurvivorNotRewritten", "PlaceholderSeparator",
   "PagesDroppedOnRemove", "FreeFromStaleSnapshot", "NoDataSync",
   "PinAfterSnapshot"}

DefectOn(name) == name \in Defects

\* ----------------------------------------------------------------------------
\* Key order: Keys are Naturals, so < is the key order. Every use is guarded
\* by a non-empty set because CHOOSE over {} is arbitrary but defined.
\* ----------------------------------------------------------------------------
MaxKey(S) == CHOOSE k \in S : \A x \in S : x <= k
MinKey(S) == CHOOSE k \in S : \A x \in S : k <= x

\* ----------------------------------------------------------------------------
\* Generation record (logical commit) and its store helpers.
\* ----------------------------------------------------------------------------
GenerationStore == [key : Keys, kind : Kinds]
Generation == [txid : 0..MaxTxid, root : Pages \cup {Nil},
               store : SUBSET GenerationStore]

Present(S) == {e \in S : e.kind \in Kinds}
UniqueStore(S) == \A a, b \in S : a.key = b.key => a = b
StoreKeys(S) == {e.key : e \in S}

\* ----------------------------------------------------------------------------
\* Page set and the pending/free rule. A pending page may be released to the
\* free set only when no open reader pins it as its snapshot root.
\* ----------------------------------------------------------------------------
PendingFreeDisjoint(fr, pd) == fr \cap pd = {}
Releasable(pnd, pins, roots) ==
  {p \in pnd : \A r \in Readers : pins[r] = 0 \/ roots[r] /= p}

\* ----------------------------------------------------------------------------
\* Fixed lock order writer -> meta -> mmap: only prefixes are reachable.
\* ----------------------------------------------------------------------------
LockPrefixOk(hld) ==
  hld \in {{}, {"writer"}, {"writer", "meta"}, {"writer", "meta", "mmap"}}

=============================================================================
