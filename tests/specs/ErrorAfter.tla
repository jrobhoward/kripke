------------------------------ MODULE ErrorAfter ------------------------------
\* An error in one action of a state's after another action's successors:
\* TLC collects an action's successors whole and checks and queues them
\* before it walks the next action, so those of Up are counted, and one
\* that violates an invariant is reported rather than Bad's error.
EXTENDS Integers
VARIABLE x
Init == x = 0
Up == x' = x + 1
Bad == x = 1 /\ x' = 1 \div (x - 1)
Next == Up \/ Bad
Inv == x < 2
Wide == x < 5
=============================================================================
