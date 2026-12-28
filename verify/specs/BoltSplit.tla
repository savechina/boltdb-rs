---------------------------- MODULE BoltSplit ----------------------------
EXTENDS Naturals, Sequences
CONSTANTS Defects, Count
VARIABLES done, tail, slots
vars == <<done, tail, slots>>
Input == [i \in 1..Count |-> i]
Init == /\ done = <<>>
        /\ tail = Input
        /\ slots = 0
\* A split leaves at least two entries on each side. A final page takes
\* the entire suffix. The choice abstracts over byte sizes and fill ratio.
Emit == /\ Len(tail) > 0
        /\ \E n \in {Len(tail)} \cup (2..(Len(tail)-2)) :
            /\ done' = done \o SubSeq(tail, 1, n)
            /\ tail' = SubSeq(tail, n + 1, Len(tail))
            /\ slots' = slots + (IF "RetainSuffix" \in Defects THEN Len(tail) ELSE n)
Finish == /\ tail = <<>>
          /\ UNCHANGED vars
Spec == Init /\ [][Emit \/ Finish]_vars
Partition == done \o tail = Input
LinearSlots == slots <= 2 * Count
=============================================================================
