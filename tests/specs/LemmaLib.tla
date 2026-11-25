------------------------------- MODULE LemmaLib -------------------------------
(* Named lemmas about K, which Lemmas evaluates for several K through a
   parameterized instance. *)
EXTENDS Naturals

CONSTANT K

LEMMA Small == K < 10

LEMMA Doubled == 2 * K = K + K
=============================================================================
