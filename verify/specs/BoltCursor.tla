-------------------------- MODULE BoltCursor --------------------------
EXTENDS Naturals
CONSTANT Defects
VARIABLES live, target, op, leaf, done, answer
vars == <<live, target, op, leaf, done, answer>>
\* Three leaves with fixed separators after deletion. Zero denotes end.
Keys == {2,4,6,8,10,12}
Page(k) == 1 + ((k-1) \div 4)
Init ==
  /\ live \in SUBSET Keys
  /\ target \in 0..13
  /\ op \in {"seek","next","prev"}
  /\ leaf = IF target < 6 THEN 1 ELSE IF target < 10 THEN 2 ELSE 3
  /\ done = FALSE /\ answer = 0
Wanted == CASE op = "seek" -> {k \in live : k >= target}
            [] op = "next" -> {k \in live : k > target}
            [] OTHER -> {k \in live : k < target}
Here == {k \in live : Page(k) = leaf}
Candidates == {k \in Here : IF op = "prev" THEN k < target
                            ELSE k > target \/ (op = "seek" /\ k = target)}
Best(S) == IF S = {} THEN 0
           ELSE IF op = "prev" THEN CHOOSE k \in S : \A j \in S : k >= j
           ELSE CHOOSE k \in S : \A j \in S : k <= j
AtEdge == IF op = "prev" THEN leaf = 1 ELSE leaf = 3
Stop == AtEdge \/ Candidates # {}
        \/ ("StopAtLeafEnd" \in Defects /\ op = "seek" /\ Here # {})
        \/ ("StopAtEmpty" \in Defects /\ op # "seek" /\ Here = {})
Next ==
  \/ /\ ~done
     /\ UNCHANGED <<live,target,op>>
     /\ IF Stop
        THEN /\ done' = TRUE /\ answer' = Best(Candidates) /\ UNCHANGED leaf
        ELSE /\ leaf' = IF op = "prev" THEN leaf-1 ELSE leaf+1
             /\ UNCHANGED <<done,answer>>
  \/ /\ done /\ UNCHANGED vars
Spec == Init /\ [][Next]_vars
SeekLowerBound == done /\ op = "seek" => answer = Best(Wanted)
OrderedTraversal == done /\ op # "seek" => answer = Best(Wanted)
LeafBounds == leaf \in 1..3
=============================================================================
