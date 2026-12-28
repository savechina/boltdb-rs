-------------------------- MODULE BoltRecovery --------------------------
EXTENDS BoltCommon
\* One managed writer replaces a branch and leaf (1,2) with (3,4).
\* A concurrent reader holds the previous generation until it closes.
VARIABLES phase, actor, finishedFrom, finishes, root, diskChild, pending, free, cache, reader
vars == <<phase, actor, finishedFrom, finishes, root, diskChild, pending, free, cache, reader>>
Init ==
  /\ phase = "callback" /\ actor = "none" /\ finishedFrom = "none" /\ finishes = 0
  /\ root = 1 /\ diskChild = 2 /\ reader = TRUE
  /\ pending = {1,2} /\ free = {} /\ cache = pending

Finish(who, publish) ==
  /\ actor' = who /\ finishedFrom' = phase /\ finishes' = finishes + 1
  /\ phase' = IF publish THEN "committed" ELSE "aborted"
  /\ root' = IF publish THEN 3 ELSE 1
  /\ diskChild' = IF ~publish \/ DefectOn("StaleChild") THEN 2
                  ELSE IF DefectOn("ZeroChild") THEN Nil ELSE 4
  /\ pending' = IF publish \/ DefectOn("LeavePending") THEN pending ELSE {}
  /\ cache' = IF DefectOn("StaleCache") THEN cache ELSE pending' \cup free
  /\ UNCHANGED <<free,reader>>

Next ==
  \/ /\ phase = "callback"
     /\ phase' \in {"ok","error","unwind","drop"}
     /\ UNCHANGED <<actor,finishedFrom,finishes,root,diskChild,pending,free,cache,reader>>
  \/ /\ phase = "callback"
     /\ \/ /\ DefectOn("CloneCommit") /\ Finish("clone",TRUE)
        \/ /\ DefectOn("CloneRollback") /\ Finish("clone",FALSE)
        \/ /\ DefectOn("EarlyPublish") /\ Finish("manager",TRUE)
  \/ /\ phase = "ok"
     /\ phase' \in {"synced","syncFailed"}
     /\ UNCHANGED <<actor,finishedFrom,finishes,root,diskChild,pending,free,cache,reader>>
  \/ /\ phase \in {"error","unwind","drop","syncFailed","synced"}
     /\ Finish("manager",phase = "synced")
  \/ /\ DefectOn("DoubleFinish") /\ finishes = 1 /\ Finish("manager",FALSE)
  \/ /\ reader /\ reader' = FALSE
     /\ UNCHANGED <<phase,actor,finishedFrom,finishes,root,diskChild,pending,free,cache>>
  \/ /\ phase = "committed"
     /\ \E p \in pending :
          /\ ~reader \/ (DefectOn("RootOnlyPin") /\ p # 1)
          /\ pending' = pending \ {p} /\ free' = free \cup {p}
     /\ UNCHANGED <<phase,actor,finishedFrom,finishes,root,diskChild,cache,reader>>
  \/ /\ finishes = 1 /\ UNCHANGED vars
Spec == Init /\ [][Next]_vars
ManagerOnly == actor # "clone"
Once == finishes <= 1
PublishAfterSync == root = 3 => finishedFrom = "synced"
AbortRestores == phase = "aborted" => pending = {} /\ root = 1
CacheExact == cache = free \cup pending
PinnedGeneration == reader => free \cap {1,2} = {}
PersistedChild == root = 3 => diskChild = 4
=============================================================================
