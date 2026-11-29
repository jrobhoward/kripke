------------------------------- MODULE Outer -------------------------------
(* `UNCHANGED v` under `ENABLED`, where `v` stands for an expression that  *)
(* holds an `ENABLED` of another `UNCHANGED`: the walk of the first enters *)
(* the second while it lists its variables.                                *)
VARIABLE x
B == UNCHANGED x
I == INSTANCE Inner WITH v <- IF ENABLED B THEN x ELSE 0
Init == x = 0
Next == x' = x /\ ENABLED I!A
=============================================================================
