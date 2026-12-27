--------------------------- MODULE BoltBatch ---------------------------
EXTENDS BoltCommon
\* A timer or the caller reaching capacity takes the queue under the mutex.
\* The detached owner delivers results after leaving the critical section.
VARIABLES admitted, queued, detached, notified, capacity, setting, retry
vars == <<admitted,queued,detached,notified,capacity,setting,retry>>
Init == admitted = {} /\ queued = {} /\ detached = {} /\ notified = {}
        /\ capacity = 2 /\ setting = 2 /\ retry = {}
Admit(c) ==
  /\ c \notin admitted
  /\ admitted' = admitted \cup {c}
  /\ capacity' = IF queued = {} THEN setting ELSE capacity
  /\ LET group == IF DefectOn("ReplaceFullBatch") /\ Cardinality(queued) >= setting
                  THEN {c} ELSE queued \cup {c}
         ready == Cardinality(group) >= capacity' /\ ~DefectOn("ReplaceFullBatch")
     IN /\ queued' = IF ready THEN {} ELSE group
        /\ detached' = IF ready THEN detached \cup group ELSE detached
  /\ UNCHANGED <<notified,setting,retry>>
Next ==
  \/ \E c \in Pages : Admit(c)
  \/ /\ setting' \in 1..2 /\ UNCHANGED <<admitted,queued,detached,notified,capacity,retry>>
  \/ /\ queued # {} /\ detached' = detached \cup queued /\ queued' = {}
     /\ UNCHANGED <<admitted,notified,capacity,setting,retry>>
  \/ /\ detached # {} /\ notified' = notified \cup detached /\ detached' = {}
     /\ UNCHANGED <<admitted,queued,capacity,setting,retry>>
  \* Callback error or unwind rolls back the attempt. The remaining
  \* detached submissions may proceed independently of the solo retry.
  \/ \E c \in detached, owner \in Pages :
       /\ (owner = c \/ DefectOn("WrongRetryOwner"))
       /\ detached' = detached \ {c}
       /\ retry' = retry \cup {<<c,owner>>}
       /\ UNCHANGED <<admitted,queued,notified,capacity,setting>>
  \/ \E r \in retry :
       /\ retry' = retry \ {r}
       /\ notified' = notified \cup {r[2]}
       /\ UNCHANGED <<admitted,queued,detached,capacity,setting>>
Retrying == {r[1] : r \in retry}
RetryOwnership == \A r \in retry : r[1] = r[2]
Spec == Init /\ [][Next]_vars
CallerOwnership ==
  /\ admitted = queued \cup detached \cup notified \cup Retrying
  /\ Retrying \cap (queued \cup detached \cup notified) = {}
  /\ queued \cap detached = {} /\ notified \cap (queued \cup detached) = {}
=======================================================================
