# Changelog

All notable changes are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.9.3] - 2026-12-11

### Security

- serde_json 1.0.154 to 1.0.157 in the lock file, for RUSTSEC-2026-0649,
  RUSTSEC-2026-0650 and RUSTSEC-2026-0659: under 0.9.2 a deeply nested
  file read by the Json module's `JsonDeserialize` or `ndJsonDeserialize`
  could overflow the stack (RUSTSEC-2026-0650). `cargo install --locked
  kripke` builds with this lock file.
- serde 1.0.229, which was yanked, to 1.0.230 in the lock files.

## [0.9.2] - 2026-12-02

### Changed

- A checkpoint written by 0.9.1 is recovered by `-recover`.
- A quantifier over one variable frees what its body makes as it goes,
  once that passes a megabyte: CommunityModules' `VectorClocksTests` takes
  47 MiB where it took 16.3 GiB, and 60 s where it took 74 s.
- On crates.io only the `kripke` crate has keywords; the other crates'
  pages say to install it.

### Fixed

- A `-dumpTrace` or `-dump` file that cannot be written at the end of a run
  is an error after the result, as in TLC, where kripke printed the error
  alone, without the violation and its counterexample. A run that finds no
  error still exits with 255 then.

## [0.9.1] - 2026-11-30

### Changed

- A checkpoint written by 0.9.0 is refused by `-recover`, which names
  the revision of results it was written with: fixes since then change
  counts, verdicts and counterexamples, so such a run starts again.

### Added

- `-lncheck` is accepted with TLC's modes (`default`, `final`, `seqfinal`,
  `off`); kripke checks liveness after the search, as TLC's `final` does.
  `scripts/random.sh` gives both checkers `-lncheck final` on the models
  with liveness, `scripts/variants.sh` on every variant and
  `scripts/tlc-tests.sh` on every model with properties, so that TLC's
  timer does not decide where it stops.
- `kripke-oracle random` writes models made at random from their seeds
  (constant expressions, typed or with subexpressions of other kinds, and
  small specifications with and without liveness, with constraints,
  views and symmetry, and expressions with the CommunityModules'
  operators, the Bags module, their folds and the TLC module's `:>`, `@@`, `ToString` and
  `SortSeq`, temporal properties through definitions with parameters,
  and specifications of two instances of a module beside them, one with
  parameters, others in a `LET` and substituting an expression; an
  action's `ENABLED` in some invariants, an action property in some
  configurations, half the invariants holding until a level;
  specifications over nested values
  changed by `EXCEPT` paths), and
  `scripts/random.sh` compares them with TLC, each difference against
  `corpus/random.txt`; the models with liveness have no `VIEW`, where TLC
  and kripke keep different steps (DESIGN.md, "Liveness").
- `kripke-oracle variants --kind deadlock`: passing models whose
  configuration turns deadlock checking off, checked with it on;
  `scripts/variants.sh` compares them with TLC beside the level variants.
- `kripke-oracle variants --kind smaller`: passing models with each
  integer constant of at least 2 made one less, and `--kind unfair`: their
  specification's fairness taken out where they have properties, compared
  by `scripts/variants.sh` too.
- `kripke-oracle variants` writes tlaplus/Examples' passing models made to
  fail partway (`TLCGet("level") < d`), and `scripts/variants.sh` compares
  them with TLC, counterexamples state by state, each difference listed
  under its cause in `corpus/variants.txt`.
- `kripke-oracle compare` compares counterexamples state by state, each
  step's label and variables read again from the runs' output, where it
  compared their length: a safety violation found with one worker must
  give the reference's states.
- TLCExt's `AssertError(err, exp)`, as TLC's override decides it, where it
  was refused: TRUE when `exp` fails with the message `err`, FALSE when it
  has a value, and refused when it fails in other words, as kripke's
  message may not be TLC's.

### Fixed

- An invariant failing to evaluate past the initial states counts what
  TLC's replay of the error does: the expanded state's later successors,
  new ones added and queued until one violates or fails to evaluate an
  invariant or action property, a second error exiting with 75, not 76.
- A successor violating an invariant ends its counterexample as the
  search found it, as TLC prints it, the states before it rebuilt from
  their fingerprints: under a `VIEW` another state can have its
  fingerprint, and kripke printed that one (one outside the constraints).
