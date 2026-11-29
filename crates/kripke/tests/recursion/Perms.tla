------------------------------- MODULE Perms -------------------------------
(* A recursion that never ends, through set constructors: `Perms(S)` where *)
(* `Perms(S \ {e})` was meant. Each level takes more stack than an         *)
(* operator's application alone, so the stack is used before the count of  *)
(* applications is reached: an evaluation error, not an abort.             *)
EXTENDS Naturals, Sequences

VARIABLE x
RECURSIVE Perms(_)
Perms(S) == IF S = {} THEN {<<>>}
            ELSE UNION {{<<e>> \o p : p \in Perms(S)} : e \in S}
Init == x = Perms({1, 2})
Next == x' = x
=============================================================================
