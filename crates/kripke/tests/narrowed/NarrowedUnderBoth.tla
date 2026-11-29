------------------------- MODULE NarrowedUnderBoth -------------------------
(* As NarrowedBoth, the quantifier under a conjunct of the action, so that *)
(* it is walked, and narrowed by both bounds (NarrowedUnder).              *)
EXTENDS Naturals, FiniteSets

VARIABLES x, s
Init == x = {} /\ s = {1, 3}
Next == /\ s # {}
        /\ \E r \in SUBSET (1..8) :
             /\ r \subseteq (s \cup {7})
             /\ x \subseteq r
             /\ x' = r
             /\ s' = (s \cup {Cardinality(r) + 4}) \ {Cardinality(r)}
Inv == Cardinality(x) < 5
=============================================================================
