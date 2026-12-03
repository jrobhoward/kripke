---- MODULE Holds ----
\* Each assumption is true in TLC 2026.02.28 too (crates/kripke/tests/expressions.rs).
EXTENDS Integers, Sequences, FiniteSets, TLC, Bags, TLCExt

Inc(x) == x + 1
a !! b == <<a, b>>
Apply1(Op(_), x) == Op(x)
Apply2(Op(_, _), x, y) == Op(x, y)
s ^+ == s + 1
Lazy3[i, j \in Int, <<k, l>> \in Int \X Int, m \in {5, 7, 8}] == i + j + k + l + m
LazyPair[<<k, l>> \in Nat \X Nat] == k * l
Twice(F(_), x) == F(F(x))
Fact[n \in Nat] == IF n = 0 THEN 1 ELSE n * Fact[n - 1]
RECURSIVE Sum(_)
Sum(s) == IF s = {} THEN 0 ELSE LET x == CHOOSE y \in s : TRUE IN x + Sum(s \ {x})

\* Integers
ASSUME 7 \div 2 = 3
ASSUME (-7) \div 2 = -4
ASSUME 7 % 3 = 1
ASSUME (-7) % 3 = 2
ASSUME 2 ^ 10 = 1024

ASSUME 3 - 5 = -2
ASSUME 3 * 4 = 12
ASSUME -(3) = 0 - 3
ASSUME 1..3 = {1, 2, 3}
ASSUME 3..1 = {}
ASSUME 1 < 2 /\ 2 <= 2 /\ 3 > 2 /\ 3 >= 3
ASSUME 5 \in Nat /\ -1 \notin Nat /\ -1 \in Int

ASSUME 2147483647 - 1 = 2147483646

\* Sequences
ASSUME Len(<<>>) = 0
ASSUME <<1>> \o <<2, 3>> = <<1, 2, 3>>
ASSUME Append(<<1>>, 2) = <<1, 2>>
ASSUME Head(<<4, 5>>) = 4
ASSUME Tail(<<4, 5>>) = <<5>>
ASSUME SubSeq(<<1, 2, 3, 4>>, 2, 3) = <<2, 3>>
ASSUME SubSeq(<<1, 2>>, 2, 1) = <<>>
ASSUME <<1, 2>> \in Seq({1, 2}) /\ <<3>> \notin Seq({1, 2}) /\ <<>> \in Seq({})
ASSUME SelectSeq(<<1, 2, 3, 4>>, LAMBDA x : x % 2 = 0) = <<2, 4>>
ASSUME "ab" \o "cd" = "abcd"
ASSUME Len("abc") = 3

\* FiniteSets
ASSUME Cardinality({}) = 0 /\ Cardinality(1..10) = 10 /\ Cardinality({1, 2, 2}) = 2
ASSUME IsFiniteSet({1}) /\ ~IsFiniteSet(Nat)
ASSUME Cardinality(SUBSET {1, 2, 3}) = 8
ASSUME Cardinality([{1, 2} -> {1, 2, 3}]) = 9
ASSUME Cardinality({1, 2} \X {3, 4}) = 4
ASSUME Cardinality([a : {1, 2}, b : {3}]) = 2

\* TLC
ASSUME (1 :> "a") = [x \in {1} |-> "a"]
ASSUME (1 :> 2 @@ 2 :> 3)[2] = 3
ASSUME ([a |-> 1] @@ [a |-> 2, b |-> 3]) = [a |-> 1, b |-> 3]
ASSUME Cardinality(Permutations({1, 2, 3})) = 6
ASSUME SortSeq(<<3, 1, 2>>, LAMBDA a, b : a < b) = <<1, 2, 3>>
ASSUME ToString(42) = "42"
ASSUME ToString(<<1, 2>>) = "<<1, 2>>"
ASSUME ToString("a") = "\"a\""
ASSUME ToString({2, 1}) = "{1, 2}"
ASSUME Assert(TRUE, "never shown")
ASSUME TLCEval(1 + 1) = 2
ASSUME RandomElement({5}) = 5
ASSUME TLCSet(1, 7) /\ TLCGet(1) = 7

