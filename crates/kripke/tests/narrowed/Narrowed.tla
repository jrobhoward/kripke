------------------------------ MODULE Narrowed ------------------------------
(* An action's `\E r \in SUBSET (1..8)` whose first conjunct bounds r by a *)
(* set of the state: kripke walks the subsets of its elements only, in     *)
(* TLC's order; the trace to the violation is TLC's.                       *)
EXTENDS Naturals, FiniteSets

VARIABLES x, s
Init == x = {} /\ s = {1, 3}
Next == \E r \in SUBSET (1..8) :
          /\ r \subseteq (s \cup {7})
          /\ x' = r
          /\ s' = s \cup {Cardinality(r) + 4}
Inv == Cardinality(x) < 4
=============================================================================
