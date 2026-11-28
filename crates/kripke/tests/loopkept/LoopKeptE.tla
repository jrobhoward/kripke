----------------------------- MODULE LoopKeptE ------------------------------
(* As LoopKept, through an action's `\E`: `Before` reads only x, given     *)
(* before the inner loop; `Both` and `After` read what each binding gives. *)
EXTENDS Naturals

VARIABLES x, y, z
Before == x * 2
Both == x + y
After == z
Choices == {n \in 0..4 : n <= Before}
Init == x = 0 /\ y = 0 /\ z = 0
Next == /\ x < 3
        /\ \E v \in {x + 1, x + 2} :
              /\ x' = v
              /\ \E c \in Choices' :
                    /\ y' = c
                    /\ Both' # 3
                    /\ \E w \in {y', Before'} : z' = w
                    /\ After' # 2
                    /\ Before' >= x'
=============================================================================
