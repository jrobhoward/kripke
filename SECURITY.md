# Security

## Reporting a vulnerability

Report it privately: the repository's Security tab on GitHub, "Report a vulnerability". Please do not open a public issue for it. Kripke is maintained by one person in spare time; a report is read, answered and fixed as that allows, and there is no bounty.

Fixes go into the latest release only.

## What a specification can do

A specification is a program that kripke runs. Checking one of unknown origin is like running a script of unknown origin, and belongs in the same kind of sandbox.

- **It reads and writes files it names.** The Json module's readers (`JsonDeserialize`, `ndJsonDeserialize`) read any file the process can read, and its writers (`JsonSerialize`, `ndJsonSerialize`) write any file it can write, as TLC's do. `IOEnv` reads the environment.
- **It runs no process.** The CommunityModules operators that run one (`IOExec` and its family) are refused by name, where TLC runs them.
- **It can use all the time, memory and disk there is.** A model need not be finite, and nothing bounds a run but the machine.

## What counts as a vulnerability

- **Writing or reading outside what was named.** Kripke writes to the run's directory (`-metadir`), to the files its options name (`-dump`, `-dumpTrace`, `-userFile`, `-result`) and to what the specification's Json writers name. Anything else written, or a process started, is a vulnerability.
- **A run's directory that misleads.** `-recover` checks the digests of what it reads back. A damaged or crafted directory that makes it report a result the uninterrupted run would not have is a vulnerability; one that makes it stop with an error is not.

Not vulnerabilities, but bugs worth an ordinary issue: a crash on any input, and above all a wrong answer, a model kripke passes that TLC does not.
