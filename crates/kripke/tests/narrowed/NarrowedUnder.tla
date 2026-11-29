--------------------------- MODULE NarrowedUnder ---------------------------
(* As Narrowed, the quantifier under a conjunct of the action. One at the  *)
(* top of Next is split into an action for each subset, as TLC splits it,  *)
(* and none is walked; this one is walked, and so narrowed: the subsets    *)
(* of the elements in the bound only, in TLC's order. The counts and the   *)
(* trace are TLC's either way, so only a measure of the lines run tells    *)
(* that the narrowing ran.                                                 *)
EXTENDS Naturals, FiniteSets

VARIABLES x, s
Init == x = {} /\ s = {1, 3}
Next == /\ s # {}
        /\ \E r \in SUBSET (1..8) :
             /\ r \subseteq (s \cup {7})
             /\ x' = r
             /\ s' = s \cup {Cardinality(r) + 4}
Inv == Cardinality(x) < 4
=============================================================================
