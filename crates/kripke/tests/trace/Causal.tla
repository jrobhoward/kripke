------------------------------ MODULE Causal ------------------------------
(* A log of five nodes sorted by its vector clocks: node "1"'s line has    *)
(* seen node "0"'s, node "3"'s has seen node "2"'s, and the rest are       *)
(* unrelated, so their order follows TLC's hash codes of the nodes' names  *)
(* under the run's -fp.                                                    *)
EXTENDS VectorClocks, TLC

Log == << [n |-> "1", vc |-> ("0" :> 1 @@ "1" :> 1)],
          [n |-> "0", vc |-> ("0" :> 1)],
          [n |-> "4", vc |-> ("4" :> 1)],
          [n |-> "2", vc |-> ("2" :> 1)],
          [n |-> "3", vc |-> ("3" :> 1 @@ "2" :> 1)] >>

Sorted == CausalOrder(Log, LAMBDA l : l.vc, LAMBDA l : l.n, LAMBDA vc : DOMAIN vc)

ASSUME PrintT([i \in DOMAIN Sorted |-> Sorted[i].n])

VARIABLE x
Init == x = 0
Next == UNCHANGED x
=============================================================================
