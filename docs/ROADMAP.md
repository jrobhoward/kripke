# Kripke: Roadmap

2026-11-28 · Companion to [DESIGN.md](DESIGN.md)

The single plan for remaining work: what is left, in what order, and which part of the code each piece touches. Finished work is not tracked here: [CHANGELOG.md](../CHANGELOG.md) records what landed and DESIGN.md why.

## How to use this plan

- **Sections** are in priority order: the release candidate's items, then what 1.0 waits for, then the rest, each taken when a report, a model or a measurement asks for it. The phases of "Correctness against TLC" run in order. Items inside a phase or section can run in parallel unless one names another. An item found while working on another goes into the section where it fits, not into the current change.
- **Finishing an item** removes it from this file, adds a CHANGELOG entry, and updates DESIGN.md if a decision changed. A partly done item keeps only what is left.
- **Spikes come first** where an item says so: each answers its questions in `spikes/s<n>/README.md`, and the items after it are sized from its answer.
- **Oracles decide "done".** A checking feature is done when `kripke-oracle` shows TLC's results on the item's corpus (REFERENCES.md, "Rules").
- **Checks** are one command, `scripts/check.sh` (`--quick` while working); CLAUDE.md's Definition of Done lists what it runs.
- **Benchmarks** run on an idle machine, against TLC on the same machine, and land in BASELINE.md with machine and date; kripke's with the binary `scripts/pgo.sh` builds (from 2026-11-25).
- **Sizes** are relative: S = days, M = about a week, L = more than a week.

## Test suites

