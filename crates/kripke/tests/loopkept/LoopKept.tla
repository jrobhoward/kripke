------------------------------ MODULE LoopKept ------------------------------
(* Definitions evaluated for each next value of a variable (`y' \in S`):  *)
(* `Before` reads only x, given before the loop, and is kept for it;      *)
(* `Both` reads y too, and `After` reads z, given after it: evaluated for *)
(* each value. `Choices` (a set) is kept too.                             *)
EXTENDS Naturals

VARIABLES x, y, z
Before == x * 2
Both == x + y
After == z
Choices == {n \in 0..4 : n <= Before}
Init == x = 0 /\ y = 0 /\ z = 0
Next == /\ x < 3
        /\ x' \in {x + 1, x + 2}
        /\ y' \in Choices'
        /\ Both' # 3
        /\ z' \in {y', Before'}
        /\ After' # 2
        /\ Before' >= x'
=============================================================================
