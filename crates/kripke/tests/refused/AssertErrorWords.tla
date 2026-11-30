--------------------------- MODULE AssertErrorWords ---------------------------
\* AssertError whose expression fails in other words than err: kripke's
\* message for an index outside a tuple is not TLC's ("Attempted to access
\* index 2 of tuple ..."), so it cannot tell what TLC's AssertError gives,
\* and refuses rather than answer FALSE.
EXTENDS TLCExt

ASSUME AssertError("Attempted to access index 2 of tuple\n<<1>>\nwhich is out of bounds.", <<1>>[2])

VARIABLE x
Init == x = 0
Next == UNCHANGED x
=============================================================================
