------------------------------ MODULE Unparsed ------------------------------
\* Extends a module that is there but does not parse: its error is the one
\* reported, with its file, not a module not found.
EXTENDS Broken

VARIABLE x
Init == x = 0
Next == UNCHANGED x
=============================================================================