- `{E \in SUBSET T : \A e \in E : P(e)}`, `P` reading `E` only through
  `e`, is `SUBSET {e \in T : P(e)}`, listed from the elements kept, in
  TLC's order: tlaplus/Examples' `SpanTreeTest5Nodes` (`SUBSET (SUBSET
  Nodes)`, 2^32 subsets) gives TLC's result, where kripke refused the set
  as too large to list.
- A function definition whose values are actions (`N[n \in S] == x' =
  n`, used as `\E i \in S : N[i]`) is walked as TLC walks it, the body
  with the argument bound, where kripke evaluated the function and failed
  (TLC's test `coverage/I`).
- A primed variable reached through an instance's definition or a `LET`
  (`ENABLED (I!F \in S)` for `F == x'` under `x <- a`, `(LET y == a' IN
  y) = 0`, `I!G' = 0`) is assigned as TLC's `getPrimedVar` finds it,
  where kripke failed with `the identifier a is either undefined` (TLC's
  tests `Github725c`, `d` and `e`).
- A fairness action that leaves a variable of its subscript without a
  value (`WF_vars(A)`, `A` not giving `z'`) is TLC's error, not an action
  that may change it; and an error in the liveness check's evaluation of
  a state comes after its successors are counted and queued, as in TLC.
- A set filter over a value that is no set (`{v \in TRUE : v}`) is kept
  as a description, as TLC keeps it, failing only where it is listed or
  tested (`{} \subseteq` it holds); `SelectSeq`'s operator giving no
  boolean is reported in TLC's words.
- An instance's operator passed as an operator argument (`Property(L!T,
  s)`) is read as SANY reads it, where the front end refused it as an
  expression in an operator's place (TLC's test `Github1161`).
- A property `[]P` of a state predicate, checked as an invariant, is
  named after the innermost definition whose body it is, as TLC names it
  (`Invariant A is violated` for `B == A(s)`, `A(a) == [](a < 5)`), where
  kripke gave the configuration's name.
- A temporal property that applies a definition to a variable
  (`A(a) == [](a >= 0)` checked as `A(s)`, and through further
  definitions and operator arguments) is checked, the operand of
  constant level in the definition taken at the level of what it reads,
  as TLC's `getLevelBound` takes it; kripke failed with `the identifier
  s is either undefined`.
- An equality with a union that cannot be listed (`{1} \cup 3 = {}`) or
  `SUBSET` of an integer is reported in TLC's words for listing or
  counting it.
- Values TLC does not test for equality (`1 = "a"`, a record against a
  tuple, a listed set's element against the value sought, a function's
  domain against its argument) are reported in the words of the class of
  the value TLC asks, both values printed, where kripke named their
  kinds.
- An unbounded `CHOOSE` is reported in TLC's words, its place on the
  last line, and in the next-state action exits with TLC's 75 (kripke
  exited with 255); a negative exponent, `SelectSeq` and `SortSeq` of a
  value that is no sequence, and `TLCGet` of a register never set are
  reported in TLC's words.
- A value tested for membership in a set of other values (`"a" \in Nat`,
  `1 \in SUBSET {1}`, `<<1>> \in [a : {1}]`, `"a" \in {x \in Nat : P}`)
  is refused in the words of TLC's class of that set, the values printed,
  where kripke named their kinds; CommunityModules' `FoldsTests`, whose
  `AssertError` expects TLC's words, passes.
- An error of TLC's evaluator in an action under fairness, while a
  property is checked, exits with 255 as TLC's does when the liveness
  check's evaluation of the state fails too, where kripke exited with 75.
- `[]S` in a specification for a state predicate `S` is refused in
  TLC's words, `TLC cannot handle the temporal formula`, with its exit
  status 255.
- The front end binds a `RECURSIVE` operator named in an `INSTANCE`'s
  substitution before its definition, as SANY does, and refuses `\mod`,
  which is no TLA+ operator, as SANY refuses it.
- A configuration names an operator by its symbol or backslash name
  (`++ <- PlusPlus`, `Plus <- +`, `\o <- +`), as TLC's does, where
  kripke refused the character.
- The front end reads an infix or postfix operator applied as a prefix
  one (`+(4, 6)`, `^+(4)`, `-.(4)`), as SANY does, and an operator's
  synonym through an instance (`F!<=(4, 6)`).
- A specification that is an operator applied to arguments (`IM(y)!Spec`
  of a parametrized `INSTANCE`, `Spec(3, WFStep)`) is checked, its body
  taken with the arguments for its parameters, where kripke refused it.
- A specification's `[]F` for a temporal `F` other than `[A]_v`
  (`[]<>P`) is taken with its fairness as the properties' hypothesis, as
  TLC takes it, where kripke refused it; `[]S` for a state predicate `S`
  is refused, as TLC refuses it.
- TLCExt's `TLCModelValue(str)` is evaluated, the model value of that
  name, where kripke refused it.
- `UNCHANGED` of a constant, as an instance's variable replaced by one
  becomes, holds, where kripke refused it (TLC's test `Github702`).
- An `EXCEPT` whose path is not in the value prints TLC's warning (`The
  EXCEPT was applied to non-existing fields of the value at` its place),
  once for each line as TLC prints it, none under `-nowarning`.
- The depth is 1 once an initial state is generated, as TLC reports it,
  where a constraint keeps none of them (kripke reported 0).
- An operator's Java override failing on a value of another class in TLC
  (`1 + TRUE`, `IsFiniteSet(3)`), and `Cardinality` of a set whose
  counting fails, exit with TLC's 75 in the next-state action, as Java
  exceptions; the standard modules' own errors keep 255.
- A set of records with an empty field set is empty, the field sets after
  it not listed, as TLC's enumerator goes through them (`[g : {}, h : 3]`
  was an error).
- Records of other fields are unequal before their values are compared,
  as in TLC: `[f |-> FALSE, g |-> 1] # [f |-> 2, h |-> 3]` holds, where
  kripke failed comparing `FALSE` with `2`.
