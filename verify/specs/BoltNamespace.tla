------------------------ MODULE BoltNamespace ------------------------
EXTENDS BoltCommon
\* One DB root (1), p (2), m (3), c (4). The final leaf size of c
\* straddles the 4096-byte page's inline threshold after a staged edit.
VARIABLES owner, freed, phase, bytes, inline
vars == <<owner, freed, phase, bytes, inline>>
disk == [p \in 2..4 |-> p-1]
Init == owner = disk /\ freed = {} /\ phase = "open"
        /\ bytes \in 1023..1025 /\ inline = FALSE
Next ==
  \/ /\ phase = "open" /\ owner' = [owner EXCEPT ![4] = 1]
     /\ phase' = "moved" /\ UNCHANGED <<freed,bytes,inline>>
  \/ /\ phase \in {"open","moved"}
     /\ LET source == IF DefectOn("DeleteMoved") THEN disk ELSE owner
        IN freed' = {2,3} \cup {p \in {4} : source[p] = 3}
     /\ phase' = "deleted" /\ UNCHANGED <<owner,bytes,inline>>
  \/ /\ phase \in {"moved","deleted"}
     /\ phase' = "rollback" /\ owner' = disk /\ freed' = {}
     /\ UNCHANGED <<bytes,inline>>
  \/ /\ phase = "deleted" /\ phase' = "reopened"
     /\ inline' = (owner[4] = 1 /\ ~DefectOn("PageTopLevel") /\ bytes <= 1024)
     /\ freed' = IF inline' THEN freed \cup {4} ELSE freed
     /\ UNCHANGED <<owner,bytes>>
  \/ /\ phase \in {"rollback","reopened"} /\ UNCHANGED vars
Spec == Init /\ [][Next]_vars
LiveOwned == owner[4] = 1 => (4 \in freed) = inline
InlineLayout == phase = "reopened" /\ owner[4] = 1 => inline = (4*bytes <= 4096)
Restored == phase = "rollback" => owner = disk /\ freed = {}
=======================================================================
