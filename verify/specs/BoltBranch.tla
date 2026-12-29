--------------------------- MODULE BoltBranch ---------------------------
EXTENDS Naturals, Sequences, FiniteSets
CONSTANT Defects

\* Branch inodes are (separator, page) pairs. Cache order is independent
\* of separator order. The backing pages here are logical child IDs, not
\* the physical copy-on-write generations modelled by BoltBtree.
VARIABLES pages, seps, data, retired, expected, cache, rootLeaf, done
vars == <<pages, seps, data, retired, expected, cache, rootLeaf, done>>
Ids == 1..3
Live == {pages[i] : i \in DOMAIN pages}
Minimum(S) == CHOOSE x \in S : \A y \in S : x <= y
Erase(s,i) == SubSeq(s,1,i-1) \o SubSeq(s,i+1,Len(s))
RemovePage(i) == IF "KeepRemovedPage" \in Defects THEN pages ELSE Erase(pages,i)

Init == /\ pages = <<1, 2, 3>>
        /\ seps = <<1, 3, 5>>
        /\ data = [p \in Ids |-> {2*p-1, 2*p}]
        /\ expected = 1..6
        /\ retired = {}
        /\ cache \in [Ids -> Ids]
        /\ {cache[i] : i \in Ids} = Ids
        /\ rootLeaf = {}
        /\ done = FALSE

\* A child's old separator is its lookup identity until it spills.
Delete == /\ ~done /\ Len(pages) > 1
          /\ \E i \in DOMAIN pages :
             \E k \in data[pages[i]] :
               LET p == pages[i]
                   rest == data[p] \ {k}
               IN /\ data' = [data EXCEPT ![p] = rest]
                  /\ expected' = expected \ {k}
                  /\ pages' = IF rest = {} THEN RemovePage(i) ELSE pages
                  /\ seps' = IF rest = {} THEN Erase(seps,i) ELSE seps
                  /\ retired' = IF rest = {} THEN retired \cup {p} ELSE retired
          /\ UNCHANGED <<cache, rootLeaf, done>>

\* Abstract the size threshold. Any underfull node may merge, with
\* its predecessor unless it is the first child (then use its successor).
Merge == /\ ~done /\ Len(pages) > 1
         /\ \E i \in DOMAIN pages :
            LET adjacent == IF i = 1 THEN 2 ELSE i-1
                other == IF "CacheSibling" \in Defects /\ Len(pages) = 3
                         THEN IF cache[1] = i THEN cache[2] ELSE cache[1]
                         ELSE adjacent
                l == IF i < other THEN i ELSE other
                r == IF i < other THEN other ELSE i
                a == pages[l]
                b == pages[r]
            IN /\ data' = [data EXCEPT ![a] = @ \cup data[b], ![b] = {}]
               /\ pages' = RemovePage(r)
               /\ seps' = Erase(seps,r)
               /\ retired' = retired \cup {b}
         /\ UNCHANGED <<cache, expected, rootLeaf, done>>

Publish == /\ ~done /\ Len(pages) > 1
           /\ seps' = IF "StaleSeparator" \in Defects THEN seps
                      ELSE [i \in DOMAIN pages |-> Minimum(data[pages[i]])]
           /\ done' = TRUE
           /\ UNCHANGED <<pages, data, retired, expected, cache, rootLeaf>>

Collapse == /\ ~done /\ Len(pages) = 1
            /\ rootLeaf' = data[pages[1]]
            /\ pages' = <<>> /\ seps' = <<>>
            /\ retired' = IF "LeakOnlyChild" \in Defects THEN retired
                          ELSE retired \cup {pages[1]}
            /\ done' = TRUE
            /\ UNCHANGED <<cache, data, expected>>

Finish == done /\ UNCHANGED vars
Spec == Init /\ [][Delete \/ Merge \/ Publish \/ Collapse \/ Finish]_vars

PairedInodes == Len(pages) = Len(seps)
AccountedPages == /\ Live \cup retired = Ids /\ Live \cap retired = {}
                  /\ Cardinality(Live) = Len(pages)
                  /\ \A p \in Live : data[p] # {}
OrderedRanges == \A i,j \in DOMAIN pages :
                   i < j => \A x \in data[pages[i]], y \in data[pages[j]] : x < y
VisibleKeys == (UNION {data[p] : p \in Live}) \cup rootLeaf = expected
ExactSeparators == done => \A i \in DOMAIN pages : seps[i] = Minimum(data[pages[i]])
\* bbolt chooses the last separator <= key. Equality must not go left.
Route(k) == LET choices == {i \in DOMAIN seps :
                             IF "RouteEqualLeft" \in Defects THEN seps[i] < k ELSE seps[i] <= k}
            IN IF choices = {} THEN 1 ELSE CHOOSE i \in choices : \A j \in choices : j <= i
ExactRouting == done /\ ExactSeparators =>
                   \A i \in DOMAIN pages : \A k \in data[pages[i]] : Route(k) = i
=============================================================================