\* Sets
ASSUME {1, 2} \cup {3} = {1, 2, 3}
ASSUME {1, 2} \cap {2, 3} = {2}
ASSUME {1, 2} \ {2} = {1}
ASSUME 1 \in {1} /\ 2 \notin {1} /\ {1} \subseteq {1, 2} /\ ~({3} \subseteq {1, 2})
ASSUME UNION {{1}, {2}} = {1, 2}
ASSUME SUBSET {1} = {{}, {1}}
ASSUME {x \in 1..4 : x > 2} = {3, 4}
ASSUME {x * 2 : x \in 1..2} = {2, 4}
ASSUME {<<x, y>> \in {1, 2} \X {3} : x = 1} = {<<1, 3>>}
ASSUME {x + y : x \in {1, 2}, y \in {10}} = {11, 12}
ASSUME BOOLEAN = {TRUE, FALSE}
ASSUME "a" \in STRING
ASSUME "a" \in Nat \cup {"a"} /\ "a" \in {"a"} \cup Nat /\ {} \cup Nat = Nat

ASSUME {1, 2} \in SUBSET {1, 2, 3} /\ {4} \notin SUBSET {1, 2, 3}
ASSUME <<1, "a">> \in {1} \X {"a"}

\* Functions and records
ASSUME [x \in 1..2 |-> x * x] = <<1, 4>>
ASSUME DOMAIN <<7, 8>> = {1, 2}
ASSUME DOMAIN [a |-> 1] = {"a"}
ASSUME [a |-> 1].a = 1
ASSUME [[a |-> 1] EXCEPT !.a = @ + 1].a = 2
ASSUME [<<1, 2>> EXCEPT ![2] = 9] = <<1, 9>>
ASSUME [[x \in {1, 2} |-> <<x>>] EXCEPT ![1][1] = 5][1] = <<5>>
ASSUME [a : {1, 2}, b : {3}] = {[a |-> 1, b |-> 3], [a |-> 2, b |-> 3]}
ASSUME [x \in {1, 2} |-> x] \in [{1, 2} -> Nat]
ASSUME [a |-> 1, b |-> 2] \in [a : Nat, b : {2}]
ASSUME [x, y \in {1, 2} |-> x + y][1, 2] = 3
ASSUME Fact[5] = 120

