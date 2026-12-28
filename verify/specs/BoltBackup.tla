---- MODULE BoltBackup ----
EXTENDS Naturals
CONSTANT Defects
VARIABLES phase, temp, dest, source, other
vars == <<phase, temp, dest, source, other>>
W == {1,2}
Init == /\ phase = [i \in W |-> "new"]
        /\ temp = [i \in W |-> 0]
        /\ dest = 0 /\ source = TRUE /\ other = TRUE
Begin(i) ==
    /\ phase[i] = "new"
    /\ phase' = [phase EXCEPT ![i] = "writing"]
    /\ temp' = [temp EXCEPT ![i] = IF "SharedTemporaryFile" \in Defects THEN 1 ELSE i]
    /\ source' = ~("TempAliasesSource" \in Defects)
    /\ dest' = IF "TempAliasesDestination" \in Defects THEN 3 ELSE dest
    /\ UNCHANGED other
Sync(i) ==
    /\ phase[i] = "writing"
    /\ phase' = [phase EXCEPT ![i] = "synced"]
    /\ UNCHANGED <<temp, dest, source, other>>
Finish(i) ==
    /\ phase[i] = "synced" \/ (phase[i] = "writing" /\ "PublishBeforeSync" \in Defects)
    /\ dest' = IF phase[i] = "synced" THEN i ELSE 3
    /\ phase' = [phase EXCEPT ![i] = "done"]
    /\ UNCHANGED <<temp, source, other>>
Fail(i) ==
    /\ phase[i] \in {"writing","synced"}
    /\ phase' = [phase EXCEPT ![i] = "failed"]
    /\ dest' = IF "RemoveDestinationOnFailure" \in Defects THEN 3 ELSE dest
    /\ other' = ~("DeleteUnownedTemporaryFile" \in Defects)
    /\ UNCHANGED <<temp, source>>
Next == (\E i \in W : Begin(i) \/ Sync(i) \/ Finish(i) \/ Fail(i)) \/ UNCHANGED vars
Spec == Init /\ [][Next]_vars
Owned == source /\ other
Separate == temp[1] = 0 \/ temp[1] # temp[2]
Atomic == dest = 0 \/ dest \in {i \in W : phase[i] = "done"}
====
