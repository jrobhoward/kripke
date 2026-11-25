------------------------------ MODULE IOUtils ------------------------------
\* A stand-in for the CommunityModules' IOUtils, for tests: kripke gives
\* IOEnv natively, as TLC does, by its module and name.
IOEnv == CHOOSE r \in [STRING -> STRING] : TRUE
=============================================================================
