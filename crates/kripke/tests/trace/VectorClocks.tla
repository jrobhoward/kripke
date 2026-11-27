---------------------------- MODULE VectorClocks ----------------------------
(* A stand-in for the CommunityModules' VectorClocks, for a test: TLC's    *)
(* Java override of CausalOrder, and kripke, replace the definition.       *)
CausalOrder(log, clock(_), node(_), domain(_)) == log
=============================================================================
