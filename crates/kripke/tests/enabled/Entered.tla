------------------------------ MODULE Entered ------------------------------
(* An instance entered inside an ENABLED: `ENABLED Next`, where `Next`     *)
(* uses `C!Put` and then reads `box'`. The instance's `box'` is this       *)
(* module's, which stands for it, so the conjunct after `C!Put` finds its  *)
(* value; only for an ENABLED written inside the instance are its primed   *)
(* variables its own (Shared.tla). tlaplus/Examples' EnvironmentController *)
(* has this shape, under its fairness.                                     *)
EXTENDS Naturals

VARIABLES box, seen

C == INSTANCE Chan

Init == box = 0 /\ seen = 0
Next == C!Put(1 - box) /\ seen' = box'

Inv == ENABLED Next
=============================================================================