- `0^0` is reported with TLC's period (`0^0 is undefined.`).
- Listing a union, a difference or a filter of a set TLC cannot list (a
  value that is no set, `Nat`, `Int`, `STRING`, `Seq(S)`) is reported in
  TLC's words (`Attempted to enumerate S \cup T when S: ...`).
- A value's kind in an error message is named as TLC names it, by the
  class TLC holds it in (`a set of the form {e1, ... ,eN}`, `a Boolean
  value`, `a set of the form [S -> T]`), not `a set`.
- `S \subseteq T` with `T` no set fails at `S`'s first element, as TLC's
  membership test does (kripke answered FALSE); an `EXCEPT` key of the
  wrong kind on a tuple or a record is reported in TLC's words.
- At an initial state, only the liveness predicates its tableau and
  initial conditions need are evaluated, as TLC does; the others
  (`ENABLED` of the fairness) wait for its successors. An action that
  fails under fairness no longer hides an invariant violated by an
  initial state (kripke reported the action's error, exit 75).
- `=` and `#` of a record and a function that is no record (a non-empty
  tuple, a function on numbers) fail whatever their sizes, as TLC's
  `RecordValue.equals` does; kripke answered FALSE when the sizes differed.
- The progress line before the liveness check groups its counts' digits
  as TLC prints them (`89,224 states generated`).
- An error in a state's expansion comes after the successors found before
  it, as in TLC: those are counted and queued, and one that violates an
  invariant is reported rather than the error (kripke reported the error,
  exit 75, where TLC reported the violation).
- A standard module's operator failing in the next-state action or a
  successor's constraints exits with TLC's 255, not 75; an error of a
  value (a comparison across kinds, membership in a non-set, a set too
  large to count), and `TLCGet` of a register never set, are TLC's
  evaluator's there, reported as a Java exception with 75, as TLC
  reports them.
- A union, intersection or difference with an operand that is no set is
  made as TLC makes it: a union lazily (`1 \in {1} \cup 3` holds, where
  kripke failed), an intersection or difference of an empty set empty.
- A Cartesian product with an empty factor is empty, the factors after it
  not listed, as TLC's enumerator goes through them (`{} \X <<1>>` was an
  error); printing `SUBSET` of a value that is no set fails, as in TLC,
  but for the empty tuple, which TLC lists as the empty set (`{{}}`).
- A quantifier over a value that is no set, or over `Nat` or `Int`, and a
  `CHOOSE` over a set TLC cannot list, are reported in TLC's words.
