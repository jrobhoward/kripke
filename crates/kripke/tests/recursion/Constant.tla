------------------------------ MODULE Constant ------------------------------
(* A definition without parameters that names itself: its applications are *)
(* counted as an operator's with parameters are, so the recursion is an    *)
(* evaluation error, not an abort.                                         *)
EXTENDS Naturals

VARIABLE x
RECURSIVE F
F == F + 1
Init == x = F
Next == x' = x
=============================================================================
