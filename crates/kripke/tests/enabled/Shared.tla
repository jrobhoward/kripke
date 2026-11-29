------------------------------- MODULE Shared -------------------------------
(* `x' = 0 /\ y' = 1` is enabled in Halves whatever stands for x and y:    *)
(* ENABLED binds the instantiated module's own primed variables. With one  *)
(* variable for both, replacing first would make it `z' = 0 /\ z' = 1`,    *)
(* which nothing enables. The unprimed `x # y` is of what stands for them. *)
(* An action passed to an operator that takes its ENABLED is replaced      *)
(* first, in TLC: `Through` and `Can(Step)` are of `z' = z /\ z' = z + 1`. *)
EXTENDS Naturals

VARIABLE z

I == INSTANCE Halves WITH x <- z, y <- z

Init == z = 0
Next == z' = 1 - z

Inv == /\ I!Both
       /\ ~I!Apart
       /\ I!Direct
       /\ ~I!Through
       /\ ~I!Can(I!Step)
=============================================================================
