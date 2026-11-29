---------------------------- MODULE Parametrized ----------------------------
(* The specification is an operator applied to an argument: the `Spec` of  *)
(* a parametrized instance. kripke does not take it apart into its initial *)
(* predicate and action; it refuses it by name, where it once found no     *)
(* initial predicate, checked no state and reported no error. TLC checks   *)
(* it (five states).                                                       *)
VARIABLE y

IM(x) == INSTANCE Cycle
ISpec == IM(y)!Spec
=============================================================================
