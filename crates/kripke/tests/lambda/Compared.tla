------------------------------ MODULE Compared ------------------------------
(* Comparing a function over Nat needs its elements: an error, as in TLC. *)
EXTENDS Naturals

Succ == [n \in Nat |-> n + 1]
ASSUME Succ = Succ

VARIABLE x
Init == x = 0
Next == UNCHANGED x
=============================================================================
