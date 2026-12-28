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
=============================================================================
