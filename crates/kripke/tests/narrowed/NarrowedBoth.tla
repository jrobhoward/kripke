---------------------------- MODULE NarrowedBoth ----------------------------
(* As Narrowed, with a lower bound too: each subset walked holds x; one   *)
(* with an element of x outside the upper bound has no subset at all.     *)
EXTENDS Naturals, FiniteSets

VARIABLES x, s
Init == x = {} /\ s = {1, 3}
Next == \E r \in SUBSET (1..8) :
          /\ r \subseteq (s \cup {7})
          /\ x \subseteq r
          /\ x' = r
          /\ s' = (s \cup {Cardinality(r) + 4}) \ {Cardinality(r)}
Inv == Cardinality(x) < 5
=============================================================================
