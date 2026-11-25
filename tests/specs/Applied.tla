---------------------------- MODULE Applied ----------------------------
\* A recursive function of two variables over Nat, applied without being
\* made, and membership in a filter with a tuple pattern through a
\* definition with arguments, tested without making the filter.
EXTENDS Naturals

VARIABLE x

Steps[n \in Nat, v \in 1..3] == IF n = 0 THEN v ELSE Steps[n - 1, v] + 1
Below(S) == {<<a, b>> \in S \X S : a < b}

Init == x = 0
Next == x' = (x + 1) % 4
Spec == Init /\ [][Next]_x

Counted == Steps[x, 2] = x + 2
Ordered == <<x, x + 1>> \in Below(0..4) /\ <<x + 1, x>> \notin Below(0..4)
======================================================================
