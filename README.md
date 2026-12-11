# kripke

[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)
[![Rust](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://www.rust-lang.org)

A TLA+ model checker, designed for fast model checking on a single machine. It reads the same `.tla` and `.cfg` files as [TLC](https://github.com/tlaplus/tlaplus), prints TLC's messages, and is built for runs with billions of states that last hours.

```bash
kripke -tui -workers auto -checkpoint 30 -metadir runs/x -config X.cfg X.tla
```

![kripke's terminal view at the end of a 34-hour search of 9 billion distinct states, with no error found](https://github.com/jrobhoward/kripke/raw/HEAD/docs/assets/stream-replication-tui.png)

*The terminal view (`-tui`) at the end of a search of one of [bulkhead](https://github.com/jrobhoward/bulkhead)'s models, `StreamReplication` with `Str_Design1.cfg`: 9.02 billion distinct states and 56.1 billion generated, to depth 70, in 34 h 23 min across 16 workers, with memory peaking at 21.3 GiB and no error found.

## What it does

- **Checks TLA+ specifications as TLC does.** Invariants, `[][A]_v` properties, deadlock, constraints, `SYMMETRY`, `VIEW`, `ALIAS`, `ASSUME`, `POSTCONDITION`, and temporal properties (`[]`, `<>`, `~>`, `WF`, `SF`) under the specification's fairness, exhaustively or by random simulation (`-simulate`). Its verdicts, counts, depths and counterexamples are TLC's on the models compared so far, with a short list of differences kept on purpose ([DESIGN.md, "Differences from TLC"](https://github.com/jrobhoward/kripke/blob/HEAD/docs/DESIGN.md#differences-from-tlc)).
- **Runs faster than TLC on several workers.** 1.5 to 2.5 times TLC's pace on tlaplus/Examples' models at 8 and 16 workers, in a fraction of its memory, and 1.85 to 3.8 times on the runs of tens of millions to billions of states measured on an idle machine, about 2 times on the longest; level with TLC at one worker ([measured](#measured)).
- **Survives long runs.** The set of seen states and the trace log go to disk once memory is spent, checkpoints cost a fraction of a second, and `-recover` resumes a run with its uninterrupted results. Fingerprints are wide enough that a run of billions of states shouldn't need to be repeated with another seed.
- **Shows search progress.** `-tui` draws the pace, the queue, each level's states and the time it took, memory, disk and CPU, then the result and its counterexample. The shape of the levels is a visualization/estimation of progress during the breadth-first search:
  - the state space may still be widening as new states are discovered
  - or it could be shrinking/converging when the end is near
- **Fits into scripts and agents written for TLC.** Without `-tui` the output is intended to match TLC's text and the exit status. Idea being: `kripke` can stand in for `java -jar tla2tools.jar`.
- **Needs no Java.** Kripke parses TLA+ with its own front end, which gives the semantic tree SANY gives on every module of the test suites below.

Kripke is named after the [Kripke structure](https://en.wikipedia.org/wiki/Kripke_structure_(model_checking)) (i.e. [Saul Kripke](https://en.wikipedia.org/wiki/Saul_Kripke), not [Barry Kripke](https://bigbangtheory.fandom.com/wiki/Barry_Kripke)), the graph of states and transitions that a model checker explores.

### Status

Version 0.9.3 (2026-12-11), the fourth release of the candidate for 1.0, after 0.9.0 (2026-11-29), 0.9.1 (2026-11-30) and 0.9.2 (2026-12-02). From this version on, [CHANGELOG.md](https://github.com/jrobhoward/kripke/blob/HEAD/CHANGELOG.md) names any change to what a script or a long run depends on ([DESIGN.md, "What a release keeps"](https://github.com/jrobhoward/kripke/blob/HEAD/docs/DESIGN.md#what-a-release-keeps)); [ROADMAP.md](https://github.com/jrobhoward/kripke/blob/HEAD/docs/ROADMAP.md) says what 1.0 waits for. What has been compared with TLC:

- **Its own test models:** 90 small models, an area of the language each. 88 give TLC 2026.02.28's verdict, counts and depth; of the other two, one is a property that holds and that build reports as violated, and the other a fold whose Java override fails in that build; 88 give those of TLC 2026.11.28, which sorts a set the other two print (2026-11-30). A nightly job runs TLC's newest build on them again.
- **tlaplus/Examples:** 166 of the 191 exhaustive models give the results their manifests record within 5 minutes on 8 workers (2026-11-28); 7 more differ only in a depth that TLC 2026.02.28 gives too (the manifests' are older), and one assumes a single worker; 9 take longer, and 8 have no recorded result.
- **Long runs:** the longest so far is 9.02 billion distinct states in 34 h 23 min, not run to the end with TLC (2026-11-30 to 12-02); the longest with TLC's counts is 5.79 billion, killed and recovered midway ([BASELINE.md](https://github.com/jrobhoward/kripke/blob/HEAD/docs/BASELINE.md), "Phase 2's exit run" and "That project's `StreamReplication` against TLC").
- **TLC's own test models:** of the 423 configurations of TLC's test suite that have a module of their name, 337 give TLC 2026.11.28's result, a safety counterexample state by state included (2026-11-30, both checking liveness after the search, each run's memory capped at 16 GB, 7 not compared within 30 s); the 79 that differ, and one that differs on half of TLC's runs (its draw), are listed, each under its cause, in [corpus/tlc-tests.txt](https://github.com/jrobhoward/kripke/blob/HEAD/corpus/tlc-tests.txt): TLC features newer than the build kripke follows, cases the tests pin where TLC's answer is not the specification's, and what kripke refuses or does not do. The faults they found in kripke, over a dozen, are fixed.
- **Variants of tlaplus/Examples' passing models**, compared state by state ([corpus/variants.txt](https://github.com/jrobhoward/kripke/blob/HEAD/corpus/variants.txt)): made to fail partway (95 of 97 give TLC's result), checked for deadlock where their configuration turns it off (37 of 39), with smaller constants (67 of 68, the other too long for the time limit), and without their fairness, which makes most violate a property (53 of 56, both checkers checking liveness after the search; 2 too long for the limit), 2026-11-30.
- **Models made at random** ([corpus/random.txt](https://github.com/jrobhoward/kripke/blob/HEAD/corpus/random.txt)): constant expressions, 50 a model (100 models, all of TLC's values), the same with subexpressions of other kinds (300 of 300 give TLC's errors), specifications with constraints, views, action properties and `ENABLED` in invariants (299 of 300, the other a fault of TLC's that `corpus/random.txt` describes), with fairness and temporal properties (200 of 200, both checking liveness after the search, views left out as DESIGN.md says why), over model values with SYMMETRY (100 of 100), of two instances of a module (1,000 of 1,000), over nested values changed by `EXCEPT` paths (1,000 of 1,000), and expressions with the CommunityModules' operators (400 of 400, against TLC 2026.11.28), 2026-11-30.
- **Any number of workers:** 137 of the 138 examples TLC checks in under 10 seconds print the same output at one worker and at eight, a counterexample's states included (2026-11-30); the other asserts that it has one worker. So do 1,100 of the models made at random (2026-11-30).
- **Refused, not skipped:** an option, operator or temporal formula kripke does not support is an error that names it. [SUPPORT.md](https://github.com/jrobhoward/kripke/blob/HEAD/docs/SUPPORT.md) lists what is supported and what is refused.

## Kripke and its alternatives

Four checkers for the same specifications. TLC is the reference implementation, in Java, used since 1999. [manyan](https://github.com/soasme/manyan) is an independent checker in C11, and [everystate](https://github.com/mattzcarey/everystate) one in Rust, found after kripke's development had started. Kripke uses TLC and manyan as oracles: a disagreement with TLC is a bug in kripke or a recorded difference. [REFERENCES.md](https://github.com/jrobhoward/kripke/blob/HEAD/docs/REFERENCES.md) lists more checkers.

### Which to use

- **TLC** when correctness matters most. It is the reference, and people have relied on it for over 25 years; its answer defines a correct one. Also when a specification uses a part of TLA+ or an option the others refuse, when the check is spread over several machines, or when the Toolbox or the VS Code extension drives it. A result from another checker that matters is worth confirming with TLC where TLC can finish the run.
- **Manyan** when speed matters most and the state space fits in memory. It was the fastest on every model it was timed on, at 1.2 to 2.2 times kripke's pace and 1.3 to 2.7 times everystate's. It keeps every state in memory and writes no checkpoints.
- **Everystate** for what it does besides checking: it translates PlusCal, checks a log of a running system against its specification, and runs from JavaScript. On four of the five models [below](#measured) its time was between manyan's and kripke's; on the other, 37 million states under `SYMMETRY`, it took 1.6 times kripke's time and 4.6 times its memory.
- **Kripke** for runs that outgrow memory or last hours: hundreds of millions to billions of states, at 2 to 3.8 times TLC's pace on the runs of that size measured, with cheap checkpoints, a collision estimate small enough to trust one run, and the same counts and counterexample at any number of workers. It is a young checker and has been compared with TLC on its own test models, tlaplus/Examples and the models it was written for only.

| | TLC | manyan | everystate | kripke |
| --- | --- | --- | --- | --- |
| Language, runtime | Java, needs a JVM | C11, no runtime | Rust, no runtime | Rust, no runtime |
| Standing | the reference | independent, tested against TLC 1.8.0 | independent, tested against TLC 2026.11.06 | independent, tested against TLC 2026.02.28 |
| TLA+ covered | all that TLC defines | most; reals, `\AA` and `\EE` give TLC's errors | most; Java module overrides and a few forms of subexpression names are not | what its test suites use; the rest refused by name ([SUPPORT.md](https://github.com/jrobhoward/kripke/blob/HEAD/docs/SUPPORT.md)) |
| Fingerprints | 64 bits | 64 bits | 64 bits | 128 bits until the set of seen states becomes a table, then 85 at 2³⁰ table slots |
| Past memory | queue, trace and fingerprints on disk | states kept in memory | fingerprints kept in memory; states in SQLite on one worker, in a build with that feature | fingerprints, trace log and queue on disk; a queued state takes about 40 bytes |
| Checkpoints | yes; the search pauses about a minute for each on a long run | no | no | yes; 0.17 s at 1.7 million states |
| Several machines | yes | no | no | no |
| Results after a violation at many workers | depend on timing | one worker's order | one worker's order | one worker's order |
| Output | TLC's | TLC's | TLC's, `-tool` included, `-json` | TLC's, `-result` JSON, `-tui` |
| Tooling | Toolbox, VS Code, coverage, trace specifications | `-lint`, `-fmt`, a C API, WebAssembly, a symbolic mode | a PlusCal translator, logs checked against a specification, WebAssembly, an agent skill | `-reach`, a digest of the reachable set |

Manyan's column is from its README, manual and `docs/optimizations.md` as read on 2026-11-25, except the fingerprint width, which is from the 0.16.1 build run here. Everystate's is from the README, `ARCHITECTURE.md` and `CONFORMANCE.md` of 0.4.6, as read on 2026-12-02.

### Measured

All on one machine: AMD Ryzen Threadripper 1950X, 16 cores, 62 GB, NVMe. [BASELINE.md](https://github.com/jrobhoward/kripke/blob/HEAD/docs/BASELINE.md) has every row with its date and load. The models are [tlaplus/Examples](https://github.com/tlaplus/Examples)'; the checkers gave the same verdict and counts on each.

| Model | TLC | manyan | everystate | kripke | TLC's time over kripke's |
| --- | --- | --- | --- | --- | --- |
| `MultiPaxos_MC`, 37 million distinct states under `SYMMETRY`, 16 workers | 7 min 36 s, 10.87 GB | 2 min 39 s, 5.24 GB | 7 min 06 s, 20.24 GB | 4 min 26 s, 4.4 GB | 1.7 |
| `EWD998` with three nodes, a liveness property, 8 workers | 35.7 s, 5.94 GB | 6.7 s, 0.74 GB | 8.6 s, 0.58 GB | 14.5 s, 0.71 GB | 2.5 |
| `ElevatorSafetyMedium`, 18 million distinct states, 16 workers | 87.8 s, 10.20 GB | 33.8 s, 1.36 GB | 50.8 s, 2.09 GB | 57.5 s, 0.99 GB | 1.5 |
| `ElevatorSafetyMedium`, 1 worker | 977.1 s, 4.85 GB | 457.1 s, 0.94 GB | 710.1 s, 1.48 GB | 966.9 s, 0.90 GB | 1.0 |
| `MCBoulanger`, 1 worker | 320.5 s, 9.11 GB | 159.1 s, 0.38 GB | 241.8 s, 0.59 GB | 310.8 s, 0.50 GB | 1.0 |

TLC's runs, and kripke's of `MultiPaxos_MC` and at one worker, are from the idle machine on 2026-11-26 and 27; kripke's of `ElevatorSafetyMedium` at 16 workers from the idle machine on 2026-11-28; every run of `EWD998`, and manyan's and everystate's of every model, from 2026-12-02 with a desktop session open. Manyan's build and kripke's are profile-guided, except kripke's for `EWD998`; everystate's is its ordinary release build. Manyan's memory is that of all its processes together. Kripke is level with TLC where a run is all evaluation on one worker, and ahead where workers, symmetry or the liveness check count. TLC's memory is mostly the heap the JVM is given: `EWD998` also ran in 810 MB under `-Xmx600m`.

The longer runs so far are of models from outside this repository, those of the project kripke was written for. On the idle machine on 2026-12-02, at 16 workers each, one of 29.6 million distinct states took TLC 5 min 09 s and kripke 2 min 47 s, 1.85 times faster, in 1.5 GiB against TLC's 16.5 GiB; on one of 9.02 billion, kripke found 2.0 times as many distinct states as TLC in the first 29 minutes, between 1.85 and 2.05 times at every minute, and its full run took 34 h 23 min in at most 21.3 GiB (BASELINE.md, "That project's `StreamReplication` against TLC"). On one of 289 million distinct states, at 16 workers each, TLC took 31 min 23 s and kripke 8 min 20 s, 3.8 times faster, in 19.80 GB against TLC's 15.43 GB (BASELINE.md, "Three checkers"). On one of 5.79 billion, TLC took 16 h 02 min on 12 workers and kripke 7 h 05 min on 16, a kill and a recovery included; kripke found 2.2 times as many distinct states a minute as TLC at the same point of the search; TLC's estimate of a fingerprint collision was 1.3 and kripke's 4.3 × 10⁻⁷; kripke's disk use peaked at 182 GB, most of it the trace log at 21 bytes a state (BASELINE.md, "Phase 2's exit run"). Kripke saves memory, not disk: on the 9.02-billion run, an estimate from a short TLC run's files puts the two within the estimate's error of each other, about 250 to 270 GB at kripke's peak, 260 to 330 GB at TLC's. TLC's trace is smaller (about 13 bytes a state); kripke's queue is much smaller (about 12 bytes a queued state against 190). The three checkers were timed together on that project's models: manyan fastest, kripke at 1.2 to 1.4 times its time, TLC at 2.3 times and more.

The gain is largest where most successors are new states and each changes few of many variables. That project's models have 20 to 30 variables, an action changes one or two, and each distinct state is generated about 1.5 times. Kripke reuses the parent's hash of every unchanged variable and queues a row of indices, so the search's own work, where kripke is fastest, is a larger share of the run. `MCBoulanger` and `ElevatorSafetyMedium` generate each distinct state 7 to 8 times and spend most of their time evaluating actions and invariants, where kripke's interpreter is level with TLC's. Past memory, TLC's seen set and queue go to disk and each checkpoint pauses its search for about a minute; the tlaplus/Examples runs above are too small to reach that.

Not every state space favors kripke. On a deep, narrow one such as the Towers of Hanoi, where each level holds a few hundred states, TLC's workers do not wait for each other at the end of a level and finish sooner (14 disks: 11 s against kripke's 15, 2026-11-25); they also find a longer solution than the shortest, which kripke's level-by-level search always gives ([Hanoi tutorial](https://github.com/jrobhoward/kripke/blob/HEAD/docs/tutorials/hanoi.md#what-the-level-by-level-search-buys)).

### Where the speed comes from

```mermaid
flowchart LR
    src[".tla + .cfg"] --> fe["front end<br/>kripke-syntax"] --> ev["evaluator<br/>values in per-worker arenas"]
    ev --> p1
    subgraph level["one BFS level, in batches"]
        p1["phase 1, on every worker:<br/>successors, fingerprints,<br/>lookups in the seen set"] --> p2["phase 2, in order:<br/>new states kept in<br/>one worker's order"]
    end
    p2 --> q["queue<br/>~40 B a state<br/>memory, then queue-N.bin"]
    p2 --> fp["seen fingerprints<br/>hash table, then sorted runs<br/>on disk with Bloom filters"]
    p2 --> tl["trace log<br/>memory, then log.bin"]
    q --> p1
    level --> out["TLC's messages<br/>-result JSON, -tui"]
```

- **Native code, profile-guided.** No JVM and no garbage collector. `scripts/pgo.sh` builds from profiles of kripke's own runs on tlaplus/Examples, about 15% faster than a plain release build.
- **Values in arenas.** Each worker evaluates a state's successors in a [bump arena](https://docs.rs/bumpalo/latest/bumpalo/) reset after the state; only values new to the queue's tables outlive it, sharing structure with their parents ([DESIGN.md, "Values in arenas"](https://github.com/jrobhoward/kripke/blob/HEAD/docs/DESIGN.md#values-in-arenas)).
- **Fingerprints per variable.** XXH3-128 of each variable's canonical encoding, then of those hashes; a successor reuses its parent's hash of every variable it leaves unchanged, which with `EXCEPT` and `UNCHANGED` is most of them ([DESIGN.md, "Fingerprints"](https://github.com/jrobhoward/kripke/blob/HEAD/docs/DESIGN.md#fingerprints-more-bits-for-the-same-bytes)).
- **A compact seen set that spills to disk.** A table of kept bits in memory, written when three quarters full as sorted, Elias-Fano coded runs with a block index and a Bloom filter each, so that most lookups never touch the disk.
- **Small queued states.** A queued state is a row of indices into each variable's table of values, about 40 bytes.
- **Checkpoints at batch boundaries.** The trace log is synced and the queue written, without stopping the search for a minute ([DESIGN.md, "Checkpoints at batch boundaries"](https://github.com/jrobhoward/kripke/blob/HEAD/docs/DESIGN.md#checkpoints-at-batch-boundaries)).

What stays in memory: each variable's table of the distinct values it has taken, and the behavior graph of a run with temporal properties (ROADMAP K3).

## Why it exists

I am not an academic with a background in model checking. Kripke (to me) is a means to an end: a faster way to check some designs I occasionally work on. Since it seemed generally useful, I decided to release/publish it for general consumption.

### TLA+ and LLMs

For years I dismissed/ignored TLA+, thinking it was not worth the effort of writing a specification. Recently, LLMs changed that: An agent can write up a spec during design, or it's now practical to reverse-engineer one from existing code. The model checker verifies it (without much of a person's time) and I have more confidence in the model checker's analysis than an LLM. The two complement each other: the LLM makes specifications cheap to write, and the checker doesn't take anything on trust.

It's a chance to be more disciplined. If the design has a flaw (e.g. a race condition), it does not matter how well the implementation is written. Checking a design before building it is a small amount of insurance. Also, when a production problem's root cause is unclear: reverse-engineering a model from the code is now practical enough to ask whether the design itself allows the failure.

### A day was too long

In one of the specs from another of my projects, [bulkhead](https://github.com/jrobhoward/bulkhead), verification involved exhaustive runs of billions of states: one took TLC 16 hours; kripke takes about 7. The longest, 9 billion states, took kripke 34 hours; TLC, at half kripke's pace over the half hour it was timed on the same idle machine, would need about twice that.

### For "fun"

A model checker also solves puzzles. It's not going to win any prizes for being the fastest, but there are classes of puzzles/problems where it is appropriate.

Write the rules as the next-state relation and "not solved" as an invariant, and the counterexample is the solution, the shortest one when the search is breadth-first. The [tutorials](https://github.com/jrobhoward/kripke/tree/HEAD/docs/tutorials) build three, each with a small front end, `kripke-puzzle`, that turns a puzzle into a model and the counterexample back into an answer:

- **[A Sudoku](https://github.com/jrobhoward/kripke/blob/HEAD/docs/tutorials/sudoku.md)**, solved and shown to have only one solution.
- **[A cube](https://github.com/jrobhoward/kripke/blob/HEAD/docs/tutorials/cube.md)**, solved in the fewest turns.
- **[The Towers of Hanoi](https://github.com/jrobhoward/kripke/blob/HEAD/docs/tutorials/hanoi.md)**, from tlaplus/Examples' specification.

## Scope and limitations

Kripke (today) is for one machine. At home I have {a workstation, a laptop and a Raspberry Pi}, with no spec the workstation cannot run, so there is no distributed mode. Also out of scope:

- **The Toolbox, PlusCal translation and proofs.** TLC's translator turns PlusCal into TLA+; kripke checks the translation in the file. Proofs are skipped, as TLC skips them.
- **Symbolic checking.** That is [Apalache](https://github.com/apalache-mc/apalache)'s territory.
- **Full parity with TLC.** It is a direction, not a gate. What kripke does not support it refuses by name rather than checking less.

### Ideas, not plans

Here are some directions it could take in the future, but none of this is planned:

- **Distribution.** The search's phases leave room for one ([DESIGN.md, "Room for a distributed search"](https://github.com/jrobhoward/kripke/blob/HEAD/docs/DESIGN.md#room-for-a-distributed-search)).
- **Best-first search.** A heuristic that expands the most promising states first would reach some puzzles' answers sooner. It would give up the shortest counterexample, so it would be an option beside breadth-first, not a replacement.

## Building

Rust 1.100.0 or newer. A release is its source; kripke is installed by building it, from crates.io:

```bash
cargo install --locked kripke
kripke -help
```

or from a release's tag:

```bash
cargo install --locked --git https://github.com/jrobhoward/kripke --tag v0.9.2 kripke
```

or in a checkout:

```bash
cargo build --release
target/release/kripke -help
```

There are no binaries to download. The other `kripke-*` crates on crates.io are parts of the command, not libraries: their interfaces change without notice.

For long runs, `scripts/pgo.sh` builds a profile-guided binary (`target/pgo/use/release/kripke`), about 15% faster than the plain build on the models measured ([BASELINE.md, "Profile-guided builds trained on tlaplus/Examples alone"](https://github.com/jrobhoward/kripke/blob/HEAD/docs/BASELINE.md)). It needs a checkout of tlaplus/Examples to profile, and `rustup component add llvm-tools` (`scripts/pgo.sh --help`).

### Platforms

| Platform | How it is checked |
| --- | --- |
| Linux, x86-64 | developed and measured here; CI |
| Linux, aarch64 | CI |
| macOS on Apple Silicon | CI (ROADMAP B1) |
| Windows, x86-64 | CI, and by hand on Windows 11 (ROADMAP B1) |
| FreeBSD, Linux on a Raspberry Pi | by hand, `scripts/remote-check.sh` (ROADMAP B2) |

## Usage

`kripke -help` lists every option. Options TLC has keep TLC's spelling and meaning; an option kripke does not support is refused, not ignored.

### From a script or an agent

Without `-tui`, kripke prints TLC's messages on stdout and exits with TLC's statuses, so a script or an AI agent written for TLC runs unchanged with `kripke` in its place:

```bash
kripke -workers auto -deadlock -config X.cfg X.tla > X.out
echo $?
grep -E 'is violated|No error has been found|distinct states found' X.out
```

The output is plain text: no colors, no cursor movement, a progress line a minute. A counterexample is printed as TLC prints it. The first line is `kripke 0.9.0`, and there are no `Parsing file` lines.

| Exit status | Meaning |
| --- | --- |
| 0 | no error found, or every `-reach` goal reached |
| 1 | `-userFile`'s file cannot be made |
| 2 | a command line kripke cannot run |
| 10 | an `ASSUME` or `POSTCONDITION` is false, or could not be evaluated |
| 11 | deadlock |
| 12 | an invariant is violated, or a temporal property by a behavior the search itself finds, before the check at its end |
| 13 | an action or temporal property is violated |
| 14 | an `Assert` is false (in an `ASSUME`: 10; in an invariant past the initial states: 76; as TLC) |
| 75 | an evaluation error in the specification |
| 76 | an invariant cannot be evaluated past the initial states |
| 150 | the specification cannot be read or does not parse |
| 151 | the configuration cannot be read, does not parse, names a definition the specification lacks, or no initial predicate |
| 255 | the run was stopped or failed, or an action property or the liveness check cannot be evaluated |

`-result FILE` writes the result as JSON as well, so the verdict, counts and counterexample need no parsing of the log:

```bash
kripke -workers auto -result X.json -config X.cfg X.tla > X.out
```

<details>
<summary>The JSON result</summary>

```json
{
  "kripke": "0.9.3",
  "spec": "X.tla",
  "config": "X.cfg",
  "verdict": "invariant_violated",
  "name": "TypeOK",
  "message": null,
  "initial": 1,
  "generated": 4632,
  "distinct": 4632,
  "left_on_queue": 0,
  "depth": 52,
  "trace_length": 52,
  "trace": [
    {
      "number": 1,
      "label": "<Initial predicate>",
      "action": "Initial predicate",
      "module": null,
      "location": null,
      "alias": null,
      "variables": [{ "name": "x", "tla": "0", "json": 0 }]
    },
    {
      "number": 2,
      "label": "<Next line 13, col 9 to line 13, col 39 of module X>",
      "action": "Next",
      "module": "X",
      "location": { "line": 13, "column": 9, "end_line": 13, "end_column": 39 },
      "alias": null,
      "variables": [{ "name": "x", "tla": "1", "json": 1 }]
    }
  ],
  "lasso": null,
  "seconds": 9.1,
  "workers": 16,
  "cpus": 16,
  "fingerprint_bits": 128,
  "fingerprint_seed": 0,
  "collision_optimistic": 2.4e-38,
  "reached_digest": "276b02108da65b74721b3a74f404711d",
  "goals": [],
  "goal_traces": [],
  "simulation": null
}
```

`verdict` is one of `pass`, `goals_reached`, `invariant_violated`, `invariant_violated_initial`, `action_property_violated`, `property_violated_initial`, `temporal_violated`, `temporal_prefix_violated`, `deadlock`, `assumption_false`, `assumption_failed`, `postcondition_false`, `postcondition_failed`, `evaluation_error`, `stopped` or `failed`; `name` is what was violated.

`trace` is the counterexample, empty when there is none (shortened above): each state with TLC's label, the label's action, module and location, and its variables in TLC's order. A variable's `tla` is its value as TLC prints it; `json` is the same value as JSON, so that a caller need not parse TLA+:

| TLA+ value | `json` |
| --- | --- |
| `TRUE`, `42`, `"text"` | `true`, `42`, `"text"` |
| a tuple or sequence `<<1, 2>>` | `[1, 2]` |
| a record `[kind \|-> "beat", e \|-> 1]` | `{"kind": "beat", "e": 1}` |
| a set `{1, 2}` or `1..2` | `{"#set": [1, 2]}` |
| any other function `(a :> 2 @@ b :> 3)` | `{"#function": [[{"#model": "a"}, 2], [{"#model": "b"}, 3]]}` |
| a model value `a` | `{"#model": "a"}` |
| a set kept as a description (`SUBSET S`), an interval of more than 65,536 | `{"#tla": "SUBSET {1, 2}"}` |

For a liveness counterexample `lasso` says how the cycle closes: `back_to`, the number of the state the last one steps to, with that step's `label` and `action`, or `stuttering`. With `-reach`, `goal_traces` has each goal's `name` and its `trace`, `null` when it was not reached.

</details>

### At a terminal

`-tui` replaces the progress lines with the view in the screenshot above:

```bash
kripke -tui -workers auto -checkpoint 30 -metadir runs/x -config X.cfg X.tla
```

`q` or Ctrl-C, then `q` again, stops the search at the next batch boundary and writes a checkpoint there, unless `-checkpoint 0` turned checkpoints off; `-recover` goes on from the stop. At the result, `q`, Enter or Esc closes the view. The full output, the plain run's line for line, is written to `kripke.out` in the run's directory as the run goes, and stdout gets a short summary once the view closes. Exit statuses and `-result` are the same. Without a terminal `-tui` prints TLC's messages as a plain run does. `NO_COLOR` draws it without colors.

### Long runs, simulation, reachability

```bash
kripke -workers 12 -deadlock -checkpoint 30 -metadir runs/x -config X.cfg X.tla
kripke -recover runs/x -workers 16 -deadlock -config X.cfg X.tla
kripke -simulate num=3000000 -depth 80 -deadlock -config X.cfg X.tla
kripke -reach Elected,~Quorum -config X.cfg X.tla
```

- **Stopping a long run:** Ctrl-C, or SIGINT or SIGTERM from a script (`timeout --signal=INT`), stops a run that writes checkpoints at its next batch boundary, with a checkpoint there and exit status 255. A second signal ends it at once. With `-checkpoint 0` the signal kills the run, as it does TLC.
- **Checkpoints** are kripke's own format: TLC cannot recover one, nor kripke TLC's. `-recover` refuses a checkpoint whose specification, configuration, `-fp` or `-deadlock` changed; the number of workers may change. A later release of kripke goes on from an earlier one's checkpoint unless the files' format or what a run finds changed between them, which the refusal then says ([DESIGN.md, "What a release keeps"](https://github.com/jrobhoward/kripke/blob/HEAD/docs/DESIGN.md#what-a-release-keeps)).
- **`-simulate num=N`** runs N traces in all, rather than N on each worker as TLC does, so the counts and counterexample are the same at any worker count.
- **`-reach P,~Q`** reports the shortest behavior to each of several state predicates in one search.
- **`-fpmem F`** is the share of physical memory the set of seen states takes before it goes to `-metadir` (0.25 by default, as TLC's).
- **`-queuemem MB`** is how many megabytes of waiting states a level keeps in memory before the rest go to `-metadir` (1,024 by default).

### Reading specifications

Kripke reads modules with its own front end; Java is not needed. It refuses by name the little it does not read yet: subexpression names with arguments or selectors other than a number, `:` or a label (`A(x)!1`, `Op!<<`), and an unnamed `INSTANCE` in a `LET`.

- **`KRIPKE_TLA_LIBRARY`** names directories of further modules, separated as in `PATH`, as TLC's `TLA-Library` does: the TLAPS library, or CommunityModules' `.tla` files unpacked.
- **`KRIPKE_SANY_JAR`** names `tla2tools.jar`, to read modules through SANY instead, which needs Java (`KRIPKE_JAVA` names another `java`).
- **`-xml FILE`** reads a SANY export made beforehand.

## Contributing

I intend to maintain kripke, but have no plans to widen its scope. What would help most:

- **A specification that TLC checks and kripke does not.** It is refused, it crashes, or it gives another verdict, count or counterexample. Open an issue with the `.tla` and `.cfg` files (or a smaller one that shows the same thing), the command line, and TLC's output beside kripke's. Disagreements with TLC are treated as bugs until their cause is found.
- **A crash or a wrong result** of any kind, with the same details where possible.
- **Bug fixes and dependency updates.**

Kripke should build and run on Linux, macOS and Windows, and on FreeBSD. I don't plan to support all operating systems or architectures (e.g. RISC-V). A change for one is welcome if it comes with a way to keep it working: a CI job, or someone who runs it and reports breaks.

If kripke gets used and there is real interest in a larger feature (e.g. distribution), open a feature request or vote for an existing one with a reaction. I'm not saying I'll "never" expand the project scope; just that I don't have a need for anything else/additional today.

[CLAUDE.md](https://github.com/jrobhoward/kripke/blob/HEAD/CLAUDE.md) has the repository's layout, conventions and Definition of Done, for people and agents alike.

## Documents

| File | Holds |
| --- | --- |
| [docs/DESIGN.md](https://github.com/jrobhoward/kripke/blob/HEAD/docs/DESIGN.md) | Goals, architecture, decisions, improvements over TLC, differences from TLC, risks |
| [docs/SUPPORT.md](https://github.com/jrobhoward/kripke/blob/HEAD/docs/SUPPORT.md) | What kripke checks, what it refuses, and where its output is not TLC's |
| [docs/ROADMAP.md](https://github.com/jrobhoward/kripke/blob/HEAD/docs/ROADMAP.md) | The plan: open work by priority, test suites, open decisions |
| [docs/REFERENCES.md](https://github.com/jrobhoward/kripke/blob/HEAD/docs/REFERENCES.md) | Other model checkers read as references or run as oracles, and the rules for each |
| [docs/BASELINE.md](https://github.com/jrobhoward/kripke/blob/HEAD/docs/BASELINE.md) | Measured runs of TLC, kripke and manyan on the 16-core machine |
| [docs/tutorials/](https://github.com/jrobhoward/kripke/tree/HEAD/docs/tutorials) | Puzzles built step by step: Sudoku, a cube, the Towers of Hanoi |
| [examples/](https://github.com/jrobhoward/kripke/blob/HEAD/examples/README.md) | The tutorials' specifications and their front end, `kripke-puzzle` |
| [CHANGELOG.md](https://github.com/jrobhoward/kripke/blob/HEAD/CHANGELOG.md) | What changed |
| [CONTRIBUTING.md](https://github.com/jrobhoward/kripke/blob/HEAD/CONTRIBUTING.md) | What a report or a change needs |
| [SECURITY.md](https://github.com/jrobhoward/kripke/blob/HEAD/SECURITY.md) | What a specification can do, and where a vulnerability is reported |
| [CLAUDE.md](https://github.com/jrobhoward/kripke/blob/HEAD/CLAUDE.md) | Repository layout, conventions and the Definition of Done |

## License

MIT OR Apache-2.0.
