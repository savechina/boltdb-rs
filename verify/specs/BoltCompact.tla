---- MODULE BoltCompact ----
EXTENDS Naturals
CONSTANT Defects
VARIABLES limit, seen, committed, pending, stopped
vars == <<limit, seen, committed, pending, stopped>>
Init == /\ limit \in 0..3 /\ seen = 0 /\ committed = 0 /\ pending = 0 /\ stopped = FALSE
Add == /\ seen < 5 /\ ~stopped
       /\ LET rollover == limit > 0 /\ pending = limit /\ ~("IgnoreBudget" \in Defects)
          IN /\ committed' = IF rollover THEN seen ELSE committed
             /\ pending' = IF rollover THEN 1 ELSE pending + 1
       /\ seen' = seen + 1 /\ UNCHANGED <<limit, stopped>>
Stop(success) ==
    /\ ~stopped /\ (success => seen = 5)
    /\ committed' = IF success THEN seen ELSE IF "DiscardPrefix" \in Defects THEN 0 ELSE committed
    /\ pending' = 0 /\ stopped' = TRUE /\ UNCHANGED <<limit, seen>>
Next == Add \/ Stop(TRUE) \/ Stop(FALSE) \/ (stopped /\ UNCHANGED vars)
Spec == Init /\ [][Next]_vars
Budget == limit = 0 \/ pending <= limit
Prefix == (stopped \/ committed + pending = seen) /\
          (limit = 0 \/ seen <= committed + limit)
====
