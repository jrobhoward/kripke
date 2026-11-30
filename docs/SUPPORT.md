# Kripke: What is supported

2026-11-29 · Companion to [DESIGN.md](DESIGN.md) and [ROADMAP.md](ROADMAP.md)

For deciding whether kripke checks a specification: what it takes, what it refuses, and where its output is not TLC's. The rule throughout is that kripke refuses by name what it does not do, rather than check less; nothing below is skipped in silence. The reference is TLC 2026.02.28 ([REFERENCES.md](REFERENCES.md)).

## What kripke checks

- **Exhaustive search**, breadth first: invariants, `[][A]_v` properties, deadlock, constraints and action constraints, `SYMMETRY`, `VIEW`, `ALIAS`, `ASSUME`, `POSTCONDITION`.
- **Temporal properties**: `[]`, `<>`, `~>`, `[]<>`, `<>[]`, `WF` and `SF`, and `\A x \in S` over them, under the specification's fairness.
- **Random simulation** (`-simulate`), with the same checks on each trace.
- **Reachability goals** (`-reach`, kripke's own): the shortest behavior to each of several state predicates in one search.

## The configuration file

| Entry | Supported |
| --- | --- |
| `SPECIFICATION`, or `INIT` and `NEXT` | yes |
| `INVARIANT(S)`, `PROPERTY`/`PROPERTIES` | yes |
| `CONSTANT(S)`: values, model values, sets of model values, `<-` replacements, `[M]` for one module's | yes; an entry for a named instance's constant (`I!c`) is refused |
| `CONSTRAINT(S)`, `ACTION_CONSTRAINT(S)` | yes |
| `SYMMETRY`, `VIEW`, `ALIAS`, `POSTCONDITION(S)`, `CHECK_DEADLOCK` | yes |
| `_PERIODIC`, `_RL_REWARD`, `_POSSIBLE` | no, refused by name |

Where TLC takes any token, kripke asks for an identifier. A name with no definition is refused in TLC's words; for an `ALIAS`, which TLC ignores, too.

## The command line

`kripke -help` is the list. Options TLC has keep TLC's spelling and meaning.

| Options | What kripke does |
| --- | --- |
| `-config`, `-workers N` and `auto`, `-deadlock`, `-checkpoint`, `-metadir`, `-recover`, `-simulate num=N`, `-depth`, `-seed`, `-aril`, `-fp`, `-fpmem`, `-dump` (states, and `dot` with `colorize`, `actionlabels`, `constrained`), `-dumpTrace tla`, `-continue`, `-inv`, `-postCondition`, `-view`, `-difftrace`, `-userFile`, `-nowarning` | as TLC |
| `-fpbits`, `-gzip`, `-teSpecOutDir`, `-noGenerateSpecTE`, `-maxSetSize` | accepted, without effect |
| `-lncheck` | accepted (`default`, `final`, `seqfinal`, `off`); liveness is checked after the search, as TLC's `final` |
| `-terse`, `-dfid`, `-generate`, `-loadTrace`, `-cleanup`, `-dumpTrace json`, `-simulate file=` and `stats=`, `-difftrace` with `ALIAS`, `-inv` and `-postCondition` when SANY reads the modules | refused by name |
| `-coverage`, `-tool`, `-debugger` | refused; not planned |
| `-invlevel` | not known to kripke: refused as any unknown option |
| `-result FILE`, `-reach P,~Q`, `-queuemem MB`, `-tui`, `-xml FILE` | kripke's own |

`-tool` is how the TLA+ extension for VS Code and the Toolbox run TLC, so neither drives kripke.

## The language

Kripke reads TLA+ with its own front end and gives the semantic tree SANY gives on every module of its test suites. PlusCal is not translated: kripke checks the translation in the file. Proofs are skipped, as TLC skips them.

Refused by name, where TLC checks it:

- **Subexpression names** with arguments or selectors other than a number, `:` or a label (`A(x)!1`, `Op!<<`), and an unnamed `INSTANCE` in a `LET`.
- **`TLCGet("spec")`, `TLCGet("action")`, `TLCGet("all")`**, and `TLCGet("stats")` during a simulation.
- **TLC's `JavaTime`**, the clock's time, which no result of kripke's depends on, and TLCExt's `PickSuccessor`, which asks at the terminal which successor to take.
- **Expressions nested more than 1,024 deep** or more than 10,000 operators high. TLC overflows its own stack before the first.
- **A set of more than 2^31 - 1 elements** made as a list. TLC's own limit is 10^6 (`-maxSetSize`) where it lists a set, and none where it goes through one element by element, which kripke does in fewer places.

What TLC refuses, kripke refuses too: unbounded quantifiers and `CHOOSE`, a decimal number (the front end's refusal, where TLC says it cannot handle real numbers), `\EE` and `\AA`, an action in a temporal formula other than as `[]<>A` or `<>[]A`, `[]S` in a specification for a state predicate `S` (in TLC's words, with its exit status), a `WF_v(A)` or `SF_v(A)` whose `A` leaves a variable of `v` without a value (TLC's error, where TLA+ would let the variable change).

## The standard modules and CommunityModules

TLC's standard modules are built in, their text the jar's own: `Naturals`, `Integers`, `Reals`, `Sequences`, `FiniteSets`, `Bags`, `TLC`, `TLCExt`, `Randomization`, `Json`, `RealTime` and `Toolbox`. The operators TLC implements in Java are implemented in kripke. Other modules are read from beside the specification and from the directories `KRIPKE_TLA_LIBRARY` names: the TLAPS library, or CommunityModules' `.tla` files unpacked from its jar.

CommunityModules' operators that TLC implements in Java are implemented in kripke, 66 of the jar's 70 natively or refused by name (2026-11-27), and SequencesExt's `ReplaceAllSubSeqs` and `ReplaceFirstSubSeq` of strings, which it overrides otherwise, as TLC does (2026-11-29). Refused:

| Operators | Why |
| --- | --- |
| IOUtils' `IOExec`, `IOEnvExec`, `IOExecTemplate`, `IOEnvExecTemplate` | they run a process |
| IOUtils' `IOSerialize`, `IODeserialize`, `Serialize`, `Deserialize`; CSV's `CSVWrite`, `CSVWriteRecord`, `CSVRead`, `CSVRecords` | files in Java's own formats, or not yet done |
| CBOR's four; SVG's `SVGElemToString`, `NodeOfRingNetwork`, `NodesOfDirectedMultiGraph`; GraphViz's `DotDiGraph` | they compute with Java libraries |
| Json's writers of a record or a function | TLC's own override fails on them |
| VectorClocks' `CausalOrder` of node identifiers that are model values | TLC orders them by a number kripke does not reproduce |

Json's readers and its writers of sequences read and write the files a specification names ([SECURITY.md](../SECURITY.md)).

TLCExt's `AssertError(err, exp)` is TLC's: TRUE when `exp` fails with the message `err`, FALSE when it has a value. Where `exp` fails with a message in other words than `err`, kripke refuses it, since some of its messages are not yet TLC's words (ROADMAP.md, "TLC's output, the rest") and TLC's might be `err`.

## Where the output is not TLC's

The verdict, the violated name, the distinct states, the depth and a safety counterexample are TLC's at one worker. These differ, each for the reason [DESIGN.md's "Differences from TLC"](DESIGN.md#differences-from-tlc) gives:

| What | TLC | kripke |
| --- | --- | --- |
| Several workers | counts, depth and counterexample after a violation depend on timing | one worker's, at any number of workers |
| States generated | counts each witness of a `\/` or `\E` inside a function applied before it is made, and the states between the halves of `A \cdot B` | counts each successor once; fewer generated, the same distinct states |
| A liveness counterexample | a lasso | a lasso, which may be another; the verdict and the property are TLC's |
| A temporal property whose violation needs both a finite behavior and a cycle (`<>P => <>[]Q`, or `[](P => []P)` under fairness) | 2026.02.28 reports the finite behavior during the search, also when the property holds; later builds do not | as the later builds: decided at the end, by a lasso |
| `-simulate num=N` | N traces on each worker, from its own random generator | N traces in all, from kripke's; other traces, the same messages |
| The collision estimate | of 64-bit fingerprints | of 128-bit ones, and says so |
| An evaluation error | the nested expressions it was evaluating, by position | the error's own place, in its message |
| The first lines | `TLC2 Version ...`, `Parsing file`, `Semantic processing` | `kripke <version>` |
| The outdegree line with several workers | depends on timing | one worker's |
| `RandomElement` | drawn anew at each state | a function of the set and `-seed` |
| Checkpoints | TLC's | kripke's own; neither recovers the other's |

Some error messages keep kripke's words where TLC prints a Java exception; ROADMAP.md's "TLC's output, the rest" lists them. An `AssertError` whose `err` is kripke's words for such a message and not TLC's is TRUE in kripke and FALSE in TLC.

## Exit statuses

TLC's, in [README.md](../README.md#from-a-script-or-an-agent).
