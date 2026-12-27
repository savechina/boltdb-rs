---------------------------- MODULE BoltOpen ----------------------------
EXTENDS Naturals
CONSTANT Defects
VARIABLES phase, fault, pages, locked, published
vars == <<phase, fault, pages, locked, published>>

Init ==
    /\ phase = "ready" /\ locked = FALSE /\ published = FALSE
    /\ pages \in {0, 4}
    /\ fault \in IF pages = 0 THEN {"write", "map", "close", "none"}
                             ELSE {"map", "close", "none"}

Acquire ==
    /\ phase \in {"ready", "failed"} /\ ~locked
    /\ locked' = TRUE /\ phase' = "locked"
    /\ fault' = IF phase = "failed" THEN "none" ELSE fault
    /\ UNCHANGED <<pages, published>>

Fail ==
    /\ phase' = "failed"
    /\ locked' = ("LeakOpenLock" \in Defects)
    /\ published' = (fault = "map" /\ "PublishFailedOpen" \in Defects)
    /\ UNCHANGED fault

Prepare ==
    /\ phase = "locked"
    /\ IF fault = "write"
       THEN /\ Fail
            /\ pages' = IF "DirtyRejectedWrite" \in Defects THEN 1 ELSE 0
       ELSE /\ phase' = "prepared" /\ pages' = 4
            /\ UNCHANGED <<locked, published, fault>>

MapFile ==
    /\ phase = "prepared" /\ UNCHANGED pages
    /\ IF fault = "map" THEN Fail
       ELSE /\ phase' = "open" /\ published' = TRUE
            /\ UNCHANGED <<locked, fault>>

Close ==
    /\ phase = "open" /\ UNCHANGED pages
    /\ IF fault = "close" THEN Fail
       ELSE /\ phase' = "done" /\ locked' = FALSE /\ published' = FALSE
            /\ UNCHANGED fault

Next == Acquire \/ Prepare \/ MapFile \/ Close \/ (phase = "done" /\ UNCHANGED vars)
Spec == Init /\ [][Next]_vars
RetryEnabled == phase = "failed" => ENABLED Acquire
NoPartialInit == pages \in {0, 4} /\ (phase = "failed" /\ fault = "write" => pages = 0)
NoFailedHandle == published = (phase = "open") /\ (phase = "open" => pages = 4 /\ locked)
Closed == phase = "done" => ~locked /\ ~published /\ pages = 4
=========================================================================
