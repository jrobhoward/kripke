------------------------------- MODULE Halves -------------------------------
(* Two variables of an instantiated module, primed under ENABLED: each is  *)
(* its own, as TLC takes them, also when the instance gives both the same  *)
(* variable (Shared.tla).                                                  *)
VARIABLES x, y

Both == ENABLED (x' = 0 /\ y' = 1)
Apart == ENABLED ((x # y) /\ x' = 0 /\ y' = 1)
=============================================================================