\* Logic and binding
ASSUME (TRUE => FALSE) = FALSE /\ (FALSE => FALSE)
ASSUME (TRUE <=> TRUE) /\ ~(TRUE <=> FALSE)
ASSUME ~FALSE /\ (FALSE \/ TRUE)
ASSUME IF 1 = 1 THEN TRUE ELSE FALSE
ASSUME CASE 1 = 2 -> FALSE [] OTHER -> TRUE
ASSUME CASE 1 = 2 -> FALSE [] 2 = 2 -> TRUE
ASSUME LET x == 2 IN x + 1 = 3
ASSUME LET f(a, b) == a - b IN f(5, 2) = 3
ASSUME \A x \in {} : FALSE
ASSUME \E x \in {1, 2} : x = 2
ASSUME ~(\E x \in {} : TRUE)
ASSUME \A x \in {1, 2}, y \in {3} : x < y
ASSUME \E <<x, y>> \in {<<1, 2>>} : x + y = 3
ASSUME (CHOOSE x \in {1, 2, 3} : x > 2) = 3
ASSUME Twice(Inc, 1) = 3
ASSUME Twice(LAMBDA y : y * 2, 3) = 12
ASSUME Sum({1, 2, 3}) = 6
\* Operators passed as arguments by their symbols: the prefix minus, a
\* postfix operator, and the prefix operators that are words.
ASSUME Apply1(-., 3) = -3 /\ Apply2(+, 1, 2) = 3 /\ Apply1(^+, 4) = 5
ASSUME Apply1(SUBSET, {1}) = {{}, {1}} /\ Apply1(UNION, {{1}, {2}}) = {1, 2}
ASSUME Apply1(DOMAIN, <<7>>) = {1}
\* A record's field named by a reserved word, after a `.`.
ASSUME [x \in {"NEW", "THEN"} |-> 1].NEW = 1
ASSUME [[x \in {"NEW", "IF"} |-> 1] EXCEPT !.IF = 5].IF = 5
\* TLCExt's operators that are their definitions.
ASSUME TLCNoOp(3) = 3 /\ TLCCache(1 + 2, {1}) = 3 /\ AssertEq(1 + 1, 2)
\* Functions over sets that cannot be listed, applied without being made,
\* with tuple patterns among their bounds.
ASSUME Lazy3[1, 2, <<3, 4>>, 5] = 15 /\ Lazy3[<<1, 2, <<3, 4>>, 5>>] = 15
ASSUME LazyPair[<<3, 4>>] = 12
\* `\exists` and `\forall`, as SANY reads them, and the infix `!!`.
ASSUME \exists i \in {1, 2, 3} : i = 2
ASSUME \forall i \in {1, 2, 3} : \exists j \in {i} : j > 0
ASSUME ~ \exists i \in {1, 2, 3} : i = 5
ASSUME 1 !! 2 = <<1, 2>>
\* A function whose bound is a tuple pattern is on the set's elements, the
\* tuples, also for a pattern of one name and beside other bounds.
ASSUME [<<y>> \in {<<1>>, <<2>>} |-> y + 1][<<2>>] = 3
ASSUME DOMAIN [<<y>> \in {<<1>>, <<2>>} |-> y] = {<<1>>, <<2>>}
ASSUME [<<a, b>> \in {<<1, 2>>}, c \in {7} |-> a + b + c][<<1, 2>>, 7] = 10
ASSUME DOMAIN [<<a, b>> \in {<<1, 2>>}, c \in {7} |-> 0] = {<<<<1, 2>>, 7>>}
ASSUME DOMAIN [<<a>> \in {<<1>>}, <<b>> \in {<<9>>} |-> a + b] = {<<<<1>>, <<9>>>>}
\* Bags: IsABag as TLC's Java override decides it, FALSE where the module's
\* definition fails.
ASSUME IsABag(SetToBag({1, 2}))
ASSUME IsABag(<<1, 2>>) /\ IsABag(<<>>) /\ IsABag([a |-> 1, b |-> 2])
ASSUME IsABag([i \in {5, 7} |-> i])
ASSUME ~IsABag(<<0>>) /\ ~IsABag([a |-> "x"])
ASSUME ~IsABag(TRUE) /\ ~IsABag(3) /\ ~IsABag({1}) /\ ~IsABag("s")
\* A product is empty at its first empty factor, those after it not listed,
\* as TLC's enumerator goes through them; SUBSET of a non-set is made.
ASSUME ({} \X <<1>>) = {}
ASSUME ~\E x \in {} \X <<1>> : TRUE
ASSUME Len(<<SUBSET 3>>) = 1
\* A set operation on a value that is no set, as TLC's Reducible operand makes
\* it: a union lazily, an intersection or difference of an empty set empty.
ASSUME 1 \in {1} \cup 3
ASSUME Len(<<{1} \cup 3>>) = 1 /\ Len(<<3 \ {1}>>) = 1
ASSUME ({} \cap 3) = {} /\ ({} \ 3) = {}
\* A function compared with a record of another size, and a set of both.
ASSUME <<1, 2, 3>> # [a |-> 1] /\ [a |-> 1] # <<>>
ASSUME {[a |-> 1], <<1, 2>>} # {}
ASSUME {} \subseteq 1
\* A filter of a value that is no set, never tested: TLC keeps it as a
\* description and fails only where it is listed or tested.
ASSUME {} \subseteq {v \in TRUE : v}
\* Records of other fields differ before their values are compared.
ASSUME [f |-> FALSE, g |-> 1] # [f |-> 2, h |-> 3]
\* TLCExt's TLCModelValue: the model value of that name.
ASSUME TLCModelValue("mv") = TLCModelValue("mv") /\ TLCModelValue("mv") # TLCModelValue("mw")
\* A set of records is empty at its first empty field set, the others not listed.
ASSUME [g : {}, h : 3] = {} /\ ~\E r \in [g : {}, h : 3] : TRUE
\* Quantifiers whose bodies make several megabytes, which kripke goes on with in
\* scratch arenas: decided early, late and never, one inside another, and a LET
\* definition first read late evaluated once.
Wide(i) == [j \in 1..100 |-> i * j]
ASSUME \A i \in 1..3000 : LET f == Wide(i) IN f[100] = 100 * i
ASSUME \E i \in 1..3000 : LET f == Wide(i) IN f[100] = 299000
ASSUME ~\E i \in 1..3000 : LET f == Wide(i) IN f[100] = 1
ASSUME \A i \in 1..60 : \A j \in 1..60 : LET f == Wide(i) g == Wide(j) IN f[j] = g[i]
ASSUME /\ TLCSet(7, 0)
       /\ LET once == TLCSet(7, TLCGet(7) + 1)
          IN  \A i \in 1..3000 : LET f == Wide(i) IN f[1] = i /\ (i > 2500 => once)
       /\ TLCGet(7) = 1
====
