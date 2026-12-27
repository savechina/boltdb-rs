---- MODULE BoltCompact ----
EXTENDS Naturals
CONSTANT Defects
VARIABLES limit, readable, seen, committed, pending, stopped, success
vars == <<limit, readable, seen, committed, pending, stopped, success>>
\* readable is the prefix before the first damaged record, or 5 at clean EOF.
Init == /\ limit \in 0..3 /\ readable \in 0..5
        /\ seen = 0 /\ committed = 0 /\ pending = 0
        /\ stopped = FALSE /\ success = FALSE
Add == /\ seen < readable /\ ~stopped
       /\ LET rollover == limit > 0 /\ pending = limit /\ ~("IgnoreBudget" \in Defects)
          IN /\ committed' = IF rollover THEN seen ELSE committed
             /\ pending' = IF rollover THEN 1 ELSE pending + 1
       /\ seen' = seen + 1 /\ UNCHANGED <<limit, readable, stopped, success>>
Stop(ok) ==
    /\ ~stopped /\ (ok => seen = readable /\ (readable = 5 \/ "ReadErrorAsEof" \in Defects))
    /\ committed' = IF ok THEN seen ELSE IF "DiscardPrefix" \in Defects THEN 0 ELSE committed
    /\ pending' = 0 /\ stopped' = TRUE /\ success' = ok
    /\ UNCHANGED <<limit, readable, seen>>
Next == Add \/ Stop(TRUE) \/ Stop(FALSE) \/ (stopped /\ UNCHANGED vars)
Spec == Init /\ [][Next]_vars
Budget == limit = 0 \/ pending <= limit
Prefix == (stopped \/ committed + pending = seen) /\
          (limit = 0 \/ seen <= committed + limit)
Complete == success => committed = 5
====
