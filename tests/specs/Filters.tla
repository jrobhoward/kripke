---------------------------- MODULE Filters ----------------------------
\* Membership in a set filter, tested as TLC tests it, without making the
\* set: over an infinite set, and over one too large to want made.
EXTENDS Naturals, FiniteSets

VARIABLE x

Evens  == {n \in Nat : n % 2 = 0}
Singles == {s \in SUBSET (1..12) : Cardinality(s) = 1}

Init == x = 0
Next == x' = (x + 2) % 8
Spec == Init /\ [][Next]_x

TypeOK  == x \in Evens
NotOdd  == x + 1 \notin Evens
Single  == x = 0 \/ {x} \in Singles
======================================================================
