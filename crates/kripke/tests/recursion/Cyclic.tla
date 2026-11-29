------------------------------- MODULE Cyclic -------------------------------
(* The configuration replaces `Init` by a definition that names `Init`: a  *)
(* recursion no RECURSIVE statement declares. TLC reports its own stack's  *)
(* overflow; kripke counts the applications of a replaced definition as it *)
(* does an operator's, and reports the recursion. CyclicValue.cfg does the *)
(* same with a definition evaluated to a value, `Start`.                   *)
EXTENDS Naturals

VARIABLE x

Start == 0
Later == Start + 1

Init == x = Start
MoreInit == Init /\ x < 2

Next == x' = (x + 1) % 3
Spec == Init /\ [][Next]_x
=============================================================================
