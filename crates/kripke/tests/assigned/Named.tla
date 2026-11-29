------------------------------- MODULE Named -------------------------------
(* A definition that is a variable, primed or not, on the left of an       *)
(* equation that gives the variable its value: `c == x` in the initial     *)
(* predicate and in `c' = 2`, `a == x'` in `a = ...`. TLC follows the      *)
(* definition to the variable; kripke read the variable before it had a    *)
(* value.                                                                  *)
EXTENDS Naturals

VARIABLES x, y

c == x
a == x'

Init == c = 0 /\ y = 0
Step == a = (x + 1) % 3 /\ UNCHANGED y
Jump == c' = 2 /\ y' = 1 - y
Next == Step \/ Jump
=============================================================================
