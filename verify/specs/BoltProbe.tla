-------------------------- MODULE BoltProbe --------------------------
EXTENDS Naturals
CONSTANT Defects
VARIABLES size, length, lower, upper, probe, done, selected
vars == <<size, length, lower, upper, probe, done, selected>>
\* Zero means failed validation. Positive numbers rank committed generations.
Sizes == {2^n : n \in 9..24}
Init ==
  /\ size \in Sizes
  /\ length \in {0, 79, size, size+80, 2*size-1, 2*size, 4*size}
  /\ lower \in 0..2 /\ upper \in 0..2
  /\ probe = IF lower # 0 THEN size ELSE 512
  /\ done = FALSE /\ selected = 0

ProbeLimit == IF "SmallProbeLimit" \in Defects THEN 65536 ELSE 16777216
Fits == IF "HeaderOnly" \in Defects THEN length >= probe + 80
        ELSE probe <= length \div 2
ChooseSlot == IF lower # 0 /\ ("PreferLower" \in Defects \/ lower >= upper)
              THEN lower ELSE upper
Next ==
  \/ /\ ~done
     /\ UNCHANGED <<size, length, lower, upper>>
     /\ IF ~Fits \/ (lower = 0 /\ probe > ProbeLimit)
        THEN /\ done' = TRUE /\ UNCHANGED <<probe,selected>>
        ELSE IF probe = size
             THEN /\ selected' = ChooseSlot /\ done' = TRUE /\ UNCHANGED probe
             ELSE /\ probe' = probe*2 /\ UNCHANGED <<done,selected>>
  \/ /\ done /\ UNCHANGED vars
Spec == Init /\ [][Next]_vars
FullSlots == selected # 0 => length >= 2*size
RecoverAvailable == done /\ length >= 2*size /\ (lower # 0 \/ upper # 0)
                    => selected # 0
NewestGeneration == selected # 0 => selected \in {lower,upper}
                    /\ selected >= lower /\ selected >= upper
\* The selected rank stands for the pinned transaction. An export carries
\* its generation first, even when the live file used the opposite slot.
ExportSlot == IF "ExportByParity" \in Defects THEN selected % 2 ELSE 0
Exported == [slot \in 0..1 |-> IF slot = ExportSlot THEN selected ELSE selected - 1]
SnapshotOrder == selected # 0 => Exported[0] = selected /\ Exported[1] + 1 = selected
ProbeBound == probe \in Sizes
=============================================================================
