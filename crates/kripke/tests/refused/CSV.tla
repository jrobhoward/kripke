-------------------------------- MODULE CSV --------------------------------
(* A stand-in for the CommunityModules' CSV, for a test: what TLC's Java    *)
(* override does (write a file) is refused by module and name, whatever     *)
(* the definition.                                                          *)
CSVWrite(template, val, file) == TRUE
=============================================================================
