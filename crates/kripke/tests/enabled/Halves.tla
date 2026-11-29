------------------------------- MODULE Halves -------------------------------
(* Two variables of an instantiated module, primed under ENABLED. Where    *)
(* the action is written under the ENABLED, or is a definition named       *)
(* there, each primed variable is its own, as TLC takes them, also when    *)
(* the instance gives both the same variable (Shared.tla). Where the       *)
(* action comes as an operator's argument, TLC follows each to what stands *)
(* for it.                                                                 *)
EXTENDS Naturals

VARIABLES x, y

Both == ENABLED (x' = 0 /\ y' = 1)
Apart == ENABLED ((x # y) /\ x' = 0 /\ y' = 1)

Step == x' = x /\ y' = y + 1
Can(d) == ENABLED d
Direct == ENABLED Step
Through == Can(Step)
=============================================================================
