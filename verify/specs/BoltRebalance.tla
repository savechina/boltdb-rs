------------------------- MODULE BoltRebalance -------------------------
EXTENDS Naturals, FiniteSets
CONSTANT Defects
VARIABLES owners, todo, pending, stage, inlined
vars == <<owners, todo, pending, stage, inlined>>
\* Two materialized sibling branches each own two leaves. Every record
\* has just been deleted. Merging a parent may move unvisited leaves.
Leaves == 1..4
Init == /\ owners = [k \in Leaves |-> IF k <= 2 THEN 1 ELSE 2]
        /\ pending = Leaves
        /\ todo = Leaves
        /\ stage = "walk"
        /\ inlined = FALSE
Visit == /\ stage = "walk"
         /\ \E leaf \in todo :
              LET survivor == owners[leaf]
                  move == {k \in pending : owners[k] # survivor}
                  merge == Cardinality(pending) = 3
              IN /\ pending' = pending \ {leaf}
                 /\ owners' = IF merge THEN [k \in Leaves |-> survivor] ELSE owners
                 /\ todo' = (todo \ {leaf}) \
                      (IF merge /\ "SkipMovedSubtree" \in Defects THEN move ELSE {})
                 /\ UNCHANGED <<stage, inlined>>
Decide == /\ stage = "walk" /\ todo = {}
          /\ stage' = "decided"
          /\ inlined' = (pending = {})
          /\ UNCHANGED <<owners, todo, pending>>
Finish == /\ stage = "decided" /\ UNCHANGED vars
Spec == Init /\ [][Visit \/ Decide \/ Finish]_vars
InlineAfterDrain == stage = "decided" => (inlined /\ pending = {})
\* Compare the decision in NodeArena::rebalance with bbolt's original
\* page budget. Each triple is (page size, truncated fill budget, node
\* size) in bytes. The 4096-byte leaf has two surviving 85-byte inodes.
Cases == {<<4096, 204, 186>>, <<4096, 370, 186>>, <<4096, 372, 186>>,
          <<4096, 373, 186>>, <<256, 256, 150>>, <<256, 384, 150>>}
Limit(page, raw) ==
    LET bytes == IF "ClampRebalance" \in Defects
                 THEN IF raw < page \div 10 THEN page \div 10
                      ELSE IF raw > page THEN page ELSE raw
                 ELSE raw
    IN bytes \div 2
RawFillThreshold ==
    stage = "decided" =>
        \A c \in Cases, minimum \in 1..2, n \in 1..3 :
            (~(c[3] > Limit(c[1],c[2]) /\ n > minimum))
            = (2*c[3] <= c[2] \/ n <= minimum)
=============================================================================
