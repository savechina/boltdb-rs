---- MODULE BoltSnapshotExport ----
EXTENDS Naturals
CONSTANT Defects
VARIABLES absent, preload, sync, copied, blocks, ok, chunk
vars == <<absent, preload, sync, copied, blocks, ok, chunk>>
Init == /\ absent \in BOOLEAN /\ preload \in BOOLEAN /\ sync \in BOOLEAN
        /\ blocks \in 1..4 /\ copied = 0 /\ chunk = 0 /\ ok = TRUE
Step == /\ copied < blocks
        /\ ok' = ~(absent /\ sync /\ "RejectSentinel" \in Defects)
        /\ chunk' = (IF "WholeImage" \in Defects THEN blocks ELSE 1)
        /\ copied' = copied + chunk'
        /\ UNCHANGED <<absent, preload, sync, blocks>>
Next == Step \/ (copied >= blocks /\ UNCHANGED vars)
Spec == Init /\ [][Next]_vars
Readable == ok
ChunkBound == chunk <= 1
====
