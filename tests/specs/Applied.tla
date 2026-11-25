---------------------------- MODULE Applied ----------------------------
\* A recursive function of two variables over Nat, applied without being
\* made, and membership in a filter with a tuple pattern through a
\* definition with arguments, tested without making the filter, and a
\* function over Nat written as a value, applied without being made, by
\* its name, in place, or passed to an operator and on to another.
EXTENDS Naturals

VARIABLE x

Steps[n \in Nat, v \in 1..3] == IF n = 0 THEN v ELSE Steps[n - 1, v] + 1
Below(S) == {<<a, b>> \in S \X S : a < b}
Double   == [n \in Nat |-> 2 * n]
At(f, a) == f[a]
Twice(g, a) == At(g, a) + At(g, a)

Init == x = 0
Next == x' = (x + 1) % 4
Spec == Init /\ [][Next]_x

Counted == Steps[x, 2] = x + 2
Ordered == <<x, x + 1>> \in Below(0..4) /\ <<x + 1, x>> \notin Below(0..4)
Doubled == /\ Double[x] = x + x /\ [n \in Nat |-> n * 3][x] = 3 * x
           /\ Twice([n \in Nat |-> n + 1], x) = 2 * x + 2
======================================================================
