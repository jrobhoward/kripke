------------------------------ MODULE Sorted ------------------------------
(* A log sorted by its vector clocks, which kripke refuses.                 *)
EXTENDS VectorClocks

Log == CausalOrder(<<1>>, LAMBDA l : l, LAMBDA l : l, LAMBDA l : l)

VARIABLE x
Init == x = Log
Next == UNCHANGED x
=============================================================================
