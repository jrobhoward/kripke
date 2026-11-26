------------------------------ MODULE Refused ------------------------------
(* An assumption that writes a file through CSV, which kripke refuses.      *)
EXTENDS CSV

ASSUME CSVWrite("%1$s", <<1>>, "out.csv")

VARIABLE x
Init == x = 0
Next == UNCHANGED x
=============================================================================
