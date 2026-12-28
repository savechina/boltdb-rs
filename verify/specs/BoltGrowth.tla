-------------------------- MODULE BoltGrowth --------------------------
EXTENDS Naturals
CONSTANT Defects
VARIABLES old, high, disk, result
vars == <<old, high, disk, result>>
Chunk == 8
Round(n) == IF n <= 4 THEN 4 ELSE IF n <= 8 THEN 8 ELSE IF n <= 16 THEN 16 ELSE 32
Init == /\ old \in 3..10
        /\ high \in old..16
        /\ disk \in old..18
        /\ result = 0
Grow ==
    LET need == high + (IF high > old /\ ~("NoSparePage" \in Defects) THEN 1 ELSE 0)
        target == IF Round(need) <= Chunk THEN Round(need)
                  ELSE IF "RoundChunk" \in Defects THEN Round(need+Chunk)
                  ELSE need+Chunk
    IN /\ result = 0
       /\ result' = IF need <= disk THEN disk ELSE target
       /\ UNCHANGED <<old, high, disk>>
Finish == /\ result > 0 /\ UNCHANGED vars
Spec == Init /\ [][Grow \/ Finish]_vars
Reserved == result > 0 => (result >= disk /\ (high > old => result > high))
ChunkBound == result > 0 /\ result > disk => result <= high + 1 + Chunk
=============================================================================
