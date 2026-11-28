------------------------------ MODULE Repeats ------------------------------
(* A state repeated at each step, told apart by a VIEW with the level, as  *)
(* a trace check does; the level primed is the successor's.                *)
EXTENDS Naturals, TLC

VARIABLE x
Init == x = 0
Next == x' = x
View == <<x, TLCGet("level")>>
Bounded == /\ TLCGet("level") < 4
           /\ TLCGet("level")' = TLCGet("level") + 1
=============================================================================
