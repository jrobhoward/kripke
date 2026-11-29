# Changelog

All notable changes are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- README says how to install: `cargo install --locked --git ... --tag`,
  a release being its source (checked from the tree with `cargo install
  --locked --path crates/kripke`).
- `scripts/tlc-tests.sh`: kripke against TLC on TLC's own test models
  (tlaplus/tlaplus's `test-model`, 423 configurations with a module of
  their name), a set kripke was not written against. With TLC 2026.11.28
  on 2026-11-29: 314 the same, 7 not finished by one of the two in 30 s,
  and 102 that differ, each under its cause in `corpus/tlc-tests.txt`.
  The first comparison had 244 the same; the entries under "Fixed" that
  name one of TLC's test models are what it found.
- TLCExt's `TLCNoOp`, `TLCCache` (each its first argument) and `AssertEq`
  (from its definition), which were refused by name.
- `scripts/workers-compare.sh`: kripke at one worker against several on
  the quick models of tlaplus/Examples, the whole output of each compared
  (verdict, counts, depth, every state of a counterexample), the times and
  the number of workers aside. At 8 workers on 2026-11-28: 137 of 138 the
  same; the other, `MCDieHardest`, assumes in its text that it has one
  worker (`corpus/workers-differ.txt`).
- `docs/SUPPORT.md`: the configuration entries, options, language and
  CommunityModules operators kripke supports and refuses, and where its
  output is not TLC's, on one page.
- A nightly CI job with Java (`.github/workflows/tlc.yml`): TLC's newest
  build run on the models of `tests/specs` and kripke compared with it
  (`scripts/specs-tlc.sh`, `corpus/specs.toml`: 75 models, all TLC's
  verdict, counts and depth with TLC 2026.02.28 on 2026-11-28), and the
  tests that compare kripke's front end with SANY, which skip where there
  is no jar. Until now no CI job ran TLC or SANY.
- `SECURITY.md` (what a specification can do when checked: read and write
  the files its Json operators name, read the environment, never run a
  process; what counts as a vulnerability and where it is reported),
  `CONTRIBUTING.md`, and issue forms for a disagreement with TLC and for a
  crash. The workflows' actions are pinned by commit.
- Tests that run the walk of subsets under a bound (`\E r \in SUBSET S`
  with `r \subseteq E` or `L \subseteq r` first): the two models written
  for it have their quantifier at the top of the action, where it is split
  into an action a subset and never walked, so no test ran the narrowing.
  Two more have it under a conjunct, with TLC 2026.02.28's counts and
  traces; `action.rs` goes from 76% of its lines run to 83%, the whole from
  88.2% to 88.5% (`scripts/check.sh coverage`).
- A panic is followed by what to do about it: that the fault is kripke's
  and not the specification's, where to report it and with what, and that
  the run's last checkpoint is still there for `-recover`; when an arena
  ran out of memory, that instead, and its usual cause (a set or function
  listed whole). The view's terminal is restored before either is printed.
- A fuzz target, `lower`: text through `kripke-syntax` to the semantic tree,
  SANY's semantic and level errors included, run nightly with the others
  (255,192 runs in 15 minutes locally, 2026-11-27, nothing found).
- `kripke-oracle --max-runtime SECS`: only the models whose corpus records
  that TLC took at most that long (tlaplus/Examples' `runtime`).
  `scripts/examples-quick.sh` runs kripke on the 138 tlaplus/Examples
  models of at most 10 seconds against their manifests' results, each
  difference listed with its cause in `corpus/examples-quick.txt` (6, all
  depths the manifests recorded otherwise), and a nightly CI job runs it
  (`.github/workflows/examples.yml`, 8.5 minutes at one worker locally).
- TLC's `-view` (a counterexample's states printed through `VIEW`: a tuple
  of variables as a state of those variables, named in declaration order
  and given the tuple's values in its order, as TLC prints it; another
  view as its value), `-difftrace` (of the states after the first, only
  the variables that changed, but a search's last state and a lasso's
  states in full, as TLC prints them; refused with `ALIAS`, after which
  TLC prints only the first state), `-userFile FILE` (what `Print` and
  `PrintT` print, a trace's rebuild included, to `FILE` instead) and
  `-aril N` (a simulation's seed adjusted, printed and in
  `TLCGet("config")`), compared with TLC 2026.02.28 on 30 probes;
  `-fpbits`, `-gzip` and `-teSpecOutDir` accepted without effect;
  `-terse`, `-dfid`, `-generate`, `-loadTrace`, `-cleanup`, `-coverage`,
  `-tool` and `-debugger` refused by name, with the reason.
- Functions over sets that cannot be listed (`[n \in Nat |-> n + 1]`,
  `[s \in Seq(S) |-> Len(s)]`, a recursive `f[n \in Nat] == ...`) as
  values, as TLC's `FcnLambdaValue`: held in records, tuples and other
  functions, returned by operators with parameters (`Apply(Shift(2), 3)`),
  changed by `EXCEPT`, their `DOMAIN` taken, and printed as TLC prints them
  (`[n \in Nat |-> <expression line 7, col 24 to line 7, col 28 of module
  M>]`), where kripke applied them only where written or by a definition's
  name and refused the rest ("cannot enumerate the infinite set Nat").
  Comparing one, or keeping one in a state, is an error, as in TLC.
- VectorClocks' `CausalOrder`, refused until now: the log sorted as TLC's
  Java override sorts it, the nodes visited in the order of a Java
  `HashMap` of TLC's hash codes under the run's `-fp` (TLC's FP64
  fingerprint of a string, integer or boolean; a `computeIfAbsent` map
  puts a new key at the head of its bucket), so the order, and the states
  a trace check generates, are TLC's at each `-fp`. tlaplus/Examples'
  `EWD998ChanTrace` gives TLC's verdict and counts at `-fp` 0, 1, 7, 63
  and 100 (11,154 to 11,202 states generated, 659 distinct, depth 655).
- TLC's `-dumpTrace tla FILE` (repeatable): a counterexample found (an
  invariant's, a property's, a deadlock's, a liveness lasso's) written as
  TLC writes it, a module of a `CounterExample` record of its states and
  steps, the file relative to the specification's directory (probed
  against TLC 2026.02.28 with CommunityModules on eight models, identical).
  `-dumpTrace json` is refused: TLC 2026.02.28 fails writing it.
- TLC's `-dump FILE` and `-dump dot[,colorize][,actionlabels][,constrained] FILE`: every
  state found, in TLC's order, to `FILE.dump`, or the state graph to
  `FILE.dot` in GraphViz's dot language, with TLC's edges, nodes, ranks,
  colors and legend (probed against TLC 2026.02.28 on seven models in 37
  forms; nodes are named by kripke's fingerprints, as TLC names them by
  its own); with `constrained` the steps outside the constraints too, as
  TLC draws them (an action constraint's step labeled with the first
  action constraint, where TLC names the one that fails). `-dump` with
  `-simulate` or `-recover` is refused.
- TLC's `-continue`: every state that violates an invariant is reported as
  TLC reports it during the search, an initial one included, with its
  behavior, and the search goes on, ending with TLC's "No error has been
  found." (exit 0) unless something else stops it (probed against TLC
  2026.02.28; the same at any worker count). Refused with `-simulate`.
- `-maxSetSize` is accepted; kripke keeps its own limit of 2^31 - 1
  elements (DESIGN.md, "Differences from TLC").
- TLC's `-inv EXPR` (repeatable) and `-postCondition M!OP`, as TLC reads
  them (probed against TLC 2026.02.28): each expression an invariant after
  the configuration's, named `__DebuggerExpr__` and the time as in TLC, an
  expression that does not parse or name what exists refused in TLC's
  words; `M` extended by the specification and `OP` checked after the search
  before the configuration's `POSTCONDITION`, an `OP` that `M` lacks
  refused as TLC refuses it (before the search, where TLC fails after it).
  With kripke's own front end only.
- 39 more CommunityModules operators natively, as TLC's Java overrides
  compute them (probed against TLC 2026.02.28 with CommunityModules'
  jar): SequencesExt's `SetToSeq`, `SetToSeqs`, `AllSubSeqs`, the folds,
  the selections, `Contains`, `IsPrefix`, `LongestCommonPrefix`,
  `RemoveFirst`, `RemoveFirstMatch`, `Suffixes`; FiniteSetsExt's `FoldSet`,
  `Quantify`, `kSubset`; Functions' `FoldFunction`, `FoldFunctionOnSet`,
  `IsInjective`, `AntiFunction`; Bitwise's operators; Combinatorics'
  `choose`; DyadicRationals' `Reduce`; Statistics' `ChiSquare`; IOUtils'
  `atoi`; Json's `ToJson`, `ToJsonArray`, `ToJsonObject`, `JsonSerialize`
  and `ndJsonSerialize`. Their definitions were slow (`SetToSeq(1..9)` ran
  out of memory, `FoldSet` of 100,000 numbers took minutes), errors (`atoi`,
  `Not(-1)`, `choose(30, 15)`), placeholders (`ChiSquare`), or gave other
  values: the folds took a set's elements in the reverse of TLC's order,
  `AllSubSeqs` gave subsequences reversed, `shiftR` of a negative number
  kept its sign. CBOR's, GraphViz's and SVG's operators whose definitions
  are placeholders are refused by name.
