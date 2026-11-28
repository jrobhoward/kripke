------------------------------ MODULE Subsets ------------------------------
(* Quantifiers over SUBSET of sets too large to list cheaply, as is and    *)
(* filtered, in an assumption, an invariant and an action.                 *)
EXTENDS Naturals, FiniteSets, TLC

S == 1..12
Sum(T) == IF T = {} THEN 0 ELSE LET RECURSIVE F(_) F(U) == IF U = {} THEN 0 ELSE LET e == CHOOSE e \in U : TRUE IN e + F(U \ {e}) IN F(T)
Big == {T \in SUBSET S : Cardinality(T) >= 10}
\* Printed at each subset: an effect, so evaluated each time.
Visit == PrintT("visit")

ASSUME PrintT(<<"exists", \E T \in SUBSET S : Cardinality(T) = 12>>)
ASSUME PrintT(<<"forall", \A T \in SUBSET S : Cardinality(T) <= 12>>)
ASSUME PrintT(<<"none", \E T \in SUBSET S : Cardinality(T) = 13>>)
ASSUME PrintT(<<"filtered", \E T \in Big : Sum(T) = 78>>)
ASSUME PrintT(<<"filtered-all", \A T \in Big : Cardinality(T) >= 10>>)
ASSUME \A T \in SUBSET (1..7) : Visit
ASSUME PrintT(<<"first", CHOOSE T \in SUBSET S : Cardinality(T) = 11>>)
ASSUME PrintT(<<"first-filtered", CHOOSE T \in Big : Sum(T) > 70>>)

VARIABLE x
\* Kept within a loop over subsets: no parameters, no effects.
Room == x + 12
Init == x = 0
Next == /\ x < 3
        /\ \E T \in SUBSET S : Cardinality(T) = x + 9
        /\ x' = x + 1
Inv == /\ \A T \in Big : Sum(T) >= x
       /\ \A T \in SUBSET S : Cardinality(T) <= Room
=============================================================================
