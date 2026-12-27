-------------------------- MODULE BoltFreelist --------------------------
EXTENDS Naturals
CONSTANT Defects
VARIABLES allocated, retired, readers, disk, stage, available, cached
vars == <<allocated, retired, readers, disk, stage, available, cached>>
MaxId == 3
Ids == 0..MaxId
Init ==
  /\ allocated \in Ids /\ retired \in allocated..MaxId
  /\ readers \in SUBSET Ids
  /\ disk \in SUBSET {1,2}
  /\ stage = "pending" /\ available = {2} /\ cached = {1,2}
\* Page 1 is pending, page 2 is unrelated. Scan before the first reader,
\* between successive readers and after the last, without wrapping.
Boundary == readers \cup {MaxId+1}
GapEnd(lo) == CHOOSE hi \in Boundary : hi >= lo /\ (lo..(hi-1) \cap readers) = {}
Starts == {0} \cup {r+1 : r \in readers}
CanRelease ==
  \/ \E lo \in Starts : lo <= allocated /\ retired < GapEnd(lo)
  \/ "WrapReader" \in Defects /\ MaxId \in readers
  \/ "ReleaseAcrossReader" \in Defects /\ retired \notin readers
Next ==
  /\ UNCHANGED <<allocated, retired, readers, disk>>
  /\ \/ /\ stage = "pending" /\ stage' = "reload"
        /\ available' = IF "ReloadPinned" \in Defects THEN disk ELSE disk \ {1}
        /\ cached' = IF "KeepEmptyCache" \in Defects /\ available' = {}
                     THEN cached ELSE available' \cup {1}
     \/ /\ stage = "reload"
        /\ UNCHANGED cached /\ stage' = "release"
        /\ available' = IF CanRelease THEN available \cup {1} ELSE available
     \/ /\ stage = "release" /\ UNCHANGED <<stage, available, cached>>
CacheMembership == stage = "reload" => cached = available \cup {1}
Spec == Init /\ [][Next]_vars
ReloadDisjoint == stage = "reload" => available = disk \ {1}
ExactRelease == stage = "release" =>
  /\ (1 \in available) = (readers \cap allocated..retired = {})
  /\ (2 \in available) = (2 \in disk)
========================================================================
