------------------------------ MODULE Lambdas ------------------------------
(* Functions over sets that cannot be listed, held in records, tuples and  *)
(* other functions, returned by operators and changed by EXCEPT, as TLC's  *)
(* FcnLambdaValue.                                                        *)
EXTENDS Naturals, Integers, Sequences, TLC

Succ == [n \in Nat |-> n + 1]
Shift(k) == [n \in Nat |-> n + k]
Apply(f, a) == f[a]
fib[n \in Nat] == IF n < 2 THEN n ELSE fib[n - 1] + fib[n - 2]
Table == [r |-> [n \in Int |-> -n], s |-> 2]
Adder == [n \in Nat |-> [m \in Nat |-> n + m]]

ASSUME PrintT(<<"record", [f |-> Succ].f[3]>>)
ASSUME PrintT(<<"tuple", <<Succ>>[1][5]>>)
ASSUME PrintT(<<"operator", Apply(Shift(2), 3)>>)
ASSUME PrintT(<<"nested", Adder[2][3]>>)
ASSUME PrintT(<<"recursive", [g |-> fib].g[10]>>)
ASSUME PrintT(<<"table", Table.r[Table.s]>>)
ASSUME PrintT(<<"except", [Succ EXCEPT ![3] = 0][3], [Succ EXCEPT ![3] = 0][4]>>)
ASSUME PrintT(<<"domain", DOMAIN Succ>>)
ASSUME PrintT(<<"pairs", [a \in Nat, b \in Int |-> a - b][2, 5]>>)
ASSUME PrintT(<<"sequences", [s \in Seq(Nat) |-> Len(s)][<<4, 5, 6>>]>>)
ASSUME PrintT(<<"shown", Succ>>)

VARIABLE x
Init == x = Apply(Shift(1), 0)
Next == x < 3 /\ x' = Succ[x]
=============================================================================
