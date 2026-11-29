------------------------------- MODULE Cycle -------------------------------
(* The module a parametrized instance instantiates (Parametrized.tla).     *)
EXTENDS Naturals

VARIABLE x

Spec == x = 0 /\ [][x' = (x + 1) % 5]_x
=============================================================================