- An error of TLC's evaluator in an action property exits with TLC's 75,
  not 255 (255 stays for a standard module's operator), and `[A]_e` and
  `<A>_e` leave `e` unevaluated when `A` decides, as TLC does.
- A value that is no boolean where one is needed (an invariant, a
  constraint, a quantifier's or `CHOOSE`'s body, a set filter, the
  initial predicate and next-state action, `[A]_e`), and membership in a
  value that is no set, are reported in TLC's words.
- An `ASSUME` whose value is not a boolean is reported as TLC reports it,
  an assumption it failed to evaluate (`TLC expected a boolean value`),
  and not as a false one.
- `IsFiniteSet` of a value that is no set is an error, as in TLC, and not
  FALSE: an invariant `IsFiniteSet(3)` failed to evaluate in TLC and was
  reported violated by kripke.
- `Assert` whose condition is not a boolean fails the assertion, as TLC's
  override does, with its message.
- A non-boolean operand of `~`, `/\`, `\/`, `=>`, `<=>` and of a bulleted
  conjunction or disjunction is reported in TLC's words.
- Strings written in a set map `{e : x \in S}` are ordered as TLC orders
  them, those of its bounds before those of `e`, as SANY analyzes them:
  a set of strings (or of values holding them) could be printed and
  compared in another order than TLC's.
- A `LET` definition in an assumption or a constant is evaluated once, as
  in a state, where it was evaluated at each use: CommunityModules'
  `ConnectionsIn` (Warshall's algorithm) went from exponential to linear in
  the graph's nodes.
- `g[a][b]`, `g` a function definition whose value at `a` is a function
  written out, is applied without making that function, as TLC applies it:
  Relation's `TransitiveClosure` of 4 nodes took over a minute, and
  CommunityModules' `GraphsTests` passed 49 GB, which now takes 1.4 s.
- A prefix operator's operand followed by an infix operator whose
  precedence range overlaps the prefix one's is refused as SANY refuses it,
  with SANY's ranges (10 to 13 for `DOMAIN`, `SUBSET` and `UNION`, 4 to 15
  for `ENABLED`, `UNCHANGED`, `[]` and `<>`): kripke read `DOMAIN f + g` as
  `DOMAIN (f + g)`, a module TLC does not parse.
- `{} \cup S` is `S` as it is, as TLC gives it: an interval is printed as
  `0..3`, where kripke listed its elements.
- A module the specification uses that is there but does not parse is
  reported with its own parse error and file, where kripke said it could
  not find the module.
- SequencesExt's `ReplaceAllSubSeqs` and `ReplaceFirstSubSeq` of three
  strings are evaluated as TLC's overrides evaluate them, where their
  definitions failed on a string (`ReplaceAllSubSeqs("dd", "d", "dd")`).
- `kripke-oracle` starts TLC with `-Dtlc2.tool.impl.Tool.cdot=true` for a
  tlaplus/Examples module whose manifest lists the feature `action
  composition`, as the examples' CI does: TLC failed `MCCRDT`'s and
  `MCReplicatedLog`'s assumptions without it.
- `TLCGet("queue")`, `"distinct"` and `"generated"` in a temporal
  property read TLC's counts where TLC adds each state to the behavior
  graph, the search going a state at a time in such a run: etcd-io/raft's
  trace validation reported its `TraceMatched` violated at the second
  state, where TLC finds no error.
- Checking the initial states keeps nothing of one state's constraints,
  fingerprint and invariants past it: all of it stayed until the last
  initial state was checked, 9 GB on tlaplus/Examples' `MCBakery` (3.4
  million initial states), now 0.7 GB, which stopped the nightly examples
  job on GitHub's runner.
- A standard module's operator through a named instance (`S!Len(s)` after
  `S == INSTANCE Sequences`, `T!PrintT(x)` after `T == INSTANCE TLC`) is
  evaluated as the operator is, where it was refused as not supported.
- BagsExt's `FoldBag` is evaluated as TLC's Java override evaluates it,
  `op(acc, e)` for each copy of each element: by its definition it gave
  other values, and failed on etcd-io/raft's specification, which TLC
  2026.11.28 checks.
- A definition of constant level that reads nothing an `INSTANCE`
  substitutes is evaluated once, as TLC evaluates it, also in a module
  whose own declarations an `INSTANCE` substitutes: etcd-io/raft's trace
  validation deserialized its 1.8 MB log at each use and passed 12 GB
  before its first state; it starts in 71 MB.
- A counterexample's steps are labeled as TLC labels them in three more
  cases: a next-state relation brought in by an `INSTANCE` with
  substitutions is one action, `Action` at the `INSTANCE` (or named after
  the definition it came through); a `SPECIFICATION`'s next-state relation
  written in place (`[][x' = x + 1]_x`) is `Action`, where kripke said
  `Next`; and a definition the configuration replaces (`Next <- Other`) is
  split through its replacement, named after it.

## [0.9.0] - 2026-11-29

The first release, and the candidate for 1.0
([docs/ROADMAP.md](docs/ROADMAP.md), "From 0.9 to 1.0"). This entry says
what kripke is at this version; the changes that led to it, one by one,
are in the repository's history.

### Added

- **Checking:** TLA+ specifications with TLC's configuration files,
  command line, messages and exit statuses: invariants, `[][A]_v`
  properties, deadlock, constraints, `SYMMETRY`, `VIEW`, `ALIAS`, `ASSUME`,
  `POSTCONDITION`, and temporal properties (`[]`, `<>`, `~>`, `WF`, `SF`)
  under the specification's fairness, by exhaustive breadth-first search
  or by random simulation (`-simulate`).
- **Its own front end**, so Java is not needed; SANY reads the modules
  when asked (`KRIPKE_SANY_JAR`, `-xml`).
- **TLC's standard modules**, and the operators of CommunityModules that
  TLC implements in Java, natively (66 of 70; the others refused by name).
- **Refusals by name:** what kripke does not support is an error naming
  it, never checked less. [docs/SUPPORT.md](docs/SUPPORT.md) lists what is
  supported, what is refused, and where the output is not TLC's.
- **One result at any number of workers:** the same verdict, counts, depth
  and counterexample.
- **Fingerprints of 128 bits**, 85 kept at 2^30 table slots, so that a run
  of billions of states is not repeated with another seed.
- **Runs larger than memory:** the queue, the set of seen states and the
  trace log go to disk once memory is spent; checkpoints at batch
  boundaries take a fraction of a second; `-recover` gives the
  uninterrupted run's results, and a later release recovers this one's
  checkpoints while their format stands ([docs/DESIGN.md](docs/DESIGN.md),
  "What a release keeps").
- **`-reach P,~Q`:** the shortest behavior to each of several state
  predicates in one search.
- **`-result FILE`:** the result as JSON, a counterexample's values
  included, with a digest of the reachable set.
- **`-tui`:** a terminal view of a run, its levels, pace, memory and disk.

### Compared with TLC

- **Its own test models** (`tests/specs`): 78. 77 give TLC 2026.02.28's
  verdict, counts and depth; the other is a property that holds, which
  that build reports as violated and its later builds do not. 76 give
  those of TLC 2026.11.28, which sorts a set the other two print. A
  nightly job runs TLC's newest build on them.
- **tlaplus/Examples:** 166 of the 191 exhaustive models give the results
  their manifests record within 5 minutes on 8 workers (2026-11-28); 7
  more differ only in a depth that TLC 2026.02.28 gives too, and one
  assumes a single worker; 9 take longer, and 8 have no recorded result.
  The quick ones are run each night.
- **One worker against eight:** 137 of the 138 quick examples print the
  same output, a counterexample's states included; the other asserts that
  it has one worker.
- **TLC's own test models** (tlaplus/tlaplus's `test-model`): 314 of the
  423 configurations with a module of their name give TLC 2026.11.28's
  result; the 102 that differ are listed under their causes in
  `corpus/tlc-tests.txt`, and 7 are not finished by one of the two in
  30 s. The faults they found in kripke are fixed.
- **A long run:** 5.79 billion distinct states, killed and recovered
  midway, with TLC's counts ([docs/BASELINE.md](docs/BASELINE.md)).

### Limits

- **One machine;** no distributed mode.
- **Sizes:** expressions nested 1,024 deep and 10,000 operators high; sets
  of 2^31 - 1 elements; 2^40 distinct states in the trace log.
- **Not planned:** `-coverage`, `-tool` and `-debugger`, so the Toolbox and
  the VS Code extension do not drive kripke.
- **A release is its source:** `cargo install --git`, Rust 1.100.0 or
  newer. Linux on x86-64 and aarch64, macOS on Apple Silicon and Windows
  on x86-64 are checked in CI; FreeBSD and Linux on a Raspberry Pi by
  hand.

[Unreleased]: https://github.com/jrobhoward/kripke/compare/v0.9.3...HEAD
[0.9.3]: https://github.com/jrobhoward/kripke/compare/v0.9.2...v0.9.3
[0.9.2]: https://github.com/jrobhoward/kripke/compare/v0.9.1...v0.9.2
[0.9.1]: https://github.com/jrobhoward/kripke/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/jrobhoward/kripke/releases/tag/v0.9.0