- `kSubset(k, S)`'s subsets are enumerated by quantifiers, `CHOOSE`,
  `x' \in S` and printing in the order of TLC's override (`{1, 2}, {1, 3},
  {2, 3}, {1, 4}`), so the states found and the counterexample are TLC's.
- A filter over a set that cannot be listed (`{n \in Nat : n > x'}`) reading
  the state being built, inside a set of records or functions
  (`[a : {n \in Nat : n > x'}]`), tested as TLC tests it, where kripke tried
  to list it.
- Operators given point by point in the configuration (`F(0) = 7`, `F(1) = 8`,
  `G(a, "s") = 0`), declared constants and definitions alike, refused until
  now: a table of the points, applied as TLC applies it, with TLC's error
  (`Attempted to apply operator: ... which is undefined.`) for a point not
  given.
- TLA+ written with Unicode symbols (`≜`, `∧`, `∈`, `⟨ ⟩`, `↦`, `□`, and the
  rest of TLA+'s table) is read by kripke's own front end as SANY reads it,
  each symbol as its ASCII form; `ℕ`, `ℤ` and `ℝ` are names, as in SANY.
- `VIEW` with `SYMMETRY`, refused until now: the view is evaluated of the
  least of a state's images by TLC's value ordering, the image TLC takes, so
  the counts are TLC's even for a view that names one element of a
  symmetric set.
- `kripke-oracle --filter =NAME` selects the model named exactly `NAME`,
  where a filter otherwise selects every model whose name contains it
  (`ewd998.EWD998` also selects `ewd998.EWD998Chan`).
- `kripke-puzzle` (in `examples/`) passes SIGTERM, SIGINT and SIGHUP on to
  the `kripke` it started (with `--tui`, SIGTERM alone) and ends as the
  signal would end it once kripke has, so no kripke is left running alone;
  through signal-hook, sent on with the system's `kill`. A weekly workflow
  runs the cube's two ignored tests (not yet run: nothing is pushed).
- Json's `JsonDeserialize` and `ndJsonDeserialize` read a file as TLC's
  Java override does (probed against TLC 2026.02.28): an object is a record,
  an array a tuple, a number an integer (its fraction cut off, wrapped to 32
  bits), `null` refused; the path relative to the working directory. Through
  serde_json in kripke-eval.
- `scripts/check.sh coverage` runs the tests under cargo-llvm-cov and
  gives each file's share of lines run (`target/check/coverage.txt`) and
  the total; not among the default checks, and no threshold.
- `kripke-puzzle --tui` (in `examples/`) runs each search in kripke's
  terminal view and prints the answer once a key closes it.
- `kripke-puzzle hanoi DISKS` (in `examples/`) solves the Towers of Hanoi
  in the fewest moves with tlaplus/Examples' `HanoiSeq.tla`, unchanged, or
  with `HanoiDisks.tla` (`--spec disks`: any number of pegs with `--pegs`,
  a fifteenth of the memory at 16 disks); the moves are read from the
  counterexample's states and checked against 2^n - 1, or the Frame-Stewart
  number with more pegs; `--count` checks 3^n states. `docs/tutorials/hanoi.md`
  measures both to 16 disks and compares with TLC, whose solutions on 16
  workers are not the shortest.
- `kripke-puzzle cube FILE` (in `examples/`) solves a 2 x 2 x 2 or
  3 x 3 x 3 cube in the fewest turns, from a scramble (`R U2 F'`) or the
  cube's six faces; `--quarter` counts quarter turns, `--count` counts the
  positions (3,674,160 for the 2 x 2 x 2, the farthest 11 turns from solved,
  as known), `--print-spec N` prints the specification, whose actions come
  from the cube's geometry. `docs/tutorials/cube.md` explains the model and
  measures where the 3 x 3 x 3 stops (seven turns: 104 million states, 89 s,
  22.6 GB).
- `examples/`, a workspace of its own: `kripke-puzzle sudoku FILE` writes a
  Sudoku as a TLA+ model, runs `kripke` and draws the solution from the
  counterexample in the `-result` JSON (`--unique` looks for a second
  solution, `--order` compares three next-state actions, `--keep DIR` leaves
  the model). `docs/tutorials/sudoku.md` builds the specification step by
  step. `scripts/check.sh examples` checks the workspace.
- The `-result` JSON has the counterexample: `trace`, each state with TLC's
  label, the label's action, module and location, and each variable as TLC
  prints it (`tla`) and as JSON (`json`: tuples as arrays, records as
  objects, `{"#set": ...}`, `{"#function": ...}`, `{"#model": ...}`);
  `lasso`, how a liveness counterexample's cycle closes; `goal_traces`, each
  `-reach` goal's trace. `trace_length` and `goals` stay as they were.
- `scripts/remote-check.sh TARGET` builds and tests the tree on another
  machine over ssh, with a search of a million states on 1 and 4 workers:
  FreeBSD and Linux on a Raspberry Pi, supported without a CI job (both
  pass, 2026-11-25).
- `kripke-oracle` runs TLC with jars beside `tla2tools.jar` and SANY's
  library path (`--tlc-class-path`, `--tlc-library`, or
  `KRIPKE_TLC_CLASS_PATH` and `KRIPKE_TLC_LIBRARY`), as tlaplus/Examples'
  CI runs it with the CommunityModules and the TLAPS modules; records of
  TLC without them are reused as before.
- `TLCSet("exit", TRUE)`: an exhaustive search ends after the state whose
  expansion set it (the first in TLC's order, at any number of workers),
  with no error and states left on the queue; a simulation ends after
  the step that set it, its trace not counted in the mean length, as TLC.
- `IOEnv` of the CommunityModules' IOUtils, natively as TLC: each
  environment variable's name to its value. tlaplus/Examples'
  `TestGraphs` now gives the manifest's result.
- `RandomSubset(k, S)` of module Randomization: `k` elements of `S`
  (all of them when it has no more, as TLC), drawn from the set, `k` and
  the seed as `RandomElement` draws, so that every worker chooses alike.
- A configuration's `c <- d` with `d` a declared constant (`Leader <- L`
  beside `L = L`) binds `c` to `d`'s value, as TLC; kripke looked for a
  definition `d` only. tlaplus/Examples' `EWD687a_anim` simulation now
  gives the manifest's result.
- TLC's line "The average outdegree of the complete state graph is ..."
  after a search that finds nothing, from each expanded state's new
  successors in the model, as one TLC worker counts them, at any number
  of workers; a checkpoint keeps the counts, and a recovery from one that
  did not leaves the line out.
- A function over a set that cannot be listed, applied where it is
  written (`[n \in Nat |-> 2 * n][7]`) or as an operator's argument,
  passed on or not, as TLC applies it; only one named by a definition
  was before.
- `TLCGet("revision")`: the record of TLC 2026.02.28, the release whose
  answers kripke gives, so that a specification's check of TLC's version
  (`TLCGet("revision").timestamp >= ...`) holds; it was refused.
- `ToString(v)`, `s \o t` of two strings, and `Len`, `Tail` and
  `SubSeq` of a string, as TLC takes them; strings made during the
  search: values like the specification's strings, after them in TLC's
  order and by text among themselves (DESIGN.md, "Strings made during
  the search"). They were refused.
- Temporal properties with `-simulate`, checked on each trace as TLC
  checks them (the trace's states, its steps and stuttering at each); a
  violation prints TLC's counterexample and exits 13. They were refused.
  A trace ending in a violation no longer counts in the mean length, as
  in TLC.
- `POSTCONDITION` with `-simulate`: evaluated after the traces, as TLC,
  with `TLCGet("stats")` a simulation's record (`traces`, `levelmean`,
  `levelvariance`, `generated`; `distinct` -1); a false one prints TLC's
  error and progress and exits 10. It was refused.
- `kripke-oracle` runs manyan as an oracle (`--oracle manyan`,
  `--reference` or `--candidate manyan`; `--manyan` or `KRIPKE_MANYAN`
  names the binary); on bulkhead's L1 configurations it gives TLC's
  results (ROADMAP O2).
- `-tui` with `-simulate`: the view shows the traces, the states checked
  and the traces' lengths, and no estimate of the time left.
- A temporal formula in the specification beyond `Init`, `[][Next]_v`
  and fairness (`<>[][A]_v`, `[]<>P`) is, with the fairness, the
  hypothesis the properties are checked under, as in TLC, where kripke
  refused it; tlaplus/Examples' `MCCRDT` now gives the manifest's result.
- `POSTCONDITION`, evaluated after a search (and liveness check) that
  found nothing, as TLC 2026.02.28: a false one is reported as
  `Error: Assumption <place> is false.` with the counts, exit 10; and
  `TLCGet("stats")` (`queue`, `distinct`, `initial`, `generated`,
  `diameter`, `duration`, `worker`) and its keys `diameter`, `generated`,
  `distinct`, `queue`, `duration`, the counts as of the last batch.
- `TLCGet("config")`, TLC's record of how the run checks (`mode`,
  `deadlock`, `worker`, `seed`; a simulation's `depth`, `traces`, `aril`,
  `sched`), the fields the specification names; `TLCGet("-D...")`, the
  key itself as for TLC's unset property, `"true"` for
  `-Dtlc2.tool.impl.Tool.cdot`; `RandomElement`, chosen from the set and
  `-seed` alike on every worker; `A \cdot B` as an action, the states `B`
  leads to from each state `A` leads to. tlaplus/Examples' `MCDieHardest`,
  `MCReplicatedLog`, `SpanTreeRandom` and `MCReachabilityTestRandomGraphs`
  now give the manifest's result.
- `-simulate` (ROADMAP K5): random traces to `-depth` steps (100 by
  default), from `-seed` or the clock's, on many workers, with TLC's
  messages; `num=N` is N traces in all, each reproducible from the seed
  and its number, so the result is the same at any worker count; the
  distinct states and the steps by each action in the JSON result;
  SIGINT or SIGTERM ends a run with its summary. Temporal properties with
  `-simulate` are refused.
- `-reach P,~Q,...` (not TLC's): reachability goals, state predicates
  the specification defines (`~` negating one); each reported with its
  shortest behavior, the first state in TLC's order where it holds, or as
  not reached, and in the JSON result; the search stops once every goal
  is reached (ROADMAP K6). On bulkhead's vacuity configurations each
  goal's behavior is the counterexample of its configuration run alone.
- `reached_digest` in the `-result` JSON: the wrapping sum of the
  fingerprints of the states found (of the view under `VIEW`), so that
  two runs reached the same set when their digests are equal; the same at
  any worker count and across `-recover` (ROADMAP K7). Checked on
  bulkhead's `DrF_Off1` and `L2_Crashes_Fixed1`, whose states are the same,
  under one `VIEW` of their shared variables: the same digest.
- Without `KRIPKE_TLC_JAR` or `-xml`, `kripke` reads the specification
  with its own front end (`kripke-syntax`), standard modules included, so
  no Java is needed; what it does not read yet it refuses by name. On
  `tests/specs` its output is the same as through SANY's export, traces'
  locations included.
- `scripts/pgo.sh`: the `kripke` binary built with profile-guided
  optimization, trained on 14 models of tlaplus/Examples and bulkhead
  (`target/pgo/use/release/kripke`); 10 to 12% faster on bulkhead's
  `DrF_Vac_Leased` and `DrR_Vac_Failback`, which it does not train on
  (BASELINE.md).
- `kripke-syntax` (ROADMAP P1, begun): a TLA+ lexer, SANY's tokens with
  their lines and columns (for `/\` and `\/` lists), nested comments,
  numbers in TLC's notations, strings with their escapes, proof steps,
  and `WF_`, `]_` and `>>_` split as SANY splits them. Every module of
  tlaplus/Examples and bulkhead (479) lexes. Not yet used by the command.
- `kripke-syntax`'s lowering of the syntax tree to `kripke-ir`, in the
  form kripke-sany's import of SANY's export gives: names resolved, the
  syntax as SANY's built-ins, `LET`, recursive function definitions,
  `EXCEPT`'s `@`, `LAMBDA`, instances named or not, with their
  substitutions (`I!Op` under `SubstIn`, an existing name kept as SANY
  keeps it). On every module of tlaplus/Examples and bulkhead that SANY
  accepts (438) and of `tests/specs` (40), every definition prints as
  SANY's, with its substitutions and location (10,388 and 315),
  and has SANY's level at every node (`levels`: SANY's built-in levels
  and weights, a definition weighing the parameters its body's level
  depends on, `SubstIn`, `@` after earlier changes of its `EXCEPT`).
  Named theorems and assumptions used as operators (`ASSUME A == e`,
  `P!L` through an instance) are definitions of their statements, as in
  kripke-sany. Modules written inside another are lowered where they
  are written, seeing what the outer one declared before them; a named
  `INSTANCE` in a `LET` gives the `LET` its `I!Op` definitions in SANY's
  order; a subexpression name (`Inv!2`, `Thm!:`, `Inv!P0` for a label)
  is SANY's `$Nop` of the node it selects. Definitions have SANY's locations (TLC's warning about
  a specification without fairness prints one). Not yet: subexpression
  names with arguments or other selectors (`A(x)!1`, `Op!<<`), an unnamed
  `INSTANCE` in a `LET`; it refuses them by name.
- Fuzz targets (`fuzz/`, cargo-fuzz, its own workspace) for
  `kripke-syntax`'s lexer, parser and order of declarations, for the
  configuration reader (what parses prints back to text that parses the
  same) and for the SANY XML reader, with a nightly CI job seeded from
  `tests/specs` and the SANY fixtures. The parser refuses expressions
  nested more than 128 deep or more than 10,000 operators high, and
  modules nested more than 128 deep, rather than overflow the stack.
- `kripke-syntax`'s parser, to a syntax tree (proofs skipped) whose
  expressions carry SANY's spans (first token's start to last token's
  end), which reads every module of both test suites, and SANY's order of a module's
  constants, variables and definitions, the order TLC prints a state's
  variables in, by simulating the `Hashtable` SANY keeps them in. It
  agrees with SANY's export on all 438 modules of both test suites SANY
  accepts.
- `-tui` (ROADMAP U1): a terminal view of the search in place of its
  progress lines: the time running, the counts and their pace a minute,
  states found and the queue level by level, memory and swap, the disk
  the run takes and the space left on its filesystem, kripke's CPU use
  against the cores and the machine's load (read through sysinfo, so on
  macOS and Windows too; no load average on Windows), and an estimate of
  the time left, fitted to the latest levels and shown as
  an estimate. `q` twice stops the search at the next batch, and so does
  SIGTERM, SIGINT or SIGHUP, the view then closing at once (a second
  signal gives the terminal back and exits with status 1). When the
  search ends the view shows the result (the verdict, the length of any
  counterexample, the counts) until a key closes it, and the same summary
  is printed; the run's whole output, the plain run's line for line, goes
  to `kripke.out` in the run's directory as the run goes, so a run killed
  midway keeps it up to then (appended to on `-recover`). The terminal's
  own colors mark the result (green, red, yellow), the search's state,
  levels still growing, and memory, disk or load running short;
  `NO_COLOR` set to anything turns them off. Without a terminal `-tui`
  prints TLC's messages as usual. Built with
  the `tui` cargo feature (ratatui, MIT), on by default;
  `--no-default-features` leaves it out.
- Liveness (ROADMAP L1): a `PROPERTY` of `[]<>P`, `<>[]P`, `<>P` and
  `[]P`, `P` a state or action predicate (`<<A>>_v` among them), and
  conjunctions, disjunctions, `IF` and quantifiers over them, checked
  under the specification's `WF` and `SF`, as TLC checks them: the
  behavior graph recorded by the search, its strongly connected
  components after it. A violation exits with 13 and prints TLC's
  counterexample, a lasso ending in `Back to state n: <action>` or
  `Stuttering`; kripke's is the one nearest an initial state, so it may
  be shorter than TLC's. With `SYMMETRY`, TLC's warning is printed. From bulkhead: `L1_Crashes`, `L1_Links` and spike S16's
  `Crashes` and `Links` give TLC's results.
- Built-in operators passed as operator arguments
  (`ReduceSet(\intersect, S, base)`): the set operators, equality,
  membership and the boolean operators. From tlaplus/Examples:
  `MCKVsnap` passes, as in the manifest.
- Set filters as TLC's `SetPredValue`: membership in a filter,
  `e \in {x \in S : P}`, is tested for the one element (`e \in S`, then
  `P` of `e`), the filter seen through definitions, their arguments and
  `LET`s, a tuple pattern's included (`<<s, t>> \in TC1(R)`), except a
  definition computed once (`SortedSeqs`), whose kept value is tested;
  and a filter over a set that cannot be listed (`{n \in Nat : n > 0}`)
  is a value, tested without being listed, inside a function set too
  (`[Jug -> {n \in Nat : n > 0}]`). From tlaplus/Examples: `MCQuicksort`'s
  `Inv` no longer makes `SUBSET SUBSET (1..4)` in every state, and
  `MCDieHarder` gives the manifest's result, TLC's counterexample and
  counts.
- A recursive function of several variables (`CR[n \in Nat, v \in S]`)
  is applied without being made, as one of one variable was, and so is a
  definition `Double == [n \in Nat |-> 2 * n]` whose domain cannot be
  listed (TLC's `FcnLambdaValue`). From
  tlaplus/Examples: `TransitiveClosure`'s assumptions hold (6.5 s, TLC
  5 s).
- Bags: its operators are evaluated by their definitions in `Bags.tla`,
  which TLC's Java versions follow. From tlaplus/Examples: `EWD998PCal`
  gives the manifest's 321,370 distinct states.
- `TLCGet("level")` as TLC has it: 0 in the initial predicate, the depth
  of the state expanded in the next-state action and action constraints,
  of the state checked in invariants and constraints; and `TLCSet(i, v)`
  and `TLCGet(i)`, whose registers are per worker, as in TLC. A
  definition reaching `TLCGet`, `TLCSet`, `RandomElement` or `JavaTime`
  is not computed once although it has constant level. Other `TLCGet`
  keys (`"config"`, `"stats"`, ...) are refused, naming the key.
- Liveness with a tableau (ROADMAP L2): `~>`, and `[]` and `<>` over
  temporal formulas (`[](P => []Q)`), checked as TLC checks them, with
  the product of the behavior graph and the tableau of what is left of
  each case. A violation settled by a finite behavior whatever follows it
  is reported during the search, as TLC reports it: a finite
  counterexample, exit 12, with TLC's counts. An action predicate
  anywhere but `[]<>A` and `<>[]A` is refused with TLC's message
  (`Temporal formulas containing actions must be of forms <>[]A or
  []<>A.`), a lone `[]A` among them. A counterexample's path is the
  shortest in states.
- CommunityModules' graph operators that TLC implements in Java, bound as
  TLC binds them, by module and operator name: `Graphs`' and
  `UndirectedGraphs`' `AreConnectedIn` and `SimplePath`, and
  `UndirectedGraphs`' `ConnectedComponents`, whose definitions cannot be
  evaluated (`\E p \in Path(G)` over `Seq`). From tlaplus/Examples:
  `MCEWD687a` (TLC's counts with the CommunityModules jar),
  `YoYoAllGraphs` and `MCYoYoNoPruning` give the manifest's results.
- Strong fairness is checked as a Streett condition on each component
  (an `SF` kept by a step of its action, or by its action staying
  disabled; a component cut to the steps that keep it disabled
  otherwise, and split again), not doubled into the cases. From
  tlaplus/Examples: `ElevatorLivenessLarge` (50,653 states, 10 `SF`s)
  passes in 6.6 s, `ElevatorLivenessMedium` in 1.5 s.
- Checkpoints of runs with liveness properties: the behavior graph and
  TLC's early check are kept in the checkpoint (`graph-N.bin`), and
  `-recover` goes on with them, giving the uninterrupted run's result.
- Liveness in less memory: the behavior graph keeps each distinct set
  of conditions' values once, its steps an index into them, and TLC's
  early check is kept only for a tableau that can settle a case (one with
  an accepting node: not `~(P ~> Q)`'s). Bulkhead's spike S12 (2,010,268
  states, three `~>` properties) takes 260 s and 2.5 GB at 6 workers,
  from 541 s and 11.3 GB (2026-11-25, the 16-core machine, shared).
- Liveness at scale: cases that share a tableau and their initial and
  always conditions share a product and its components, each case
  looking only within them (TLC's grouping), one tableau is built for
  each formula and one early check kept for each group; a property may
  have up to 65,536 cases (strong fairness doubles them). From
  tlaplus/Examples: `ElevatorLivenessMedium` (10 `SF`s, 6 branches)
  takes 7 s and 113 MB, from 31 s and 1.5 GB.
- TLC's lines before the search, in TLC's order: its warning of liveness
  properties under a specification without fairness, `Implied-temporal
  checking--satisfiability problem has N branches.` (N the distinct
  tableau formulas of the cases, as TLC counts), then the assumptions,
  then `Computing initial states...`, which a false assumption no longer
  precedes. Initial states with duplicates (under `SYMMETRY` or `VIEW`)
  are counted as TLC counts them (`2 states generated, with 1 of them
  distinct`).
- TLC's lines around the liveness check: its last progress line and
  `Checking temporal properties for the complete state space ...`
  when the search ends, `Finished checking temporal properties in ...`
  after the verdict or the counterexample. `-tui` shows the check as a
  phase of its own, `checking liveness`.
- `ENABLED` of an instance's action that assigns a variable the
  `INSTANCE` substitutes with an expression (`terminationDetected' =
  TRUE` under `terminationDetected <- ...`), as TLC: the assignment, and
  `UNCHANGED` of such a variable, are to the substituted variable itself,
  not evaluated through what it stands for. And a theorem's or
  assumption's statement as an expression (`QuorumNonEmpty!:`, SANY's
  `$Nop`). From tlaplus/Examples: `EWD840`, `EWD998ChanID`,
  `MCParReach`, `MCVoting` and `MCPaxos` give TLC's results.
- A property reached through an instance (`Refines == A!Spec`, a
  refinement) is divided as TLC divides it, under the instance's
  substitutions: its initial predicate, invariants and `[][Next]_v`
  checked as implied inits, invariants and actions, a part named by its
  location in the instantiated module; only the rest is liveness. From
  tlaplus/Examples: 17 refinement models refused before give the
  manifest's result.
- A property's parts divided as TLC divides them: its state predicates
  are checked of the initial states (`Property P is violated by the
  initial state`, exit 13), its conjuncts `[]P` as invariants and its
  conjuncts `[][A]_v` as action properties, a conjunct named by its
  location, as in TLC; only the rest is liveness. `PROPERTY Spec`, the
  specification itself, now passes as in TLC.
- Named assumptions applied as operators (`ASSUME A == e` used as `A`
  or `P(s)!A`), as named theorems are. From tlaplus/Examples:
  `TLCSailfish1` gives the manifest's 109,604 distinct states.
- `ENABLED` (ROADMAP E2): `ENABLED A` holds in a state when `A` has a
  successor from it, found by walking `A` as the next-state action is,
  with a next state of its own, stopping at the first; primed variables
  `A` leaves without a value do not matter, as in TLC. From
  tlaplus/Examples: `ElevatorSafetySmall` gives the manifest's 4,122
  distinct states.
- Named theorems and lemmas applied as operators (`LEMMA L == e` used as
  `L`, or as `P(s)!L` through a parameterized instance, whose parameters
  it takes), and theorem statements under an instance's substitutions
  (SANY's `APSubstInNode`). A `SPECIFICATION` reached through an
  instance (`INSTANCE Majority` bringing in `Spec`) is split under its
  substitutions, and so are its actions. From tlaplus/Examples:
  `MCMajority` gives the manifest's 2,733 distinct states, and
  `MCReachabilityTestAllGraphs` checks its lemmas.
- `VIEW` (ROADMAP E2): a state's fingerprint is that of the view's
  value, as TLC's, so states with one view are one state (refused with
  `SYMMETRY` for now). From tlaplus/Examples: `MCNanoSmall` and
  `MCNanoMedium` give the manifests' 3,003 and 530,587 distinct states.
- `ALIAS` (ROADMAP E2): a counterexample's states are shown as the alias
  record shows them, a field a line, primed variables reading the next
  state of the trace (the last state's own), as TLC prints them.
- Configuration entries scoped to a module, `c = [M] v` and
  `c <- [M] d` (ROADMAP E2): `c` as module `M` sees it, its own copy of a
  module it instantiates locally say, is given the value or replaced by
  the root module's `d`, as in TLC. From tlaplus/Examples:
  `MCLeastCircularSubstringSmall` gives the manifest's 8,554 distinct
  states.
- `INSTANCE ... WITH` (ROADMAP E2): an instance's definitions are
  evaluated, and walked for successors, with its substitutions, explicit
  and by name, holding wherever its definitions reach the substituted
  constants and variables, as TLC binds them in its context; `x' = e`
  inside an instance assigns the variable `x` stands for. Constant-level
  definitions of an instantiated module are not computed once. Only the
  root module's assumptions and those of the modules it extends are
  checked, as in TLC, not an instantiated module's. `UNION` of a set
  holding an infinite set is kept as a description, as TLC's
  `UnionValue`.
- `KRIPKE_TLA_LIBRARY` names directories where SANY looks for modules
  after the specification's own, as TLC's `TLA-Library` (the TLAPS
  library, CommunityModules' `.tla` files): `MCBakery` from
  tlaplus/Examples, which extends `TLAPS`, gives the manifest's 655,200
  distinct states. A specification SANY rejects is reported with SANY's
  own message (`Cannot find source file for module TLAPS`) rather than
  the XML exporter's.
- `kripke-oracle` reads the tlaplus/Examples corpus (ROADMAP X1):
  `corpus/examples.toml` with `format = "tlaplus-examples"` takes its
  models from each specification's `manifest.json` (the 191
  exhaustive-search models), each with the result and counts TLC
  recorded there, and `compare --reference manifest` compares kripke
  with those: the kind of result, distinct states and depth.
- The workspace: crates `kripke` (the command), `kripke-ir`, `kripke-sany`,
  `kripke-cfg`, `kripke-value`, `kripke-eval`, `kripke-check` and
  `kripke-oracle`, each documented with its job and empty until its
  ROADMAP item; `scripts/check.sh`, `scripts/check-secrets.sh`, CI, and the
  design, roadmap, references and baseline documents.
- `kripke` reads TLC's command line (`-config`, `-workers N|auto`,
  `-deadlock`, `-checkpoint`, `-metadir`, `-recover`, `-simulate [num=N]`,
  `-depth`, `-fp`, `-seed`, `-noGenerateSpecTE`, `-help`, `-version`),
  refuses options it does not know (exit 2), and does not check anything
  yet (exit 255).
- `kripke-cfg` reads TLC configuration files (ROADMAP C1): every keyword
  of TLC's `ModelConfig`, singular and plural, with TLA+ comments;
  constants as values (integers, strings, booleans, model values, sets),
  operator definitions `F(a, b) = v`, replacements `c <- d`, module-scoped
  `[M]` forms and instance paths `I!c`. Errors give line and column; a
  single-name entry given twice, an escape in a string, a negative or
  out-of-range integer and a stray symbol are refused. All 129
  configuration files of the bulkhead corpus parse.
- `kripke-oracle`, the oracle harness (ROADMAP O1): corpus manifests in
  TOML (`corpus/bulkhead.toml` names the 129 bulkhead models with the
  options bulkhead's docs run them with), TLC and kripke as oracles, a
  reader for TLC's output (verdicts, counts, depth, counterexample length,
  collision estimates, falling back to TLC's exit statuses), records cached
  under `~/.cache/kripke/oracle` keyed by the oracle's build, options,
  workers and input files, time limits (a timeout is recorded and reused
  only for no longer a limit), `nice`, and a comparison that treats counts
  and depth after an early stop with several workers, and generated
  states, as notes. `kripke-oracle models | run | compare`; `compare`
  exits 1 on a difference.
- `kripke-ir`, the semantic tree (ROADMAP F1): a `Spec`'s tables of
  modules, definitions, declarations and parameters by typed ids;
  expressions as applications of SANY's built-in operators, definitions,
  declarations or parameters, with bound variables, `LET`, labels, `@`
  and instance substitutions; levels and TLC-style locations; the
  standard module a definition belongs to; and `Spec::show`, which prints
  expressions and definitions back as TLA+.
- `kripke-sany` reads SANY's XML export (ROADMAP F1): `Sany` runs
  `tla2sany.xml.XMLExporter`, `from_xml` converts it, with errors naming
  the XML line. All seven bulkhead specifications convert and print.
  Variables keep SANY's order, which is the order TLC prints a state in.
  `tests/specs/` holds the first test models (`Counter`, `Shapes`) and
  `scripts/sany-fixtures.sh` writes their exports for the tests.
- `kripke-value`, TLA+ values (ROADMAP V1): booleans, 32-bit integers,
  strings and model values (typed ones included) as interned symbols,
  sets, intervals, tuples, records, functions, and lazy sets (`SUBSET S`,
  `[S -> T]`, `[f : S]`, `S \X T`, `Nat`, `Int`, `STRING`). TLC's order
  and equality: strings and model values by intern order, sets by size
  then elements, functions by domain then values, and an error for the
  comparisons TLC refuses (`1 = "a"`). Normalizing constructors (a
  function on `1..n` is a tuple, one on strings a record), set
  membership without enumeration where the description allows, a
  canonical encoding for fingerprints that does not depend on intern
  order, and TLC's printed form (`(A :> 1 @@ B :> 1)`). Property tests
  check that the order is consistent and that two values encode alike
  exactly when they are equal.
- `kripke-value` gets `Seq(S)`, the infinite set of sequences over `S`.
- `kripke-eval`, the evaluator (ROADMAP E1): binds a specification's
  constants and overrides from its configuration (`c = v`, `c <- d`,
  overriding definitions), finds Init, Next and fairness in its
  `SPECIFICATION`, and enumerates initial states and successors as TLC
  does: every user definition walked (guards' disjuncts and `\E`s branch,
  as in TLC), `x' = e` and `x' \in S` assigning or testing, `UNCHANGED`,
  `[A]_v`, `<<A>>_v`, `IF`, `CASE`, `=>`, `\A` over actions. Expressions:
  sets and their operators, functions, records, tuples, `EXCEPT` with `@`,
  `CHOOSE`, quantifiers, `LET`, recursive functions applied lazily, and
  the Naturals, Integers, Sequences, FiniteSets and TLC operators the
  bulkhead models use. On three `tests/specs` models and 31 bulkhead
  configurations it gives TLC's verdict, distinct and generated states
  and depth. `tests/specs/Walk` checks the two ways it first differed.
- Applying a function on model values or tuples, and `EXCEPT` on one, no
  longer copy its pairs: 19 to 25% less search time on the largest
  bulkhead models measured (BASELINE.md), counts unchanged.
- `kripke` checks specifications (ROADMAP K1): breadth-first search with
  one worker in TLC's order, invariants, `[][A]_v` properties,
  `CONSTRAINT`, `ACTION_CONSTRAINT`, deadlock (`-deadlock`,
  `CHECK_DEADLOCK`), `SYMMETRY` and `ASSUME`; 128-bit fingerprints (XXH3,
  `-fp` as seed); counterexamples rebuilt from a log of fingerprints and
  parents, each step labeled with its action as TLC labels it; TLC's
  messages, progress lines and exit statuses (0, 10, 11, 12, 75, 150, 151,
  255). `-result FILE` writes the result as JSON; `-xml FILE` reads a SANY
  export. It refuses liveness properties, `VIEW`, `ALIAS`,
  `POSTCONDITION`, `-recover` and `-simulate`, and warns that
  `-checkpoint` writes nothing and `-workers N` runs one worker. Against
  TLC through `kripke-oracle compare`: 30 bulkhead configurations give
  TLC's verdict, distinct states and depth.
- `kripke-eval` splits the next-state relation into TLC's actions
  (`Model::split`), with TLC's labels and locations.
- `kripke-value` renames model values (`permute`), for symmetry.
- `tests/specs` gains `Symmetric` (with and without `SYMMETRY`) and
  Counter's `Small` invariant (`CounterSmall.cfg`, a counterexample).
- Strings, model values and record fields compare in TLC's order
  (ROADMAP V2): `kripke_sany::tlc_string_order` lexes the `.tla` files to
  the list of texts TLC interns before checking (configuration values,
  startup strings, every module's tokens in SANY's parse order, string
  contents in its analysis order), and `Model::new_ordered` interns it
  first; `kripke` does so from the spec's directory. Adapted from tla-rs
  (MIT, docs/REFERENCES.md); TLC's standard modules are embedded from
  `tla2tools.jar` (`scripts/standard-modules.sh`), licenses in
  `LICENSES/`. `CHOOSE` over strings now picks TLC's element
  (`tests/specs/Strings`), and spike S12's six configurations that
  differed now give TLC's counts: 36 bulkhead configurations match TLC.
- `-workers N` and `-workers auto` check with that many workers (ROADMAP
  K2): each level is taken in batches whose successors, constraints,
  fingerprints and properties are computed in parallel, then decided in
  TLC's order, then checked against the invariants in parallel; the
  verdict, counts, depth and counterexample are one worker's for any
  number of workers (and so on the 36 bulkhead configurations that match
  TLC at 12 workers too). `DrF_Vac_Leased`: 94.6 s on one worker, 20.5 s
  on 12. The binary uses mimalloc as its allocator.
- Checkpoints and `-recover` (ROADMAP K4): every `-checkpoint` minutes
  (30 by default, 0 for none) at a batch boundary, into `-metadir` or
  TLC's `states/<yy-MM-dd-HH-mm-ss>`, with TLC's messages. `-recover DIR`
  resumes with the uninterrupted run's verdict, counts and
  counterexample, at any number of workers, and refuses a checkpoint
  whose specification, configuration, options, format or kripke version
  differ. `DrF_Vac_Leased` killed after a checkpoint at 60 s and
  recovered at 12 workers gave the uninterrupted run's output.
- `-fpmem F` (TLC's option): the share of physical memory, in (0, 1),
  for the set of seen states (0.25 by default).

### Changed

- `scripts/specs-tlc.sh` compares the models that differ from TLC with
  `corpus/specs-tlc.txt`, the differences from TLC's newest build with a
  known cause: with 2026.11.28, 74 of 76 are the same, and two differ by
  how that build prints the subsets of `kSubset`. `kripke-oracle` takes a
  temporal violation without a name (kripke's, and TLC 2026.02.28's) for
  one TLC's newest build names.
- `scripts/pgo.sh` trains on fourteen models of tlaplus/Examples and
  needs nothing else: no other project's checkout, no TLC jar. The build
  is within half a percent of the one trained on both, and 15 to 16%
  faster than a plain release build (BASELINE.md, 2026-11-28, the machine
  idle).
- README's measurements are of tlaplus/Examples' models (`MCBoulanger`,
  `ElevatorSafetyMedium`, `MultiPaxos_MC`, `EWD998`), which anyone can run
  again, where they were of another project's; that project keeps one
  link in README and one in DESIGN.md, and BASELINE.md says of its rows
  whose models they are.
- The tests and the corpus manifest that read a checkout of another
  project's models are gone (`KRIPKE_CORPUS_BULKHEAD`,
  `corpus/bulkhead.toml`, three `tests/bulkhead.rs`): kripke's tests need
  only this repository and, where they say so, tlaplus/Examples.
  `KRIPKE_CORPUS_OTHER` names further directories of specifications, as
  `PATH` does, for the tests that read every module or configuration under
  a directory; `tests/specs/ActionForms` runs what only those models ran
  (`P => A` as an action, an action as an argument, `UNCHANGED` of an
  assigned variable), with TLC's counts.
- A configuration that names no definition is refused in TLC's words for
  the entry (`The invariant Nope specified in the configuration file is
  not defined in the specification.`, and so for the initial predicate,
  the next state action, a property, a constraint, an action constraint,
  the symmetry function, the view function and a `SPECIFICATION`'s name),
  where kripke said `line 2: no definition Nope`. The error of a
  configuration that does not parse names the file; its status stays 151,
  TLC 2026.11.28's (2026.02.28 gave 255). Each message compared with TLC
  2026.02.28.
- An expression may nest 1,024 deep, where 128 was the limit: a chain of
  300 `ELSE IF`, which TLC reads, was refused. TLC 2026.02.28 overflows its
  own stack at 1,000. The limits are the command's, for its 64 MB threads
  (`kripke_syntax::Limits`, `parse_with`); a debug build keeps 128.
- `-recover` goes on from a checkpoint another version of kripke wrote,
  where it refused any version but its own: the checkpoint's format
  number decides whether it is read, and a second number in the manifest,
  the revision of what a run finds, raised by a change that may give a
  run other counts, order or fingerprints, decides whether it is
  continued. Each refusal names the version that wrote the checkpoint. A
  checkpoint written before this has no revision and is refused.
  DESIGN.md's "What a release keeps" says what else stays the same from
  one release to the next.
- An action's `\E r \in SUBSET S` (of more than 2^6 subsets) whose
  leading conjuncts are `r \subseteq E`, `E` not naming `r` and pure, goes
  through the subsets of the elements of `S` in `E` only, in TLC's order, `E`
  evaluated once, and with leading conjuncts `L \subseteq r` as well, the
  elements of `L` in every subset: tlaplus/Examples' `bosco` takes 52.0 s
  on 8 workers where it took 103.1 (TLC 107.4), the same counts.
- The behavior graph a search with liveness properties keeps takes 20
  bytes a step where it took 24, a step's target's own state conditions
  kept apart and only under `SYMMETRY` or `VIEW`: tlaplus/Examples'
  `EWD998` with `N = 3` peaks at 717 MB where it took about 760, the same
  time; checkpoints are written as before.
- The liveness check at the end of a search takes about half the memory
  it took: the search's behavior graph is freed a state at a time as the
  check's arrays are made (made at their size, a step's target 4 bytes),
  the map from fingerprints to places freed once used, and the search for
  a lasso keeps only components with a step inside, counts a strong pair's
  steps without listing them, and keeps one vector of successors for
  Tarjan's search rather than one a node. tlaplus/Examples' `EWD998` with
  `N = 3` peaks at 751 MB where it took 1.39 GB (TLC needs between 300 and
  600 MB of heap; 6 GB by default), bulkhead's S12 `Liveness` at 943 MB
  where it took 1.32 GB, its check 109 s where it took 116.
- In an action's loop over a variable's next values (`x' \in S`), a
  definition without parameters or effects that reads only the state and
  the next values given before the loop is evaluated once for it, not for
  each value: tlaplus/Examples' `MCInnerSerial` takes 4.2 s at one worker
  where it took about 17 minutes (TLC about 10), the same counts.
- Within a quantifier, filter or `CHOOSE` over a large `SUBSET`, a
  definition without parameters, effects or substitutions is evaluated once
  for the state rather than at each subset, its value kept beside the
  subsets' scratch arena: tlaplus/Examples' `MCInnerSerial` with
  `Val = {v1}` takes 194.6 s where it took 257.9 (side by side), the same
  counts.
- The liveness check keeps a strongly connected component's own steps in
  arrays (a step's target and a 4-byte index of its conditions) rather than
  a vector of 24-byte steps for each node and a hash map of its nodes:
  tlaplus/Examples' `EWD998` with `N = 3` peaks at 1.39 GB of heap where it
  took 1.51 (heaptrack), and takes 32.5 to 37.3 s where it took 43.8 to
  44.9, the same counts.
- A union of two listed sets is merged instead of sorted again, and an
  intersection or difference keeps its left set's order: bosco
  (tlaplus/Examples) is expanded about 1.2 times as fast at 1 worker.
- The liveness check at the end of a search keeps the behavior graph's
  steps in arrays (a step's target place and two table indices, 16 bytes,
  and 12 bytes a state) rather than a vector of 40-byte steps for each
  state, and the search for its components keeps a product node's
  predecessor and component in 8 bytes each where an `Option` took 16:
  tlaplus/Examples' `EWD998` with `N = 3` peaks at 1.42 GB where it took
  1.86 GB, the same counts.
- `CHOOSE` over `SUBSET S`, or a filter of one, of more than 64 subsets goes
  through the subsets one at a time in a scratch arena, only the subset
  chosen kept, as quantifiers over them do.
- An operator's argument, and a function applied through a parameter, no
  longer look for a function over a set that cannot be listed before
  evaluating: such a function is a value since `FcnLambdaValue`, so the
  special paths, which evaluated a listable domain twice, are gone.
  tlaplus/Examples' `TLCSailfish2` at one worker generates about 5% more
  states a minute (415,000 to 419,000 against 396,000 to 398,000).
- A variable whose table grows with the states found (half or more of
  65,536 lookups adding a value) keeps its new values in the queue's rows,
  with their fingerprint hashes, rather than in its table for the rest of
  the run, as a specification of one variable already did; the rows leave
  memory with the queue (on disk past `-queuemem`) and are freed once
  expanded. tlaplus/Examples' `TLCSailfish2` at one worker held 289 MB where
  it held 790 MB at the same point (190,000 distinct states), at the same
  pace. Never under `SYMMETRY`. Checkpoints are of format 6 (a row's entry
  for a variable is its index plus one, or 0 and the value).
- An action's `\E x \in SUBSET S` of more than 64 subsets is walked a
  subset at a time, each subset's frames taken off after it, where an
  environment was made for every subset before the first was walked.
- A quantifier over `SUBSET S` or a filter of one, and a filter
  `{T \in SUBSET S : P}`, of more than 64 subsets, go through the subsets one
  at a time, each tested in a scratch arena emptied after it, where every
  subset and all that testing it made stayed until the state was expanded:
  tlaplus/Examples' `MCInnerSerial` at one worker in 62.5 MB where it took
  6.77 GB (TLC 1.48 GB), the same counts.
- The set of seen states writes a run to disk about seven times as fast
  (100 million keys in 3.3 s against 22.5 s; BASELINE.md, "Fingerprint runs
  written faster"): its Bloom filter keeps a key's bits in one cache line,
  and the table's chunks are sorted and the blocks coded on the workers'
  threads. A lookup no longer takes a lock every worker shared once the
  table is in use (20 million lookups of new states on 16 threads in 0.5 s
  against 3.0 s). A checkpoint whose runs an earlier build wrote rebuilds
  the set from the log on `-recover`, saying so.
- The set of seen states merges its runs on disk as they add up: four of
  one size become one, so a lookup asks few Bloom filters however many
  times the table was written (two or three runs a size, where there was
  one a write). A run merged away that the last checkpoint names stays
  until the next checkpoint, so `-recover` from either reopens its runs.
- The set of seen states moves into its table a part at a time, the table
  made as the parts go, so its memory at the move is the larger of the two
  forms rather than their sum (BASELINE.md, "Fingerprint runs written
  faster").
- The queue of states to expand goes to disk past a budget (ROADMAP K3b):
  each level keeps `-queuemem` megabytes of its states in memory (1,024 by
  default) and writes the rest, a block of a batch's states at a time, to
  `queue-N.bin` in the run's directory, read back as their turn comes and
  removed with the level; a block expanded is freed at once rather than at
  its level's end. A checkpoint holds the blocks on disk too, and
  `-recover` goes on from it. The 3 × 3 × 3 cube scrambled with seven turns
  (96 million states on the queue) takes 8.4 GB where it took 23.7, in
  84.8 s against 87.9 (BASELINE.md, "The queue on disk").
- The queue's blocks on disk are compressed with zstd (level 1): 5.9 bytes
  a waiting state where they took 48.8 on `DrF_Vac_Leased`; the cube's rows,
  six indices into tables of 1.7 million values, shrink by a quarter
  (BASELINE.md, "The queue's blocks compressed"). The `zstd` crate, which
  builds libzstd, is a new dependency.
- Under `SYMMETRY`, the hashes of a value's images under the permutations
  are kept by the value's own hash (256 MB of them at most): a successor's
  changed variable was permuted and encoded once a permutation whether or
  not its value had been met before. `MultiPaxos_MC` at 16 workers takes
  306.7 s where it took 1,044 s (TLC 456 s; BASELINE.md, "Images kept
  under symmetry").
- Constant subexpressions are evaluated once, as TLC evaluates them: a set
  written out in an invariant or a guard (`pc[i] \in {"e2", "e3"}`), a set
  of functions (`[Procs -> Nat]`), a range or sum of constants, which were
  built, and a set sorted, at every evaluation. Kept are expressions of
  literals, declared constants, constant definitions and the operators of
  values, naming no variable and no bound variable but their own; not what
  prints or reads the run's state, nor a function written over its domain.
  With the invariants checked once, `MCBoulanger` at one worker takes
  365.8 s where it took 615.7 s (TLC 320.5 s; BASELINE.md, "MCBoulanger,
  profiled").
- A new state's invariants are checked once, as TLC checks them, where
  every occurrence of it among a batch's successors was checked: a worker
  claims a successor's fingerprint before checking it, and the first
  occurrence in TLC's order takes the claimer's result. On `MCBoulanger`,
  whose states are each generated eight times, one worker generates 16.8
  million states in two minutes where it generated 11.6 million
  (BASELINE.md, "MCBoulanger, profiled").
- A specification of one variable no longer keeps every state it finds:
  its waiting states hold the variable's value itself rather than an index
  into a table that held each state whole for the rest of the run.
  `HanoiSeq` with 16 disks (43 million states) takes 1.56 GB and 83.8 s
  where it took 25 GB and 123 s (BASELINE.md, "One variable"). Checkpoint
  format 5.
- `-recover` reads a checkpoint's states a piece at a time and puts those
  past `-queuemem` back in the queue's files, where it read the states file
  whole: recovering the cube's run at 65 million waiting states peaks at
  7.9 GB where it took 10.1. The states file is in a new format
  (checkpoint format 4): a checkpoint an earlier build wrote is refused,
  saying so.
- The queue's tables give a value's index without a lock, and the threads
  no longer keep caches of the indices they have looked up: on a model
  whose variables keep taking new values (the cube's faces, 10 million
  values), each of 17 threads held every value it had met, most of that
  run's memory.
- An action applied to an argument that is not a constant (`\E s \in S :
  Step(s, x)`) is one action, as TLC takes it, named after its operator at
  the application's place (`<Step line 16, col 27 to line 16, col 36 of
  module M>`), where kripke split its body into actions labeled with the
  arguments (`<Step(1,x) line 13, ...>`).
- The behavior graph of a run with liveness properties keeps each step in
  24 bytes rather than 48: on `EWD998`, 270 bytes a state found rather than
  576 (BASELINE.md, "The behavior graph's steps").
- An evaluation error of the liveness check is reported as TLC reports it:
  a standard module's error (`Head`, `\div`) as TLC's report of its Java
  exception (`The exception was a tlc2.tool.EvalException`) with no behavior
  and no counts, an error of TLC's evaluator past the initial states as its
  report of a Java exception with the behavior, both with TLC's status 255,
  where kripke printed the message and the behavior and exited with 75.
- An evaluation error exits with TLC's status for where it happened: 76
  (TLC's `FAILURE_SAFETY_EVAL`) for an invariant past the initial states, a
  false `Assert` in one too, and 255 for an action property (a false
  `Assert` there keeps its 14), where kripke exited with 75; `exit_status`
  in `kripke-check` takes the outcome. A temporal formula met where a value
  is wanted (`[]`, `<>`, `~>`, `-+->`, `WF`, `SF`, `\EE`, `\AA` in a
  constraint or an invariant) is TLC's error (`TLC encountered a temporal
  formula ([]A) when evaluating a predicate or action.`), where kripke
  refused it as unsupported.
- Errors of TLC's own evaluator (a function applied outside its domain,
  `CHOOSE` with no element, an `IF` whose condition is no boolean, `CASE`
  with no true guard, `DOMAIN`, `EXCEPT` or application of a non-function, a
  missing field, a point not given) are reported where they happen as TLC
  reports them: in the next-state action and a successor's constraints as
  TLC's report of a Java exception (`TLC threw an unexpected exception.`);
  at an initial state's invariant or constraint followed by `While working
  on the initial state:` and the state; with the place on the message's last
  line where TLC's message ends in it, not in parentheses. A standard
  module's errors (`Head`, `\div`, `Len`, overflow, `Assert`) stay as they
  were, as in TLC. The behavior of an error in a constraint or action
  constraint ends at the successor, as TLC's does, where it ended at its
  parent; the depth after an initial state's constraint fails is TLC's 1.
- `kripke-check`'s refusals are typed: `CheckError::Config` holds a
  `ConfigError` (a name without a definition, a `SYMMETRY` set refused, a
  `-reach` goal) and `CheckError::Unsupported` an `Unsupported` (a section,
  no next-state action, a temporal property, `-reach` with `-recover` or
  `-simulate`), each shown as its text was. Workers that cannot be started
  and a simulation worker that panicked are errors of their own
  (`cannot start N workers: ...`, `internal: a simulation worker panicked`),
  no longer `not supported: ...`.
- The evaluator's refusals of the configuration are typed too:
  `EvalError::Config` holds a `BindError` (no such module, a replacement
  naming no definition, a name not in the specification, a constant given no
  value, a value that is no value, no `INIT`), which `ConfigError::Model`
  carries, each shown as its text was.
- `TLCSet` of a negative register, which kripke accepted, or of a name other
  than `"exit"`, which it refused as unsupported, is TLC's error (`The first
  argument of TLCSet should be a nonnegative integer, but instead it is:`).
- Evaluation errors are framed as TLC frames them: `Evaluating invariant Inv
  failed.` or `Evaluating action property P failed.` before the message, no
  behavior for an invariant that fails to evaluate at an initial state (that
  state counted as left on the queue), and no counts after an initial state
  that violates an invariant or property.
- A variable read before it has a value is reported in TLC's words (`In
  evaluation, the identifier y is either undefined or not an operator.`, its
  place on the next line; in the next-state action inside TLC's report of a
  Java exception, as TLC prints it).
- Semantic errors are reported as SANY reports them: every unknown name
  (`Unknown operator: `y'.`) and every operator given the wrong number of
  arguments (`The operator F requires 2 arguments.`, a check kripke did not
  make), and each undefined operator symbol with SANY's two errors (the
  symbol as written, then the expression it could not resolve), at SANY's
  places, in SANY's layout, then TLC's `Error: Parsing or
  semantic analysis failed.` (exit 150), where kripke stopped at the first
  unknown name.
- `-tui`'s levels are exact: the search reports the end of each level
  (`Event::LevelDone`), so each row of the levels table is a level, with
  the queue at its start, and levels quicker than a second share a row whose
  range is exact, where rows were the stretches between progress reports.
  The Resources box gives the run's memory, CPU and disk, then the
  machine's free memory and load on a line of their own (`machine`).
- Documentation, comments, `-help` and kripke's and `kripke-puzzle`'s own
  messages in US English (color, behavior, license); "test suites" where
  the documents said "corpora".
- Evaluation errors of integer overflow, `\div` and `%`, `Head`, `Tail`,
  `Len`, `Append`, `\o`, `SubSeq`, `Cardinality`, a function applied outside
  its domain and `CHOOSE` with no element are worded as TLC 2026.02.28 words
  them (probed), the offending value on a line of its own; kripke still
  adds where it happened. So are a non-function applied, `DOMAIN` and
  `EXCEPT` of one, a missing record field, an `IF` whose condition is no
  boolean (placed at the `IF`), `CASE` with no true guard, and `<`, `>`,
  `<=`, `>=` of a non-integer.
- Under `SYMMETRY` the queue's tables keep each value's hash under each
  permutation, so a state taken off the queue brings its images and its
  successors' fingerprints need not hash it again (`MultiPaxos_MC_small` at
  1 worker: 53 s where it took 79). The same fingerprints and counts;
  checkpoints are unchanged (values they bring back are hashed as before).
- `kripke-oracle compare` takes a difference in depth as a note when the
  checkers ran with several workers, even after a complete search: TLC's
  depth with several workers is not exact (bulkhead's `L1_Links`: 11 with
  one worker, 12 with twelve). Distinct states still must match.
- Under `SYMMETRY` a variable no permutation can change is hashed once,
  not once a permutation, and a successor takes the hashes of the
  variables it leaves unchanged from its parent's images, hashed once for
  all its successors. The fingerprints are the same, so counts and
  `reached_digest` are unchanged (14 of the 16 `examples` models with
  `SYMMETRY`, at 1 and 16 workers); `FastPaxos` at 1 worker took 185 s where it took 294.
- `kripke-puzzle --tui` without `--keep` keeps the run's directory under
  `~/.cache/kripke-puzzle/` and prints its path, where it was a scratch
  directory removed before the view's `Full output:` path could be read.
- `kripke-oracle` runs tlaplus/Examples' models from the corpus's root,
  the specification named by its whole path, as that repository's CI runs
  TLC, so that a file a specification reads by a relative path is found
  (`EWD998ChanTrace`'s log); bulkhead's run in their own directory as before.
- Times print in the machine's time zone, as TLC prints them (`Starting...`,
  progress, `Finished ... at`, the run directory's name), where they were
  UTC; `TZ` is honored. Through jiff (Unlicense OR MIT).
- A checkpoint writes its states file and behavior graph a megabyte at
  a time, their digests taken as they go, where each was first built
  whole in memory (the queue's size again at a large checkpoint); the
  files are the same bytes, so earlier checkpoints still recover.
  `kripke_check::Options::metadir` says what a run without a directory
  does with the set of seen states (keeps it in memory, past three
  quarters of its table in one overflow set).
- Refusals that were strings are types, their messages unchanged:
  `kripke_check::TemporalError` (a temporal property kripke does not
  check), `SymmetryError` (a `SYMMETRY` set), `kripke_syntax::OrderError`
  (TLC's string order not computed), and the standard modules' operators'
  errors inside `kripke-eval`.
- `-help` lists `-help` and `-version` with the other options, and says
  that `-xml FILE` reads SANY's export instead of kripke's own front end
  or SANY.
- `kripke-check`: errors of the run's directory are a type, `StoreError`
  (the system's error with its kind, so that a full disk is told from a
  damaged file; a file not as it was written; no checkpoint; a checkpoint
  of another run; the trace log's limit), where they were strings.
  `CheckError::Checkpoint`, `Verdict::Failed` and `Event::CheckpointFailed`
  carry it. The messages printed are the same.
- A run without the view that writes checkpoints takes SIGINT and SIGTERM
  as a stop (Unix): it ends at its next batch boundary with a checkpoint of
  there, the line saying where it is and exit status 255, where the signal
  killed it and `-recover` went back to the last checkpoint written. A
  second signal ends it at once. With `-checkpoint 0` the signal kills it,
  as before.
- A search stopped on purpose (`q` in the `-tui` view, or SIGINT, SIGTERM
  or SIGHUP there) writes a checkpoint at the stop when checkpoints are on,
  due or not, and says so: `Its checkpoint is in DIR: -recover DIR goes on
  from it.` It wrote one only if the `-checkpoint` interval happened to be
  due, so `-recover` repeated up to that interval's work. With
  `-checkpoint 0` a stop writes none.
- `-tui`: the Levels pane's chart draws the whole search however many
  levels it has: a column a level while they fit, and otherwise equal ranges
  of levels, the title saying how many a column holds (a search of 16,384
  narrow levels drew a solid block, the newest levels at one height). The
  title says which way the chart and the rows run. Once the search has ended
  the States pane shows the depth found, the Result pane's, not the last
  report's level.
- A run that ends other than by a stop removes from its directory what only
  `-recover` reads: `log.bin`, the fingerprint runs (`fp-N.bin`,
  `fp-N.idx`) and the checkpoint (`checkpoint.json`, `states-N.bin`,
  `graph-N.bin`), about 180 GB at 5.79 billion states. A stopped or killed
  run keeps them. `Outcome::spilled` gives what was written.
- `-tui` no longer shows an estimate of the time left: replayed on eight
  finished runs it was 27% to 96% short or up to 909% over. The states
  found per level, the pace and the queue show the progress and the work
  known to remain.
- An unknown name in a module read by kripke's own front end is reported
  with the place of the expression that uses it, as SANY reports it
  (`unknown name y (line 5, col 18 to line 5, col 18 of module Un)`).
  A syntax error names the token found as written (`found Next`), where
  it printed its internal form (`found Ident("Next")`).
- The queue's tables count their values themselves rather than by
  their keys. (Keying them by the fingerprint hash, 2% faster, was tried
  and taken back: `1..3` and `{1, 2, 3}` share it, and a state took the
  other form, which `ToString` shows.)
- A function definition `f[x \in S] == e` of constants over a set that
  can be listed is computed once, as TLC computes it, rather than its
  body evaluated at each application; a function of more than eight
  compound keys is searched by halves in its sorted domain.
- A function applied to an integer, string, boolean or model value
  compares it with the keys without the general comparison, and one over
  consecutive integers is indexed: about 3.5% faster on tlaplus/Examples'
  `ElevatorSafetyMedium` on one worker (2026-11-25, a shared machine).
- The fingerprint store's runs on disk are coded with Elias-Fano in
  blocks of 1,024 keys, a position sampled every 64 keys: 7.1 bytes a
  key against 9 on `PaxosCommit`'s runs, at the same speed. A checkpoint
  whose runs an earlier kripke wrote is recovered by rebuilding the set
  from the trace log, as for a damaged sidecar.
- `-simulate` chooses each step as TLC does: an action at random (the
  next by a random prime stride while one has no successor in the
  model), then one of its successors; every successor of each action
  tried is checked against the invariants and action properties and
  counted among the states checked, chosen or not, as in TLC. kripke
  chose among all successors and checked the chosen one only.
- A value longer than 80 characters is broken over several lines as TLC
  breaks it (`tlc2.pprint`): in the states of a trace, `ALIAS` and
  `Print`/`PrintT`; `Print(out, val)` prints both arguments, two spaces
  apart, as TLC, where kripke printed `out` alone.
- Liveness: with fairness of the next-state action itself
  (`WF_vars(Next)`), `<<Next>>_v` and `ENABLED <<Next>>_v` are read from
  the steps the search found instead of evaluating `Next` again on each
  step; tlaplus/Examples' `MCQuicksort` checks in 10 s, past 3 minutes
  before.
- Faster comparison of two tuples of one length, or of two records of
  the same fields, and set filters built without sorting their result:
  tlaplus/Examples' `MCInnerSerial` takes 173 s on 8 workers, from 255 s
  (2026-11-25, on a machine shared with other runs).
- The fingerprint store's move from whole fingerprints into its table
  empties the shards into a vector before making the table, so the two
  are not held at full size together (about 12 bytes a slot at the move
  rather than 16.5; not measured on a run that large).
- `SUBSET S`, `[S -> T]` and `S \X T` are made in TLC's order, and a set
  filter, `\cap` and `\` keep their operand's order, so none is sorted
  again; membership in a finite set is a binary search, as in TLC. On
  `MCInnerSerial` (SUBSET of pairs) comparisons of functions fall from 20%
  to 7% of a one-worker profile; 111 models of tlaplus/Examples print the
  same output as before.
- A checkpoint names the fingerprint store's runs on disk, and `-recover`
  reopens them (each written now with a sidecar, `fp-N.idx`, of its index
  and Bloom filter) and inserts only the log's later fingerprints, rather
  than rebuilding the whole set from the log (16 minutes at 2.69 billion
  states on the exit run); an older checkpoint, or runs that cannot be
  reopened as they were, are rebuilt from the log as before.
- `kripke` reads specifications with its own front end whatever the
  environment; `KRIPKE_SANY_JAR` naming `tla2tools.jar` asks for SANY
  (`KRIPKE_TLC_JAR`, which `kripke-oracle` and the scripts read, no
  longer does).
- `\cup`, `\cap`, `\` and `UNION` keep a description whenever an operand
  is one (`UNION {[D -> SUBSET R]}`, `S \cup [D -> R]`), as TLC's do, not
  only when it is infinite: a type invariant's membership test no longer
  lists and sorts the function sets each state. `MCDisruptor_MPMC` from
  tlaplus/Examples takes 1.3 s on 8 workers, with the manifest's 112,929
  distinct states, where it ran past 5 minutes.
- Phases 2 and 3 of a batch, which run in TLC's order on one thread, run
  beside phase 1 of the next batch on the workers (ROADMAP K2c): the set
  of seen states is read while written, its table's slots atomics.
  `DrF_Vac_Leased` takes 3.2 s on 16 workers instead of 3.6 and 3.9 s on
  12 instead of 4.5, with the same results; the main thread works beside
  the `-workers` threads.
- Values live in arenas (ROADMAP E5; DESIGN.md, "Values in arenas"):
  a value is `Copy`, its sets, tuples, records and functions references
  into an arena rather than reference-counted allocations. Each worker
  makes a state's values in its own arena, freed together when the state
  is done; the queue's tables keep their values in an arena of the
  search's, copied there only when new and sharing what they have in
  common with the parent's value; constants are in an arena of the
  model's, read by every thread in place. `DrF_Vac_Leased` takes 39.9 s
  on one worker instead of 54.2 and 3.6 s on 16 instead of 4.9;
  `DrR_Vac_Failback` peaks at 58 MB instead of 160. Same results. The
  evaluator's calls take the arena to make values in (`Scratch` is gone),
  and `bumpalo` and `bumpalo-herd` are new dependencies.
- Less of each batch runs on one thread: the set of seen states and the
  queue's maps hash fingerprints by folding them rather than with
  SipHash, and a successor waiting for phase 2 takes 64 bytes rather
  than 288. `DrF_Vac_Leased` takes 5.0 s on 16 workers instead of 5.45,
  6.1 s on 12 instead of 6.7 and 54.0 s on one instead of 55.8, with the
  same results.
- The set of seen states goes to disk once it outgrows memory (ROADMAP
  K3c): whole fingerprints in a `HashSet` while few, then a table sized
  by `-fpmem`, written when three quarters full to the run's directory
  as a sorted run (`fp-N.bin`) with a block index and a Bloom filter in
  memory. Successors are looked up there by the workers.
  `L2_Crashes_Fixed1` (288,754,513 states, TLC's count) takes 14 min
  36 s on 16 workers with `-fpmem 0.017`, 4.5 GB at peak, against 20.5
  GB with the whole set in memory (TLC: 31 min 29 s). The collision
  estimate counts the bits the set keeps: 128 until the table is used,
  59 to 95 after (85 at TLC's default share of 64 GB).
- The trace log goes to disk once it outgrows memory (ROADMAP K3d): up
  to 4 million entries are kept in memory, the rest appended to
  `log.bin` in the run's directory (`-metadir`, or TLC's
  `states/<timestamp>`, made then), 21 bytes an entry, and read back to
  build a counterexample. Recovery reads the log through once rather
  than holding it. Checkpoints are of format 3 (a format 2 checkpoint is
  refused). `DrF_Vac_Leased` peaks at 284 MB on one worker instead of
  294, with the same time. A run that cannot write the log stops with
  `Error:` and TLC's exit status 255; the JSON result names it `failed`,
  and a stopped run `stopped` rather than `evaluation_error`.
- Evaluation is faster (ROADMAP E3b), with the same results: on one
  worker `DrF_Vac_Leased` takes 56.1 s instead of 57.9 and
  `DrR_Vac_Failback` 4.13 s instead of 4.31; on 12 workers 6.7 s instead
  of 6.9 and 0.56 s instead of 0.60. Environments are frames on one
  vector each worker reuses, not an allocation a frame; an action's
  frames are read in place; evaluation errors are boxed, so each call's
  result is 24 bytes, not 64; the common built-in operators are evaluated
  apart from the rest; `EXCEPT`, short tuples and successor states are
  built in one allocation; `UNCHANGED` keeps its variables on a reused
  list.
- A state's successors' fingerprints take its variables' hashes from the
  queue's tables instead of encoding it again (ROADMAP E3b):
  `DrF_Vac_Leased` takes 57.8 s on one worker instead of 64.5, and 6.9 s
  on 12 instead of 7.5.
- The queue holds states as rows of indices into each variable's table
  of values (collapse compression, ROADMAP K3a): `DrF_Vac_Leased` peaks
  at 0.30 GB on one worker instead of 1.52, and takes 7.5 s on 12
  workers instead of 9.2. Checkpoints write the tables and rows (format
  2; a format 1 checkpoint is refused): 11.9 MB instead of 175 MB there,
  and a recovered run no longer grows past an uninterrupted one's memory.
- Several workers scale further (ROADMAP K2b): `DrF_Vac_Leased` takes
  9.2 s on 12 workers instead of 16.0 and 7.5 s on 16 instead of 14.2
  (63.6 s on one), with the same results at every worker count. Batches
  and finished levels are freed by the workers; each thread keeps its
  own copies of the constants; successors already seen are dropped, and
  invariants checked, by the worker that made them; a variable's
  function is read in place for `f[x]`; batches are of 16,384 states.
- Evaluation is faster (ROADMAP E3), with the same counts: on one worker
  `DrR_Vac_Failback` takes 4.5 s instead of 7.4 and `DrF_Vac_Leased` 69 s
  instead of 101 (BASELINE.md). Functions' pairs are read in place;
  string literals are resolved once; arguments passed by name and `LET`
  definitions without parameters keep their values where they cannot
  change, as TLC's `LazyValue`s; quantifier bindings are iterated, their
  domains evaluated once as TLC does; functions built from bindings are
  not sorted again; tuples and records are compared for equality element
  by element, as TLC does, so `<<m>> = <<1>>` with `m` an untyped model
  value is `FALSE` rather than an error.

### Fixed

- A temporal property that holds is no longer reported as violated when
  its negation asks for a finite behavior and a cycle both (`<>P => <>[]Q`,
  `<>P => []<>Q`): the check during the search reported the behavior that
  reaches `P`, as TLC 2026.02.28 does, whatever `Q` or the specification's
  fairness. kripke now reports during the search only a case with nothing
  else to meet, as TLC's later builds do (its issue 790), and decides the
  others at the end. A violation that is real under fairness
  (`[](P => []P)` with `WF`) is now a lasso with exit 13, where it was a
  finite behavior with exit 12. `tests/specs`' `LiveHolds`, `LiveStays`
  and `LiveStaysUnfair` give TLC 2026.11.28's results; TLC's test model
  `Github790` passes, and its `AgentRingMC` and `EWD840MC4` give its
  counts.
- A file whose name is not that of the module it holds is refused in
  SANY's words (`File name 'C' does not match the name 'Other' of the top
  level module it contains.`, status 150); kripke read it.
- A record's field named by a reserved word is read after a `.` (`r.NEW`,
  `[r EXCEPT !.THEN = 0]`), as SANY reads it (TLC's test model `test208`).
- An operator passed as an argument by its symbol is read when it is the
  prefix minus (`F(-.)`), a postfix operator (`F(^+)`, `F(')`) or a prefix
  operator that is a word (`F(SUBSET)`, `F(DOMAIN)`, `F(ENABLED)`), as the
  infix ones were (TLC's test model `test52`, which gives TLC's counts).
- `ENABLED` among the initial conjuncts of a specification (`Init /\
  ENABLED Next /\ [][Next]_v`) is evaluated of the initial state being
  made, once every variable has its value, where kripke ended with
  `ENABLED outside a complete state` (TLC's test model `EWD840.MC02`).
- A tab counts to the next multiple of eight columns, as in SANY, where
  kripke's reader counted one: a module indented with tabs, as the Toolbox
  writes its `MC.tla`, had its `/\` and `\/` lists ended by a continuation
  line and was refused (`expected an expression, found the end of an
  item`), and its places were not SANY's. Four of TLC's test models; the
  front end compared with SANY again on every module of the test suites.
- A definition that is a variable, on the left of an equation that gives
  the variable its value (`a == x'` then `a = x + 1`; `c == x` then `c' =
  2` or, in the initial predicate, `c = 0`), is followed to the variable,
  as TLC follows it; kripke reported the variable read before it had a
  value. TLC's test models `coverage.C` and `CoverageStatistics` give
  TLC's counts.
- A configuration that replaces a declared constant by a definition which
  reads a variable (`CONSTANT K <- Now`, `Now == x`) is refused in TLC's
  words (`The configuration file substitutes constant K with non-constant
  Now`, status 151); kripke took the variable's value in each state (TLC's
  test model `etest7`).
- A function over a set that cannot be listed whose bounds include a tuple
  pattern (`f[i \in Int, <<k, l>> \in Int \X Int] == ...`) is applied,
  where kripke ended with `internal: a function's bounds changed` (TLC's
  test model `test10`).
- `\exists` and `\forall` are read, as `\E` and `\A`, and so is the infix
  operator `!!`; the parser refused all three (TLC's test models `test7`
  and `test44`).
- A function whose bound is a tuple pattern of one name, `[<<y>> \in S |->
  e]`, is a function on `S`, whose elements are tuples of one, as in TLC;
  kripke made it one on their components, so that `f[2]` had a value and
  `f[<<2>>]` failed. With a pattern beside other bounds (`[<<a, b>> \in S,
  c \in T |-> e]`) an argument is the pair of the tuple and `c`, where
  kripke made the triple. Found on TLC's test model `etest15`; eight forms
  compared with TLC 2026.02.28.
- A `SPECIFICATION` with no initial predicate among its conjuncts (`Spec ==
  [][Next]_v`, or fairness alone) is TLC's error (`The configuration file
  did not specify the initial state predicate.`, status 151), where kripke
  found no states and reported `No error has been found`. One that is an
  operator applied to arguments (`IM(y)!Spec` of a parametrized instance),
  which fell in the same hole, is refused by name; TLC checks it. A
  specification without an action is TLC's `No next state actions defined
  to generate successor states from.` with its status 75. Found on TLC's
  test model `test61`.
- `ENABLED` of an instantiated module's action whose variables the
  instance gives one variable (`x <- z, y <- z`): each primed variable of
  the module is its own under `ENABLED`, as in TLC, so `x' = 0 /\ y' = 1`
  is enabled; kripke took both for `z'` and found it disabled, and so an
  invariant violated that TLC holds. That is for an `ENABLED` written
  inside the instance. An instance entered inside the `ENABLED` (`ENABLED
  Next`, `Next` using `I!Put`) has its variables followed to what stands
  for them, and so has an action that reaches the `ENABLED` as an
  operator's argument (`Can(d) == ENABLED d`), as in TLC. Each invariant
  of TLC's test models `test55` and `test57` is as TLC 2026.02.28 and
  2026.11.28 find it, and tlaplus/Examples' `EnvironmentController`, whose
  fairness enters two instances, gives TLC's counts.
- A configuration whose replacement names what it replaces (`Init <-
  MCInit` with `MCInit == Init /\ ...`, `vars <- MoreVars`) is an
  evaluation error naming the recursion, where kripke overflowed its
  stack and aborted; TLC reports its own stack's overflow. Found on TLC's
  test model `CyclicRedefineVars`.
- Bags' `IsABag` is TLC's Java override's: TRUE of a function whose values
  are all positive integers, FALSE of anything else, where evaluating the
  module's definition failed on a value that is no bag (11 probes against
  TLC 2026.02.28 and 2026.11.28; TLC's test model `BagsTest`).
- A debug build refuses an expression more than 1,000 operators high
  (`1 + 1 + ...`), where it overflowed its stack on one of 2,500; a release
  build checks one of 10,000, as before.
- A variable that takes more than 2^32 - 2 distinct values, the most its
  table in the queue numbers, ends the run with an error naming it, where
  the numbering would have wrapped and given a state another's value (read
  in the code, never met: the values would take about 200 GB first).
- A recursion that never ends is an evaluation error (exit 75) where a
  release build overflowed its stack and aborted (exit 134): the stack an
  evaluation has used is checked at each application beside the count of
  applications, three quarters of the thread's 64 MB being the limit, so a
  recursion through quantifiers and set constructors
  (`Perms(S) == ... UNION {{<<e>> \o p : p \in Perms(S)} : e \in S}`,
  about 5,600 levels) is refused before the count of 10,000 is reached. A
  recursion 9,000 deep that ends is evaluated as before.
- A definition without parameters that names itself (`RECURSIVE F`, then
  `F == F + 1`) is counted too, where it overflowed the stack in any
  build: kripke's own front end marks the definitions a `RECURSIVE`
  statement names, as SANY's export does and as the evaluator asks (it
  marked none), compared with SANY on every module of both test suites.
  The quick models of tlaplus/Examples after it (2026-11-28, one worker):
  132 of 138 as their manifests record, the other 6 those
  `corpus/examples-quick.txt` lists.
- `UNCHANGED v` under `ENABLED`, `v` an instance's variable standing for
  an expression that holds another `ENABLED` of an `UNCHANGED`, no longer
  panics (`RefCell already mutably borrowed`, exit 255). TLC 2026.02.28
  fails on the model tried (`the identifier x is either undefined or not
  an operator`); kripke gives its one state.
- On Windows, Ctrl-C stops a run without the view as it does on Unix: a
  search that writes checkpoints stops at its next batch boundary with a
  checkpoint there (exit status 255), and a simulation ends with TLC's
  summary, where the process was killed. Checked 2026-11-28 on Windows 11
  with the Towers of Hanoi at 15 disks: stopped, recovered, and the
  uninterrupted run's counts, reachable-set digest and trace.
- `scripts/check-secrets.sh`, `scripts/examples-quick.sh` and the cube's
  test of its kept specifications read files checked out with CRLF line
  endings (Git for Windows' default) as with LF: the skip list's paths
  matched nothing there, and the cube's test failed on the Windows CI job.
- `Print`, `PrintT` and `ToString` of a set TLC cannot list or count are
  errors, as in TLC: a filter, `\cup`, `\cap`, `\` or `UNION` over an
  infinite set, a `SUBSET`, `kSubset` or set of functions, records or
  tuples of one, and a filter past kripke's limit on a set's size (kripke
  printed them as written, `{x \in Nat : ...}`, so `CarTalkPuzzle` Model_3
  passed in 0.1 s where TLC goes through 121^5 functions). A `SUBSET` or
  `kSubset` is listed only when its base has fewer than 7 elements, and
  `SUBSET (1..7)`, `[a: S]` and `(A \X B)` are written as TLC writes them.
  50 probes identical to TLC 2026.02.28 but for the errors' words.
- An expression using a definition of constant level that reads a
  variable (`Before == x * 2`: the standard `a*b == TRUE` weighs neither
  operand, so SANY gives it constant level) is evaluated at each use, as
  TLC evaluates it, where kripke kept its value from the first state: a
  primed set built from one, `(C \cup {})'`, was the first state's, and a
  spec could miss states (11 of 25 in the new test).
- A counterexample's rebuild ends where a trace log's parents go round
  (one only a log past its checkpoint's digest could hold); it went on
  for ever. A fuzz target, `run_files`, reads the queue's blocks, saved
  behavior graphs and trace log entries as a run's directory could give
  them past their digests, nightly with the others (16,233,533 runs in 10
  minutes locally, 2026-11-28, nothing found).
- More of SANY's semantic errors, in its words and places: an `INSTANCE`
  substituting a name the instanced module does not declare, or leaving
  one of its declarations without a substitution (kripke had reported an
  unknown name in its own words); `TRUE`, `FALSE`, `BOOLEAN` or `STRING`
  defined or bound; `@` outside `EXCEPT`; an `ASSUME` between a
  `RECURSIVE` declaration and its definition; a built-in operator of
  another arity passed as an argument (`F(+)`), and an operator whose
  parameters take operators passed where they take values; a label's
  parameters. Labels with parameters (`lab(y) :: e`) are parsed, and a
  label inside a quantifier must list the names it binds, as SANY
  requires; kripke had taken `\E y \in S : lab :: y`. Compared with SANY
  of TLC 2026.02.28 on 38 probes; both test suites lower as before.
- A definition without parameters that reads a variable but has constant
  level (`Shown == PrintT(<<"x", x>>)`: SANY does not count `PrintT`'s
  argument) is evaluated at each use, as TLC evaluates it, where kripke kept
  its first value for the whole run and printed it once.
- The states made in the middle of `A \cdot B` (`A`'s successors) count
  among the states generated, as TLC counts them: tlaplus/Examples'
  `MCCRDT` and `MCReplicatedLog` generate TLC's 1,350,001 and 17,425
  states where they generated two thirds of them.
- The front end refuses a name used above where its module declares or
  defines it (`Room == x + 12` above `VARIABLE x`), as SANY does with
  `Unknown operator`; a name declared `RECURSIVE` before is known. kripke
  had taken such a module (found by session A, 2026-11-28; probed against
  SANY of TLC 2026.02.28, both test suites lower as before).
- The front end refuses a name declared, defined or bound where it
  already is, as SANY does, in its words and places (`Multiply-defined
  symbol 'x'`, `Operator D already defined or declared.` and its warning);
  a constant or variable declared again as the same kind is SANY's
  warning alone, printed before the run as TLC prints it, and one
  declaration. kripke had taken such a module, with `D == 1` and
  `D == 2` both. Also SANY's errors, in its words and places, of an
  assumption above constants, a record's field written twice, a name
  declared `RECURSIVE` and not defined, an operator's argument that is
  not what its parameter takes (an expression or an operator of another
  arity where an operator is taken, an operator where a value is), and
  `x!y` of a declaration, of an unknown name or of a label not there.
  Compared with SANY of TLC 2026.02.28 on 80 probes; both test suites'
  modules lower as before (289, 5,610 definitions as SANY's).
- An `ALIAS` record of one field is printed `f = v`, without the
  conjunction, as TLC prints it.
- `kripke-puzzle` builds on Windows without warnings: its `Interrupted`
  error and its `signal-hook` dependency are Unix's only, as the signal
  forwarding that uses them is (`windows-latest` refused the dead code).
- `scripts/check.sh deny` checks `examples/` without `--config`, which
  cargo-deny 0.22 no longer takes after `check`; it finds the repository's
  `deny.toml` above `examples/` by itself (the CI job installs the latest
  cargo-deny and failed).
- On Windows, the terminal view's free disk space for a directory not made
  yet: its nearest ancestor is made absolute rather than canonical, whose
  verbatim form (`\\?\C:\...`) no disk's mount point is a prefix of, so
  none was found (two tests failed on `windows-latest`).
- What is left of the next-state action once every primed variable has its
  value is evaluated, not walked, as TLC's `getNextStatesAllAssigned`
  evaluates it, as the initial predicate already was: a `\/` there (or in
  `\A m \in S : P \/ Q`) gives the successor once, not once for each true
  disjunct. The states generated were more than TLC's where such a
  conjunct follows the assignments, the distinct states the same:
  tlaplus/Examples' `EnvironmentController` to depth 24 generates TLC's
  48,604 states where it generated 420,160, in 27.6 s where it took 34.8
  (TLC 29.2 s).
- `TLCGet("level")` primed (`TLCGet("level")'`, or a definition of it
  primed) is the successor's level, one more, as in TLC; it was the
  level.
- A `VIEW` is evaluated at the level of the state it is of, as TLC
  evaluates it: a view with `TLCGet("level")` now tells a state from its
  repetition a step later, as trace checks rely on, where kripke took the
  successor's view at its parent's level and the repetition as seen.
- The empty record, which TLC prints `[]`, is a value of its own, where
  kripke printed `<<>>`: Json's `{}` (`JsonDeserialize`,
  `ndJsonDeserialize`) and the actions of `TLCGet("stats")` after a
  simulation. As in TLC it is equal to `<<>>`, has its fingerprint, is a
  sequence to the sequence operators, and a set of both keeps the one
  written first. An empty interval (`1..0`, `DOMAIN <<>>`) prints as TLC
  prints it, `{}`.
- kripke's own front end reports SANY's level error of an argument above
  what a definition's body allows its parameter (`F(x')` with `F(a) ==
  a'`, `Level error in applying operator F:`), the limit found through
  `LET` and other definitions as SANY finds it, not through `ENABLED` or a
  bound's set.
- `TLCGet("stats")` after a simulation has TLC's `behavior` (`[id |-> N,
  actions |-> ...]`, `N` the traces made) and `actions` fields, in TLC's
  order, so `TLCGet("stats").behavior.id` evaluates as in TLC; the actions
  are TLC's empty records.
- `Print` output while a trace is rebuilt is printed where TLC prints it:
  the output of the states TLC finds before the behavior's header there
  (all but the last for a deadlock or an error in the next-state action, all
  but the last two for an invariant or action property), each later state's
  before the state, then what TLC's runs after the trace print (the whole
  rebuild again after a violation, the last step's after an invariant's or a
  constraint's error); kripke printed its rebuild's output once, before the
  error. An initial state that violates an invariant no longer prints the
  initial predicate's output twice.
- An action that is the whole next-state action named by the
  configuration's `NEXT` (`NEXT Step`) is labeled with that name in a trace,
  as TLC labels it (`<Step line ...>`), where kripke labeled it `<Next ...>`.
- The value in TLC's messages of a missing field, of a function applied
  outside its domain and of `EXCEPT` applied to a non-function is broken
  over lines when longer than one, as TLC prints it (`[ alpha |-> 1000000,`
  and a field to a line), where kripke printed it on one line.
- A `PROPERTY` of action level (`P == x' = x`) is refused before the search
  in TLC's words (`The formula P at ... is an action-level formula`, status
  151), and one of state level is warned of (`... is only checked in the
  initial state`), as TLC does; a property with an action other than as
  `<>[]A` or `[]<>A` is refused in TLC's words alone (`Temporal formulas
  containing actions must be of forms <>[]A or []<>A.`), where kripke said
  `not supported: PROPERTY P: ...`. TLC's `-nowarning` is accepted, and its
  hint (`(Use the -nowarning option to disable this warning.)`) follows the
  first warning, as TLC prints it.
- kripke's own front end reports SANY's error of an action under `[]` or
  `<>` not written as `[A]_v` or `<<A>>_v` (`[] followed by action not of
  form [A]_v.`), as written, so `[]B` with `B == [A]_v` too, as in SANY.
- kripke's own front end reports SANY's level errors among its semantic
  errors, in SANY's words and places: an argument above what its built-in
  operator allows (`x''`, `(x' = x) = []P`, `[A]_(x')`: `Level error in
  applying operator ':`), from SANY's own table, and a temporal formula and
  an action under one connective (`x' = x /\ []P`: `\land has both
  temporal formula and action as arguments.`, and the same for `\/`, `=>`,
  `<=>` and conjunction and disjunction lists), where it read the module and
  refused or misread the formula later; 31 of 31 probes are SANY's report.
  SANY's limits on a defined operator's arguments are not checked.
- The configuration's invariants and constraints are checked before the
  search as TLC checks them: an invariant with primes or temporal operators
  is refused in TLC's words (`The invariant Inv is not a state predicate`)
  with its status 76, where kripke failed on the first state; a constant
  invariant, constraint or action constraint that is false is refused (`The
  invariant of Inv is equal to FALSE`, status 151), where kripke reported
  the invariant violated by the initial state and passed the constraint;
  one that holds is warned of (an invariant), as is a liveness property
  checked with `INIT` and `NEXT` rather than a `SPECIFICATION`. A constant
  that fails to evaluate there is left to the search, as TLC leaves it.
- A set kept as a description is printed as TLC prints it, in traces,
  `Print`, `ToString` and messages: by its elements, for a `SUBSET`, a set of
  functions, records or tuples of fewer than 2000 elements (TLC's
  `enumBound`) and any union, intersection, difference, `UNION` or filter
  that can be listed, where kripke printed it as written (`x = SUBSET {1,
  2}` where TLC prints `x = {{}, {1}, {2}, {1, 2}}`); larger and infinite
  sets as written, as TLC.
- kripke's own front end refuses what SANY refuses as a precedence
  conflict, in SANY's words (`Precedence conflict between ops = and \in.`),
  where it read `a = b \in c`, `a = b = c`, `a + b ++ c` or `a * -b` one way
  of its own: two operators whose precedence ranges overlap at one level,
  unless one associative operator repeats (`a + b + c`, `a \cup b \union
  c`), and a prefix `-` in an operand that binds tighter than it. Checked
  against SANY on 163 expressions; no model of either test suite is refused.
- `-tui` once the search has ended: the header says how long the run
  took (`took 18s`) where it said `running`, and the levels table's last row
  is the levels since the last progress report up to the depth found
  (`16346-16384`), where it was labelled as one level still being expanded
  (`16346 (now)`) while holding all of them.
- Reading a checkpoint's behavior graph sized a vector from a count in
  the file, so bytes with a huge count aborted the process instead of being
  refused; the count is now capped by what the bytes can hold. Only a
  damaged file that still matched its digest could hold one.
- The number of branches in `Implied-temporal checking--satisfiability
  problem has N branches` and in the line that starts the liveness check is
  TLC's: a case's `[]` of a state predicate counts with its tableau, as in
  TLC (`CoffeeCan1000Beans` 5, `ACP_NB_TLC` 2, where kripke said 1). The
  same as TLC on all 85 `examples` models whose configurations name
  properties.
- IOUtils' operators that run a process or read or write a file
  (`IOExec`, `IOEnvExec` and their templates, `IOSerialize`,
  `IODeserialize`, `Serialize`, `Deserialize`) and CSV's are refused by
  name (exit 75), where kripke evaluated their placeholder definitions:
  `SmokeEWD998_SC` was reported as a failed assumption ("cannot enumerate
  the infinite set Int"). A refusal of a CommunityModules operator names its
  module, where it said `?`. So is VectorClocks' `CausalOrder`, whose
  definition cannot be evaluated as written (`EWD998ChanTrace`).
- A checkpoint's value that is not in normal form (a set or a function's
  domain out of TLC's order or with repeats, a function in a tuple's or a
  record's form, a record's fields out of order) is refused when read,
  where it was taken as it was and would compare wrongly; found by a new
  fuzz target, `snapshot`. Only a damaged file that still matched its
  digest could hold one.
- A subexpression named by its place (`Init!1`) gives a variable its value
  where it stands in an initial predicate or an action, as TLC walks it,
  where kripke evaluated it and stopped at the unassigned variable
  (`EWD998ChanTrace`'s `TraceInit`).
- A state the initial predicate or the next-state action leaves
  incomplete is reported as TLC 2026.02.28 reports it: a successor names
  every variable without a value (`The following variables are not
  defined: y, z.`), the trace ends with it, `null` for those, and it
  counts as generated; an initial state is `current state is not a legal
  state` with the state, without the counts, exit 255. kripke named the
  first variable only, left the successor out of the trace and the
  counts, and exited with 75 for both.
- An assumption or `POSTCONDITION` using an operator kripke does not
  evaluate yet is refused as such (`Error: not supported: ...`, exit 75,
  as in `Init`), where since the assumptions' change of 2026-11-25 it was
  reported as TLC reports a failed assumption, exit 10: tlaplus/Examples'
  `EWD998ChanTrace` read as a false assumption rather than refused at
  Json's `ndJsonDeserialize`.
- kripke's own front end finds a module that the specification's file
  defines after its root module, as SANY does, where it said `cannot find
  module`: tlaplus/Examples' `braf` (`EXTENDS Common`) is checked again,
  as it was through SANY.
- A `-tui` run whose terminal goes away (its other side closed) stops as
  a stop does, at its next batch with a checkpoint when checkpoints are on,
  its output in `kripke.out`, and exits with 255; it spun at a core and
  ignored SIGTERM, in a read of the hung-up terminal inside crossterm,
  which never returns. A read or write error on the terminal also stops
  the run, where the search went on without the view. One SIGTERM ends
  the run whatever the view is doing: if the view has not taken it in
  within five seconds, kripke exits at once.
- Membership of a value of another kind than a set's elements is an
  error, as in TLC, where kripke answered FALSE: in `Nat`, `Int` and
  `STRING` (`"a" \in Nat`, a typed model value), `Seq(S)`, `SUBSET S` (an
  untyped model value too), `[S -> T]`, `[f : S]` and `S \X T`, and in a
  filter, union, intersection or difference made from one. `\cup`, `\cap`
  and `\` with one finite operand are made as TLC makes them, so the same
  test fails: a union tests its finite operand first (`"a" \in Nat \cup
  {"a"}` holds, `"a" \in Nat \cup {"b"}` fails), an intersection, or a
  difference from a finite set, lists the finite set, and `{} \cup Nat` is
  `Nat`. A `TypeOK` meant to catch a value of the wrong kind now stops with
  TLC's evaluation error and exit status, not "invariant violated".
- An `ASSUME` whose evaluation fails is reported as TLC reports it:
  `Error: Evaluating assumption <place> failed.`, the error, and exit status
  10, a false `Assert` among them. kripke printed the error alone and exited
  with 75, or 14 for an `Assert`. The `-result` JSON's verdict is
  `assumption_failed`.
- `0^0` is an error (`0^0 is undefined`), as in TLC; it was 1.
- A checkpoint syncs its directory on Unix only. It opened the directory
  as a file to sync it, which Windows refuses, so every checkpoint there
  would have failed (found by reading; kripke has not run on Windows yet).
- The set of seen states' table compares a slot's kept bits and its
  distance from home, not the kept bits alone: two fingerprints of the same
  55 kept bits whose homes were within reach of each other were taken for
  one, so the table kept a bit or two fewer than the b + 55 the collision
  estimate states. No count changes short of such a collision.
- A fingerprint run (`fp-N.bin`) and its sidecar are synced, with their
  directory, when written, and the sidecar holds a digest of each block,
  checked when `-recover` reopens the run. A checkpoint named runs that were
  never synced and were checked by length alone, so after a power loss
  `-recover` could reopen a run with blocks missing and take seen states for
  new, or new ones for seen. A run that is not as it was written is now
  refused, with a line naming it, and the set of seen states is rebuilt from
  the log. Sidecars of earlier builds are of another format: such a
  checkpoint recovers by rebuilding.
- The initial predicate, once it has given every variable its value, is
  evaluated rather than walked for the rest, as TLC's: the initial states
  generated are TLC's (`MCBakery` 655,200, where kripke counted 659,952,
  each true disjunct or witness of what was left giving the state again).
- An action's label joins its arguments with a comma alone, as TLC
  (`JugToJug("j2","j1")`); the liveness check's line counts the
  states of each branch, the distinct states times the branches, as TLC.
- Several variables of one quantifier in an action or the initial
  predicate (`\E n, m \in S`) are enumerated with the first varying
  fastest, as TLC does, where kripke varied the last: the successors come
  in TLC's order, and so do the states found first and the counterexample
  reported (`Walk`'s deadlock; bulkhead's quantifiers have one variable
  each, so its traces do not change). The counts were the same either
  way.
- TLC's output in five places: an action whose definition is a `LET` is
  split through it and located at its body (`<Bump(b) line 30, col 9 ...>`
  where kripke gave the `LET`'s place); no blank line after a liveness
  counterexample's `State N: Stuttering`; "Computed N initial states..."
  at each power of two of the initial states generated; "Checking 3
  branches of temporal properties ..." when the properties have several;
  TLC's message for a record's missing field.
- A simulation does not check the properties' initial conditions, as
  TLC's does not (an exhaustive search does); tlaplus/Examples'
  `SmokeEWD998` now succeeds as its manifest records. Simulation workers
  get the search's 64 MB stacks.
- An operator argument whose evaluation fails is an error only if the
  operator's body uses it, as TLC passes arguments by name
  (`Pick(1, 1 \div 0)` with `Pick(a, b) == IF TRUE THEN a ELSE b` is 1).
- The initial predicate is evaluated on a thread with the workers' 64 MB
  stack, so a recursive operator in it goes past 15,000 levels where it
  aborted at about 2,500; past 10,000 nested operators or lazily applied
  functions, a recursion is an evaluation error (exit 75), as TLC
  reports its stack overflow, rather than an abort.
- A string made during the search is in `STRING`, and a function over
  such strings that are names prints as a record, as TLC; a function over
  an infinite set passed on through parameters is applied lazily without
  evaluating it again at each level of a recursion.
- An unbounded `CHOOSE` evaluated (`CHOOSE v : v \notin Val` with no
  model value for it in the configuration) is an evaluation error with
  TLC's advice, as in TLC, where kripke called it unsupported.
- A false `Assert` prints TLC's message, its second argument on the next
  line as TLC prints values, and exits with TLC's status 14, where kripke
  gave an evaluation error (75).
- A set filter of constants over an infinite set (`{n \in Nat : n > 0}`)
  inside another set (`[S -> ...]`, `Seq`, `SUBSET`, `\X`, `\cup`) is
  tested without being made in `Init` and in actions too, as in an
  invariant and as in TLC, where kripke tried to list `Nat`.
- A recursive operator that passes its operator argument on to itself
  (`G(Op, n - 1)` inside `G(Op(_, _), n)`) ran for ever past its second
  level: the argument is now bound to the operator it stands for.
- A function over strings one of which is not a name (`"a b"`, `"12"`,
  `""`) prints as a function, `("a b" :> 3)`, as TLC prints it, where
  kripke printed a record with the key bare; a string prints with TLA+'s
  escapes (`"q\"q"`, `"b\\b"`, `\n`, `\t`, `\r`, `\f`), as TLC.
- `TLCGet("stats").worker` is 0, the number of the worker evaluating as
  TLC gives it in a postcondition, where it was the number of workers.
- `kripke-oracle` reads a property TLC names by its place ("Action
  property line 28, col 17 to line 28, col 29 of module M is violated"),
  and counts a violated action property, or a property false initially,
  as a manifest's "liveness failure", as TLC's exit status 13 does:
  tlaplus/Examples' SpecificationRefinement `bad` now compares as the
  same.
- `-fpmem`'s share of physical memory is of the memory the command finds
  through sysinfo, so on macOS and Windows too, where `kripke-check` read
  `/proc/meminfo` and assumed 8 GB without it; `table_bits` takes the
  memory as an argument.
- Under `-tui`, what a specification prints during the search (`Print`,
  `PrintT`) no longer draws over the view: its lines are among the
  view's messages and in `kripke.out`, in order with TLC's, as the plain
  run prints them; so is kripke's note of a checkpoint file it could not
  remove, which went to stderr.
- `UNCHANGED` of an expression that is not a variable (`UNCHANGED dna`
  under `dna <- sumList(doubles)`) is decided as TLC's `verifyUnchanged`
  decides it, its values in the two states compared, when the next
  state gives what it reads; it was refused. From tlaplus/Examples:
  `glowingRaccoon.product` gives the manifest's 305 distinct states.
- A variable passed to an operator by name and assigned through its
  parameter under a prime (`q' = Tail(q)` in `Lose(msgQ)`) is an
  assignment, as TLC's `getVar` follows the parameter; it was evaluated
  (`msgQ' is used before it has a value`). From tlaplus/Examples:
  `MCAlternatingBit` gives the manifest's 240 distinct states.
- Liveness under `SYMMETRY` or `VIEW`: a tableau's predicates are tested
  of each step's very successor as well as of the state a node leaves,
  so that a state standing for its permutations no longer makes a fair
  cycle TLC does not find (a false violation of `\A p \in P : (x = p) ~>
  (x # p)`).
- An assumption is named by the location of what it assumes, as TLC
  names it, not of the whole `ASSUME`.
- A disjunct of an action written in place (`\/ /\ Trans(t) /\ ...`) is
  labeled in a counterexample by its own location under the
  definition's name, as TLC labels it, not by the definition's.
- A successor violating an action property is not queued, as in TLC: the
  states left on the queue at the stop are TLC's.
- A violated action property (`[][A]_v` in a `PROPERTY`) exits with 13,
  as in TLC, not 12.
- An action replaced in the configuration (`Init <- MCInit`) is walked
  as the replacement, its assignments included; it was evaluated as a
  value (`x is used before it has a value`). From tlaplus/Examples:
  `EWD998ChanID_export` and `EWD998ChanID_shiviz` replace `Init`.
- An empty interval contains nothing, whatever is tested: the domain of
  an empty function (`DOMAIN EmptyBag`, `<<>>`), which TLC keeps as the
  empty set, no longer fails on a record.
- A state of one variable is shown as TLC shows it, `x = 1`, without
  `/\`.
- A root module's override (`Op <- Other`) no longer holds for the copies
  instances make of `Op`, only a module's (`Op = [M] v`) does, as in TLC:
  `Other` calling the original through an instance (`CC!Op`) recursed
  until the stack overflowed (`MCCheckpointCoordinationFailure` from
  tlaplus/Examples, which now finds TLC's violation). Workers have 64 MB
  stacks, reserved as needed, for deeply recursive specifications.
- A declared constant operator replaced by a definition (`Bump <- BumpImpl`),
  directly or through an instance's substitution, is evaluated and walked
  for successors as that definition, an action included; an assignment
  through a parameter passed `x'` by name (`new = old + 1`) assigns `x`,
  as TLC's `getPrimedVar` finds it; and an override of a definition
  holds for the copies instances make of it (`N!NoBlock` under
  `NoBlock = [Nano] NoBlockVal`).
- A configuration value for a name the specification does not have
  (`L = L` beside `Leader = L`) is ignored, as TLC ignores it; replacing
  such a name is TLC's error. `SimplifiedFastPaxos`'s `Paxos` model from
  tlaplus/Examples gives the manifest's 1,207 distinct states.
- Standard operators copied into a user module by `LOCAL INSTANCE`
  (`LOCAL INSTANCE Naturals` in a module of the specification) are
  evaluated natively, as the standard modules' own copies were, rather
  than by their placeholder bodies.
- An untyped model value's membership in `S \cup T`, `S \cap T`, `S \ T`
  and `UNION S` is decided from the operands, which may hold it, rather
  than taken to be false.
- `SYMMETRY` reduces by the group its permutations generate, as TLC's
  `MVPerm.permutationSubgroup` does, rather than by the permutations
  listed: `Permutations(N) \cup Permutations(D)` lacked those moving
  both, and `MCFlashWithMutex` from tlaplus/Examples found 2,429
  distinct states at depth 36 where TLC finds 2,024 at depth 21 (now the
  same). A single `Permutations(S)` is already a group, so bulkhead's
  results do not change.
- `\cup`, `\cap` and `\` with an infinite operand give a set kept as a
  description, as TLC's do, instead of an error: membership is decided
  without listing it (`N \in Nat \ {0}`), and an intersection or
  difference with a finite side is listed by filtering that side.
  `Chameneos` from tlaplus/Examples gives the manifest's 34,534 distinct
  states.
- A configuration that names neither `SPECIFICATION` nor `INIT` is checked
  as TLC checks it: for a specification without variables, the
  assumptions are evaluated and the run passes with no states (the
  `CarTalkPuzzle` models of tlaplus/Examples); with variables, it is
  TLC's configuration error, exit 151.
- A state's place in the trace log was 32 bits, so past 4.3 billion
  distinct states parents were recorded wrongly and counterexamples
  would have been wrong; places are 40 bits (1.1 trillion states).

- An action split from the next-state relation with an argument that is
  not constant, as `Step(s, x)` in `\E s \in S : Step(s, x)`, kept the
  argument's value from the first state the action was taken from (since
  E3), so kripke could reach states TLC does not. `tests/specs/ActionArgs`
  checks it: TLC and kripke now both report a deadlock after 4 distinct
  states.
