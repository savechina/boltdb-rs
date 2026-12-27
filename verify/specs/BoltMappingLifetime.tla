---- MODULE BoltMappingLifetime ----
EXTENDS Naturals
CONSTANT Defects
VARIABLES current, pins, live
vars == <<current, pins, live>>
Init == current = 0 /\ pins = {} /\ live = {0}
Pin == /\ pins' = pins \cup {current} /\ UNCHANGED <<current,live>>
Grow == /\ current < 3 /\ current' = current + 1
        /\ live' = {current'} \cup (IF "UnmapPinned" \in Defects THEN {} ELSE pins)
        /\ UNCHANGED pins
Drop(g) == /\ pins' = pins \ {g}
           /\ live' = IF "LeakGeneration" \in Defects THEN live ELSE pins' \cup {current}
           /\ UNCHANGED current
Next == Pin \/ Grow \/ (\E g \in pins : Drop(g))
Spec == Init /\ [][Next]_vars
Pinned == pins \subseteq live
Reclaimed == live \subseteq (pins \cup {current})
====