| Name | Where | Used from |
| --- | --- | --- |
| `specs` | `tests/specs/` in this repository: small models written for one feature each (`Counter`, `Shapes`); `scripts/sany-fixtures.sh` writes their SANY exports for kripke-sany's tests | F1 |
| `bulkhead` | a bulkhead checkout's `docs/tla/` and `spikes/s12`, `s16`, `s20`, named by `KRIPKE_CORPUS_BULKHEAD` (not copied); tests that read it skip, saying so, when it is unset; `corpus/bulkhead.toml` is its manifest for `kripke-oracle` (129 models) | C1, O1b |
| `examples` | a checkout of [tlaplus/Examples](https://github.com/tlaplus/Examples) (MIT), named by `KRIPKE_CORPUS_EXAMPLES`: 83 specifications its CI checks, each with a `manifest.json` giving each model's `mode`, `result`, `distinctStates`, `totalStates`, `stateDepth` and `runtime` as TLC found them | X1 |

## Release candidate: 0.9.0

Decided 2026-11-28: the next milestone is a public release candidate, version 0.9.0, and 1.0 after about six months of use ("From 0.9 to 1.0"). What kripke was written for is done: bulkhead's models are checked faster than TLC checks them, the terminal view shows a run, and CI passes on Linux, macOS and Windows. So no checking feature and no performance work is among the items below. They are what a person who did not write kripke needs to install it, trust its answer and report a problem, and what the repository shows once anyone can read it.

Exit: each item below done, or moved to a later section with its reason; `scripts/check.sh`, the nightly examples job and the fuzz job pass on the tagged commit; the repository public and `v0.9.0` tagged.

### The repository, public

- **RC16 Bulkhead apart** (M). Decided 2026-11-28: kripke and bulkhead are two projects that do not depend on each other. A link or two stay (README's "Why it exists", DESIGN.md's first goal); bulkhead's specifications were never copied here and are not to be. What ties the two today, each to be replaced or removed:
  - The `bulkhead` test suite: `corpus/bulkhead.toml`, `KRIPKE_CORPUS_BULKHEAD`, the tests that read a checkout (`kripke-cfg`, `kripke-eval` and `kripke-sany`'s `tests/bulkhead.rs`, part of `kripke-syntax/tests/sany.rs`), and "Phase 1" and O1b below, whose exits are its results. What those tests cover that `tests/specs` and tlaplus/Examples do not is found first (`Shapes.tla` was written as one of each construct those models use), and a model added to `tests/specs` for each gap. The comparison with bulkhead's models goes on outside this repository, as any user's would.
  - `scripts/pgo.sh` trains on both test suites: on tlaplus/Examples alone, its gain measured again (10 to 12% on bulkhead's models with both).
  - README's "Status" and "Measured" and DESIGN.md's examples give bulkhead's models by name (`DrF_Vac_Leased`, `L2_Crashes_Fixed1`): the tables made again from public models, of which BASELINE.md already has `SlushLarge` and `MultiPaxos_MC` of tlaplus/Examples against TLC on the same machine; one sentence says where kripke began. BASELINE.md's rows are measurements and stay as they are, under a note that those models are another project's; its opening names `~/tla-runs`, a directory of the machine's, which goes.
  - The names in comments and tests (`queue.rs`, `eval.rs`, `search/`, the oracle's and the view's tests) and in CLAUDE.md, CHANGELOG.md (RC3 cuts it) and the spikes' READMEs: a model's name where it is a measurement's, a description where it is an example.
- **RC2 The files a public repository has** (S). `SECURITY.md` (where a vulnerability is reported; a damaged checkpoint or a specification that crashes the checker or changes its answer counts); an issue form for "TLC and kripke disagree" that asks what README's "Contributing" asks (the `.tla` and `.cfg`, the command line, both outputs, both versions); a short `CONTRIBUTING.md` pointing at CLAUDE.md and its Definition of Done; branch protection on `main` with CI required. The workflows name their actions by tag (`actions/checkout@v4`); a public repository usually pins them by commit.

### The release

- **RC3 Version 0.9.0 and its changelog** (S). The workspace's version, README's "Status", and the first line as README and DESIGN.md quote it (`kripke 0.1.0`). CHANGELOG.md's `Unreleased`, about 1,500 lines of six days' changes one by one, is cut for 0.9.0 to what a person choosing a checker reads (what is checked, the options, the differences from TLC, the limits); the changes one by one are in the history (decided 2026-11-28).
- **RC4 Installing from source** (S). A release is its source (decided 2026-11-28): no binaries, so no release workflow and no notices to ship with one. README's "Building" gains `cargo install --git` at the tag beside the build in a checkout, and says what `scripts/pgo.sh` adds for long runs and what it needs (RC16). crates.io stays out for 0.9 (`publish = false`; nine crates would be published for one command), decided again before 1.0, as are binaries if reports ask for them.
- **RC5 What a release keeps** (S; `kripke-check`, and a decision for DESIGN.md). What stays the same from one release to the next: TLC's options, messages and exit statuses; the fields of the `-result` JSON, which names kripke's version and no version of its own form; the checkpoint. `-recover` refuses a checkpoint written by any other version of kripke (`checkpoint.rs`, after the format number), so a run of days cannot go on after a bug-fix release. Decided 2026-11-28: the format number alone decides whether a checkpoint is read, and a second number in the manifest, raised when a fix changes what a run finds, decides whether its results may be continued. To do: that number and its refusal, the version's refusal removed, a test of each refusal (neither has one), and the rule for raising each written where the numbers are. The library crates are the command's parts and promise nothing. When `rust-version` is raised, and how that is announced.

### Documents

- **RC7 What is supported, on one page** (S). For a person deciding whether kripke checks their specification: TLC's options as taken, accepted without effect, refused and not planned; the operators of the standard modules and of CommunityModules that are refused; the differences from TLC that change a number in the output. Today that is spread over `-help`, DESIGN.md's "Differences from TLC" and this file's items.

### Evidence that the answers are TLC's

- **RC9 Specifications from outside both test suites** (M, with machine time). Kripke was fixed against both test suites model by model, so their pass rates say little about the next specification. A third set, not looked at before the tree is frozen for it: public specifications with configurations from outside tlaplus/Examples (a list to make; each project's license read before its files are kept anywhere), run with TLC through `kripke-oracle`, then with kripke. Exit: no panic, and no result that differs from TLC's without a cause in DESIGN.md's "Differences from TLC"; the refusals counted by cause and ranked into E2; README's "Status" gives the counts.
- **RC10 One worker and many, on a public suite** (S, machine time). That a result does not depend on the number of workers is one of README's claims. `check____workers_and_batches____give_one_workers_results` tests it on small models, and the examples are compared with their manifests at 8 workers; to do: the quick models of tlaplus/Examples at 1 and at 8 workers against each other, counts, depth and the counterexample's states.
- **RC11 TLC in CI** (S). No CI job has Java, so the tests that compare with SANY and with TLC (`kripke-syntax/tests/sany.rs`, the oracle on `tests/specs`) run only where `KRIPKE_TLC_JAR` is set, on one machine. A nightly job that downloads TLC's release jar and runs them; then the same with TLC's newest release, every comparison so far being with 2026.02.28.

### Failures and tests

- **RC12 A crash that says what to report** (S; `kripke`). A panic on the check's thread ends the run with Rust's message and status 255, no panic hook set. To do: a message that this is a fault in kripke, what to send (the version, the command line, the specification) and where, and that the run's directory still holds its last checkpoint.
- **RC13 Limits, and one answer that is not TLC's** (S each; `kripke-syntax`, `kripke-check`, `kripke-eval`). From a read of the code on 2026-11-28. The crashes it found are fixed (CHANGELOG.md): a recursion that overflowed a release build's stack, a definition without parameters that names itself, and `UNCHANGED` entered again under `ENABLED`. Left:
  - `expressions nested more than 128 deep` (`parser.rs`'s `MAX_NEST`, sized for a debug test thread's stack) refuses a chain of 300 `ELSE IF`. To do: the same chain tried on SANY, then the limit raised or recorded in DESIGN.md's "Differences from TLC".
  - A variable's table numbers its values in 32 bits and wraps past 2^32 of them (`queue.rs`; read, not run, since the values would take about 200 GB first), which would give a wrong state, where the trace log refuses at its own limit. To do: refuse.
  - Memory that runs out in an arena is a panic (status 255: `{i \in 1..2147483647 : i < 3}`, listed whole). RC12's message covers it.
  - `crates/kripke/tests/reentered`: TLC 2026.02.28 fails on it (`the identifier x is either undefined or not an operator`: it evaluates the substituted expression's `ENABLED` in the outer `ENABLED`'s empty next state), where kripke takes the instance's variable to keep its current value and finds the model's one state. To decide: TLC's error, or a line in DESIGN.md's "Differences from TLC".
  - A thread that does not say how long its stack is (`kripke_eval::set_thread_stack`) is taken to have 2 MB; the command's threads all say. One more setting an evaluation reads from its thread (R5).
- **RC14 The coverage figure** (S; R6). 88.2% of lines, 86.4% of functions, 83.2% of regions (2026-11-28, `scripts/check.sh coverage`). The figure counts too little: `action.rs`'s walk of subsets under a bound (`narrowed`, `closed_pure`) is listed as never run by the whole workspace's report and as run when its two tests in `tests/cli.rs` are measured alone, so some runs of the binary from the tests are not counted. The cause first, then the files that are still lowest (by the report: `community.rs` 73%, `action.rs` 76%, `eval.rs` 83%, `checkpoint.rs` 84%), then R6's threshold in CI.
- **RC15 The first mistakes' messages** (S; `kripke`). Tried on 2026-11-28: a configuration's error gives its line and not its file (`Error: line 2: no definition Nope`); a specification that does not exist is reported as its missing `.cfg`. Each of a newcomer's likely mistakes (no such file, no `.cfg`, a name the configuration misspells, an unbounded model) compared with what TLC prints for it.

## From 0.9 to 1.0

1.0 is 0.9 after use, not after more features. Proposed 2026-11-28, each to hold when 1.0 is tagged:

- **Time.** Six months or more since `v0.9.0`.
- **No open wrong answer.** No report open of a verdict, count, depth or counterexample that differs from TLC's without a recorded cause, and none of a crash.
- **The nightly jobs** (the examples, the fuzz targets, TLC in CI) pass, each failure in the period explained.
- **An upgrade.** A run checkpointed by one 0.9 release and recovered by the next, as RC5 decides.
- **TLC's newest release** compared on both test suites.
- **Decisions closed.** crates.io and binaries ("Open decisions"), and whether the SANY path stays for anything but tests (P1).

Work in the period, in this order: reports; what RC9's set and reports find refused, by count (E2); the comparisons at longer limits (X1, X2); then code health (R4, R5, R7), which changes no behavior and is easier to review once reports have slowed. A feature enters only when a report asks for it and the decision that left it out is reopened: `-tool`, through which the VS Code extension drives TLC, is the likeliest (not planned, 2026-11-27).

## Correctness against TLC

What stands between kripke and TLC's answers on both test suites. Nothing from here on is needed for the release candidate, except where one of its items names an item below. Where the comparisons stand is in README's "Status" and BASELINE.md's "Corpus results".

### Phase 1: safety on SANY's tree

Exit: every safety configuration in `bulkhead` that TLC finishes in under 10 minutes gives TLC's verdict, violated name, distinct states and depth, at 1 and at 12 workers. RC16 takes this comparison out of the repository.

- **O1b TLC's records for the bulkhead corpus** (S, machine time). At one worker and 600 s TLC finishes 61 of the 129 configurations, and kripke gives TLC's result on each (2026-11-27; `s20.NoKeepSuffix`, which TLC violates after 574.5 s, at 16 workers). What is left: the 68 others at a longer limit; the records at 12 workers (`kripke-oracle run --corpus corpus/bulkhead.toml --workers 12 --timeout 600`) and their comparison, any difference explained.

### Phase 2: the examples corpus

TLC's own examples as a second corpus: a check that kripke is right on specifications it was not written against, a ranked list of what the language phase must add, and more datapoints for speed against TLC and manyan.

Exit: every `examples` model in exhaustive mode either gives the manifest's result and counts or is refused naming what it lacks, with the refusals counted by cause.

- **X1 The manifest, continued** (S). TLC run as the examples' CI runs it (`--tlc-class-path`, `--tlc-library`) on the rest of the 63 models whose manifests give no counts, and those compared with kripke; 12 are compared (2026-11-27).
- **X2 The first comparison, continued** (S). What is left:
  - `SpanTreeTest5Nodes` (TLC: no error, 410,112 distinct states, 863 s): kripke stops at its limit on a set's size in the initial predicate's `Edges \in {E \in SUBSET (SUBSET Nodes) : ...}`, 2^32 subsets of 32 sets, which TLC goes through one at a time, and prints the size as 18446744073709551615.
  - The models without recorded counts that neither checker has finished: `EWD998`, `BPConProof`, `c1cs`, `TLCSailfish2` and `MC_HDiskSynod` run out of 40 minutes at 4 workers with both (2026-11-28); `EWD998ChanID_export` and `EWD998ChanID_shiviz` pass 32 GB with kripke after 13 and 5 minutes, about half of each on the queue; `TestMCReachability` passed 40 GB on 2026-11-26.
  - The models with recorded counts past 3 minutes, under "Idle-machine runs".
- **O2 Manyan as a second oracle, continued** (S). `kripke-oracle` runs manyan (`--oracle manyan`); on `examples` it has no library path, so 55 models do not parse. What is left: its opinion where kripke and TLC disagree, when they do; its speed is under "Idle-machine runs".
- **T2 More oracles** (S). tla-mc and tla-rs as oracles on `examples`, to sort kripke bugs from TLC quirks.

### Phase 4: the rest of the language

What `examples` and `bulkhead` use that kripke refuses, in the order X2's counts give; each refused now with a message naming it. Full compliance where practical: what TLC itself refuses (unbounded quantifiers over infinite sets, real numbers, action composition) is refused as TLC does.

Exit: every `examples` model in exhaustive mode without liveness properties gives TLC's result, except those using a feature this phase records as not planned, with the reason.

- **E2 Language** (L). What is left, in about the order X2 meets them:
  - `TLCGet("spec")`; `TLCGet("action")` (in a breadth-first search's `ALIAS` TLC gives a placeholder, under `-simulate` the action that made the state; only tlaplus/Examples' `EWD687a_anim` uses it); `TLCGet("all")` (each worker's registers in TLC, so a result that depends on the number of workers); `TLCGet("stats")` during a simulation.
  - Operator arguments of constant level passed by name as TLC passes them: kripke evaluates them when the operator is applied, keeping one whose evaluation fails as a thunk, so an unused argument's `Print` or endless recursion still differs.
  - Functions over sets that cannot be listed: `DOMAIN` of one of several variables gives the product of their sets where TLC fails, and comparing one keeps kripke's words.
  - CommunityModules' Java overrides, 66 of the jar's 70 native or refused by name. Refused: Json's writers of a record or a function (TLC's own override fails on them); CBOR's four, SVG's `SVGElemToString`, `NodeOfRingNetwork` and `NodesOfDirectedMultiGraph`, and GraphViz's `DotDiGraph`, which compute with Java libraries; `CausalOrder` of node identifiers that are model values, which TLC hashes through its interned tokens. `kSubset(k, S)` with `k` outside `0..Cardinality(S)` is printed as written where TLC fails listing it.

### Output and front end

- **TLC's options, the rest** (M). What is left:
  - `-invlevel` (TLC's invariant `TLCGet("level") < n`), not taken.
  - A simulated trace's first state is labeled `<Initial predicate>` where TLC names the initial predicate and its place, when the configuration's `INIT` names a definition whose body is a conjunction (`Behavior` keeps its conjuncts and not the name).
  - `-dump dot,constrained` labels a step outside an action constraint with the first action constraint's place, where TLC names the one that fails (phase 2 does not keep the step's first state to evaluate them again).
  - `-inv` and `-postCondition` through SANY (`-xml`, `KRIPKE_SANY_JAR`) are refused; `-postCondition` naming the root module is taken, where TLC refuses it as a circular dependency.
  - Refused by name: `-terse` (kripke lists some sets TLC keeps as descriptions, so its `Print` would differ), `-dfid`, `-generate`, `-loadTrace`, `-dumpTrace json` (TLC 2026.02.28 fails writing it), `-cleanup` (DESIGN.md, "Differences from TLC"). Not planned (decided 2026-11-27): `-coverage`, `-tool`, `-debugger`.
- **TLC's output, the rest** (S). Whole outputs against TLC's at one worker, banner and times aside: 73 of `tests/specs`' 83 identical (2026-11-27). What differs still:
  - TLC's liveness check of the state space so far during a long search (`for the current state space`), which kripke does not make.
  - `Print` output around liveness: a lasso's rebuild prints once, before the report, where TLC prints as it rebuilds; and under fairness with a liveness property TLC evaluates the next-state action again for the property's action predicates, so its `Print` output repeats (four times a state for `WF_x(Next)` and `<>P`), where kripke evaluates it once.
  - An evaluation error's nested positions, a difference DESIGN.md records: the same list would mean TLC's stack bookkeeping in `eval`'s error path and the action walker, to be timed first.
  - Error messages' wording, 46 of 72 probes TLC's (2026-11-26). Kripke keeps its own words where TLC prints a Java exception of an operator's override (`+`, `..`, unary `-`, `\div` and `%` of a non-integer, an unset `TLCGet` register, set enumerations), and where the message follows how TLC holds a value, which kripke's values do not record: a function built by `[x \in S |-> e]` and applied before it is stored (`In applying the function ... the first argument is:`), a tuple literal's index (`Attempted to access index 3 of tuple`), a function's kind (`a function of the form (d1 :> e1 @@ ...)` where kripke says `a tuple`). Comparisons across kinds need the values in kripke-value's error. The rest is not yet compared.
  - A record's fields in an error message after a field selection (`TLCGet("stats")`): TLC prints them in the order of its interned names, neither as built nor sorted.
  - Sets TLC fails to print, an infinite one or one whose elements it cannot compare (`{1} \cup SUBSET {2}`), which kripke prints.
  - Three of TLC's quirks in the liveness check's errors: an error of its evaluator at an initial state is reported with `While working on the initial state:` and exit status 0 (kripke keeps 75); past the initial states TLC's behavior ends one state earlier than kripke's, after an empty nested-positions block; and TLC counts the state being checked as left on the queue.
- **P1 The front end, the rest** (S). `kripke-syntax` gives SANY's semantic tree for every module of both test suites and is the command's front end. What is left: declarations' and parameters' locations in `kripke-ir` (the syntax tree has them); proofs parsed rather than skipped; the rest of SANY's semantic checks (of levels, of an operator argument's own arguments, its `argLevelConstraints`); SANY's parse errors, whose words are JavaCC's with the grammar's productions as a residual stack, and its layout of a precedence conflict; whether the SANY path stays for anything but tests.

## Code health

From two reads of the whole tree, on 2026-11-25 (987a036) and 2026-11-28 (7e78ec3). The second found the crates' public interfaces, their error handling and their dependencies in order: modules private behind chosen re-exports, no error dropped that matters but R14's, every dependency used.

- **R4 Crate boundaries, continued** (S). `tlc_string_order` in `kripke-syntax` has its own lexer of SANY's tokens. `kripke-syntax`'s lexer could give it those tokens, one lexer instead of two, if the two agree on every case `order_tests.rs` and the test suites' string orders cover. Both read Unicode symbols from one table (`lexer::UNICODE_OPERATORS`); still apart: the order lexer's canonical spellings (`\land` as `/\`), its `Decimal` kind, its tab columns, and `!!`, which only it reads.
- **R5 The evaluator's process-wide state** (M; `kripke-eval`: `tlc`, `output`, `eval`). The run's settings, counts and clock (`tlc::RUN`, `STATS`, `STARTED`) and the output sink (`output::SINK`) are statics; the level, the exit request, the `ENABLED` flag, the registers and the recursion depth are thread-locals. Two checks in one process share the statics (tests run in parallel threads: one test's `set_run` or sink is another's), a library user cannot run two models, and the thread-locals are right only while one rayon task is never interleaved with another on its thread, which nothing states or tests. To do: a per-check context the `Model` or the evaluation carries (the registers per worker, as now), the statics gone; until then a test that two concurrent checks do not see each other's `TLCGet("stats")`.
- **R6 Test coverage, continued** (M). The figure and its fault are RC14's. What is left after it: a `loom` test of the table's concurrent `insert` and `contains` (a stress test exists; `loom` would be a new dependency); a threshold in CI, once the number has stopped moving.
- **R7 Large functions and files** (M, in pieces; no behavior changes, each piece checked by the determinism comparison). Measured 2026-11-28, after the divisions of 2026-11-26 and 27 (`search/`, `liveness/`, `apply_std` by operator family, `run`): `eval.rs` is 4,046 lines (2,975 then), one `impl Model` of about 3,200; `lower.rs` 2,166 (1,328); `search/mod.rs` 1,412 (1,031). Eighteen functions are of 150 lines or more: `builtin_rest` 407 (one `match` kept out of `builtin` so that the hot frame stays small, which a division would have to keep), `lower`'s `expr_unplaced` 347, `check` 331, `Model::new_ordered` 227, `print`'s `builtin` 224, `action` 224, `result_lines` 222, `stdlib`'s `apply` 210, `run_one` 208, then ten of 150 to 200. Seams: `eval.rs` into `eval/` as further `impl Model` blocks (the frames; the standard modules' families; binding; functions; subsets), which moves methods and changes no frame; `check` into its preamble, a `Search::recover` and a `Search::finish`; `new_ordered` by its phases. The five `allow(clippy::too_many_lines)` do nothing, that lint being off; `cognitive_complexity` is the only limit checked. `clippy::cast_possible_truncation` is on in `fpstore`, `eliasfano` and `liveness`; the 67 narrowing casts elsewhere are unchecked.
- **R12 One way to read an operand** (S; `kripke-eval`). `community.rs` has a `Call` with `value`, `int`, `seq` and `fail`; `eval.rs` writes `let fail = ...` in seven of the standard modules' families and the same `value` and `boolean` closures in `builtin` and `builtin_rest`; `stdlib.rs` has a third form.
- **R13 A state as text, once** (S). Written three times: `Model::show_state`, `search/trace.rs`'s `state_lines` and `kripke-eval`'s `error.rs`.
- **R14 Small ones** (S). A `-dumpTrace` file that cannot be written returns before the run's files are removed (`search/mod.rs`, `write_files`), leaving the log and the runs; `Fingerprinter` is exported and used only in its crate, which `unreachable_pub` would report from then on; the next combination of `k` places is stepped the same way twice in `set.rs`.

## Idle-machine runs

What needs the machine to itself, grouped so that one window can do them all; each lands in BASELINE.md with machine, date and load.

- **R9 A benchmark of the three checkers, the rest** (S, machine time). Whether a newer manyan release than 0.16.1 changes its column, and where its store of every state stops fitting: it finished `L2_Crashes_Fixed1` in 31.5 GB, about 117 bytes a state, so a model of about 400 million states would pass 48 GB.
- **X2 The models past 3 minutes** (S, machine time). Of the 26 `examples` models that ran out of 3 minutes at 8 workers, 20 give the manifest's result at longer limits and none differs. What is left:
  - `MCKVSSafetyLarge` (TLC 7 h 16 min by its manifest, which has no counts) at a longer limit: at 3 hours and 16 workers, 399,826,098 distinct states, depth 23, 15 GB, no error so far (2026-11-26).
  - `EWD998` again: a 32 GB limit stopped it after 13 minutes at 47 million distinct states (2026-11-26), when its two liveness properties' behavior graph took about 490 bytes a state; it takes about 160 since (BASELINE.md, "The behavior graph's steps"). With the graph on disk (K3) if it still does not fit.
  - The three that passed 40 GB on 2026-11-26 and have not been run whole since: `EnvironmentController` (near 400 MB at one worker since; 2 hours of TLC), `TLCSailfish2` (a DAG that grows with each state, about 5 KB a state, at about 0.8 of TLC's pace) and `TestMCReachability` (a model checker written in TLA+, about 270 bytes a state and 340 with its liveness properties; its values share structure with their parents', so D5's rows gain little).
  - `x' \in SUBSET S` is listed whole, where a quantifier, a filter and `CHOOSE` over a large `SUBSET` go through the subsets one at a time; its subsets are the successors' values, so they stay in any case.
- **O2 Manyan's speed** beside TLC's and kripke's, on `examples` and bulkhead.
- **E4 A profile of the model being checked.** First measured: a build trained on the corpus against one trained on `DrF_Vac_Leased`, each timed on `DrF_Vac_Leased` and `DrR_Vac_Failback`. Only if the model's own profile is clearly faster: a run that starts instrumented, writes its first checkpoint, rebuilds with that run's profile and continues with `-recover` (RC5 decides which checkpoints a rebuild recovers). Costs to weigh: LLVM's counters are not atomic, so the instrumented phase is slow on many workers; a rebuild takes minutes and needs `llvm-tools` beside cargo; a binary that runs cargo has more ways to fail.

## Performance

Performance work stops at diminishing returns: kripke takes 1.35 times manyan's time on one worker on `DrF_Vac_Leased` and 1.46 times on 16 (BASELINE.md). The items below are taken when a measurement or a model asks for them.

- **E3b Evaluator speed, continued** (M). No function of the evaluator stands out: on `MCBoulanger` (365.8 s at one worker against TLC's 320.5 s without profile guidance, 310.8 s with it) predicates are 71% of the time, binding a quantifier's variable and reading `f[x]` of a variable in place (`Model::place`, 13%) where that goes. What is left, in order of the time each may save, each measured against the rows before with the counts unchanged:
  - Fingerprints and the queue's encoding, about a seventh of a one-worker run of `DrF_Vac_Leased`: each changed variable of a new successor is encoded for its fingerprint and written again as a snapshot for its table's key. Keying the table by the fingerprint hash gave 2.3% (2026-11-25), but forms of one value share that hash (`1..3` and `{1, 2, 3}`) and the state must keep its own, so a single pass would have to keep the form apart.
  - Successor states built whole although a third are already seen.
  - Hash sums kept in each set and function, as manyan's, which would take the rest of the fingerprints' time and change `Value`.
  - Dispatch over the semantic tree, which only compiling it would remove, and that is not a goal (DESIGN.md, "An interpreter first").
- **E6 Two candidates, not measured** (S each; `kripke-check`). From a read of the code on 2026-11-28, each to be timed before it is changed: a vector allocated for every successor in phase 1 (`expand.rs`'s `hashes`, and `fingerprint.rs`'s `of_successor`, 256 bytes at a time), which one for each expanded state would replace; the behavior graph's map from fingerprint to place hashed with the standard library's SipHash where the set of seen states folds the fingerprint (`liveness/graph.rs`'s `place_of`, `fingerprint.rs`'s `Folded`). The read found nothing else.
- **K2c Scaling, continued** (S). Phases 2 and 3 run beside the next batch's phase 1 (BASELINE.md, "Phases 2 and 3 beside the next batch"). What is left: a level's last batch still waits for its phases 2 and 3 before the next level starts, which is most of `DrR_Vac_Failback`, whose levels mostly fit in one batch (the next level's first batch could start once its rows are in); phase 1 at about 80% of one worker's time spread over 16, its loss spread over every batch rather than in the partial ones; expanding a state on the thread that made it, so its values stay in that core's cache.
- **K3 Disk tier** (L). The queue, the set of seen fingerprints and the trace log go to disk; the queue's tables of values and the behavior graph stay in memory. What is left, in this order:
  - **K3c The fingerprint store, continued.** The table before last kept in memory as a second generation (duplicates' originals are mostly from the last 2^20 to 2^24 states found, so this would leave about a third as many lookups on disk), if a run shows lookups on disk in its pace: phase 2's exit run did not, and a lookup on disk takes about 6 µs on a thread. The move into the table and the writes and merges of runs at that run's size are not measured since 2026-11-27's changes to them.
  - **K3b The queue on disk, continued.** A block's parents and rows written apart, which zstd would pack closer (a parent's place repeats for each of its successors); a checkpoint that names the queue's files rather than copying their blocks into its states file (2 GB at 68 million waiting states of the cube); how the tables grow past 10⁶ states, measured on a run that long.
  - **K3e The trace log, smaller** (tabled 2026-11-28: it saves only disk, which is cheap). Entries of about 13 bytes rather than 21, near TLC's 12.5: 8 bytes of each fingerprint with the parent's 5-byte place, each checkpoint also writing the fingerprints the table holds in memory as a run, from which a recovery reopens the set. It changes recovery in three places at once: the reached-set digest, which a recovery sums from the log's whole fingerprints; the behavior graph, which finds a step's successor by its whole fingerprint, so a run with liveness properties would keep 21-byte entries; and the set of seen states while it is still whole fingerprints in memory, the log then being their only copy on disk.
  - **The behavior graph on disk** while the search runs. It takes about 160 bytes a state in memory during the search and is in checkpoints. Its steps are recorded in the log's order, so they could be appended to a file as they are found, but the check at the end walks the whole graph, so the file alone moves the memory to the end of the run. Smaller steps would do more: a step is a 16-byte fingerprint and 4 bytes of conditions where the successor's 5-byte place in the log would do, the early check's map from fingerprint to place (about 40 bytes a state) being what gives places today. In the check itself: the lasso search's vectors of 8 bytes an index where 4 would do while the product has fewer than 2^32 nodes.
- **D5 What the examples found** (S to M; `kripke-check`, measured first). What the tutorials measure and do not fix:
  - A state space of many narrow levels gains little from workers: the Towers of Hanoi with 13 disks, 8,192 levels of at most a few thousand states, took 18 s on one worker and 5 s on sixteen, and TLC, whose workers do not wait at a level's end, was quicker on 14 disks (11 s against 15; its solutions are then not the shortest). K2c's "a level's last batch waits" is the same loss; levels smaller than a batch could be expanded several at a time on one thread while keeping one worker's order.
  - A variable whose table grows with the states found keeps its new values in the rows once half or more of its lookups add a value (DESIGN.md, "States in the queue are small"). A model of a few such variables still fills its tables, and telling them from variables whose tables fill and stop is not simple: each face of the 3 × 3 × 3 cube brings a new value with nearly every state until its table holds all 1.68 million, and rows that held its faces would be ten times the size.
  - An unsolvable or far position of the 3 × 3 × 3 cube runs until memory ends; a `-maxstates N` (not TLC's) or a limit on the queue would let a caller bound a search.

## Platforms and interface

- **B1 macOS and Windows** (M). CI's test job runs on `macos-latest` and `windows-latest`, and `scripts/check.sh`, the view and a recovery after a kill were tried by hand on Windows 11 (2026-11-28). What is left: the same by hand on macOS; the quick models of the test suites on both against Linux's results; `tests/tui.rs` there, skipped until then (macOS's BSD `script` takes other options, Windows needs ConPTY); the checkpoint's directory is synced on Unix only, since Windows refuses to open a directory to sync it; with the view open on Windows, closing the console or Ctrl-Break (Ctrl-C arrives as a key; the signals of `-tui` are Unix's).
- **B2 FreeBSD and Linux on a Raspberry Pi, by hand** (S). Both supported, second to Linux on x86-64 and the B1 platforms (decided 2026-11-25): no CI job; `scripts/remote-check.sh TARGET` builds the tree over ssh, runs every test and a search of a million states on 1 and 4 workers, and a break on either is fixed when found, not before a merge. What is left: the view's peak memory there (read from `/proc`, Linux only); `tests/tui.rs` on FreeBSD, not yet run.
- **K5 Simulation, continued** (S). Choices biased towards actions rarely taken. Its throughput is measured (BASELINE.md, "Simulation's throughput": 0.72 of TLC's time on `L2_Links_Fixed`); TLC's trace-length statistic, which does not follow its traces' lengths, is not reproduced.

## Open decisions

- **Distribution across machines.** Not planned: one machine is the goal (confirmed 2026-11-25). Not ruled out either: DESIGN.md's "Room for a distributed search" lists what keeps it possible, and a change that would close it off says so.
- **Publishing.** Decided 2026-11-28: the repository is made public with version 0.9.0, a release is its source, the author's address stays in the manifest and the commits, and bulkhead is linked, not depended on (RC16). Open until 1.0: crates.io, where no name is reserved and `publish = false`; binaries, if reports ask for them.

## Doc debt

Narrative docs a change left wrong, to be corrected (CLAUDE.md, "Docs are part of done"). README, DESIGN.md, CLAUDE.md and REFERENCES.md were read against the tree and corrected on 2026-11-28. What is left waits for the item that changes it:

- **The version** (RC3). README's "Status" ("Version 0.1.0 ... not released"), the first line as README and DESIGN.md quote it, and CHANGELOG.md, which is one `Unreleased` section without a version or a tag.
- **Bulkhead's names** (RC16). README's "Status" and "Measured", DESIGN.md's goals and examples, CLAUDE.md's commands and layout, and `corpus/bulkhead.toml`, which says "the user's models".
