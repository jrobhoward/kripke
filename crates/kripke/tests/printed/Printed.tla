------------------------------ MODULE Printed ------------------------------
(* Definitions without parameters that print. One of constants is          *)
(* evaluated once, before the search, as TLC evaluates it; one that reads  *)
(* a variable is constant by its level (PrintT's argument does not count)  *)
(* but evaluated at each use, as in TLC.                                   *)
EXTENDS Naturals, TLC

Once == PrintT("once")

VARIABLE x
Shown == PrintT(<<"x", x>>)
Init == x = 0
Next == x < 2 /\ x' = x + 1
Inv == /\ Once
       /\ \A t \in 1..3 : Shown
=============================================================================
