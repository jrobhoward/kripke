------------------------------ MODULE Assigned ------------------------------
(* Once an action has given every variable its value, the rest of it is    *)
(* evaluated, not walked, as TLC's getNextStatesAllAssigned: the true      *)
(* disjuncts of each m count one successor, not one each. Before that,     *)
(* each true disjunct is a successor of its own.                           *)
EXTENDS Integers

VARIABLES x, y

Init == x = 0 /\ y = 0

After == /\ x < 3
         /\ x' = x + 1
         /\ y' = y
         /\ \A m \in {1, 2} : (x' > 0 \/ m > 0)

Before == /\ x < 3
           /\ x' = x + 1
           /\ (x' > 0 \/ y > -1)
           /\ y' = y

Next == After \/ Before
=============================================================================
