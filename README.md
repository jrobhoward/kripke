# kripke

A TLA+ model checker in Rust, for model checking on one machine. It reads the same `.tla` and `.cfg` files as TLC, takes TLC's command line and prints TLC's messages, and is built for runs of billions of states: about twice TLC's pace on the runs measured so far, a set of seen states and a trace log that go to disk, checkpoints, and fingerprints wide enough that a run need not be repeated with another seed.

## Status

Version 0.1.0, begun 2026-11-22. Not released; the results below are what has been compared with TLC so far.

- **Checked:** invariants, `[][A]_v` properties, constraints, deadlock, `SYMMETRY`, `VIEW`, `ALIAS`, `ASSUME`, `POSTCONDITION`, and temporal properties (`[]`, `<>`, `~>`, `WF`, `SF`) under the specification's fairness. `-simulate` checks random traces, temporal properties on each.
- **Against TLC:** on 36 configurations of bulkhead's models (the project kripke was first written for) its output is TLC's, strings ordered as TLC orders them. On tlaplus/Examples, 161 of the 191 exhaustive models give the results their manifests record within 3 minutes on 8 workers (2026-11-25); the rest take TLC 3 minutes or more, or use an operator kripke refuses.
- **Long runs:** `-checkpoint`, `-metadir` and `-recover` resume a run with its uninterrupted results. The longest run so far is 5.79 billion distinct states, killed and recovered midway, with TLC's counts ([docs/BASELINE.md](docs/BASELINE.md), "Phase 2's exit run").
- **Refused, not skipped:** an option, operator or temporal formula kripke does not support is an error that names it. [docs/ROADMAP.md](docs/ROADMAP.md) has what is left, and [docs/DESIGN.md](docs/DESIGN.md), "Differences from TLC", what differs on purpose.

## Kripke, TLC and manyan

Three checkers for the same specifications. [TLC](https://github.com/tlaplus/tlaplus) is the reference implementation, in Java. [manyan](https://github.com/soasme/manyan) is an independent checker in C11. Kripke uses both as oracles ([docs/REFERENCES.md](docs/REFERENCES.md)).

| | TLC | manyan | kripke |
| --- | --- | --- | --- |
| Language, runtime | Java, needs a JVM | C11, no runtime | Rust, no runtime |
| Standing | the reference: its answer defines a correct one | independent, tested against TLC 1.8.0 | independent, tested against TLC 2026.02.28 |
| TLA+ covered | all that TLC defines | most; reals, `\AA` and `\EE` give TLC's errors | what the two corpora use; the rest is refused by name |
| Fingerprints | 64 bits | 64 bits (0.16.1, as measured) | 128 bits in memory, 85 kept at 2³⁰ table slots |
| Past memory | queue, trace and fingerprints on disk | none documented: states are kept in memory | fingerprints and trace log on disk; the queue in memory, about 40 bytes a state |
| Checkpoints | yes; the search pauses about a minute for each on a long run | no, by decision | yes; 0.17 s at 1.7 million states; inputs' digests checked on `-recover` |
| Several machines | yes (distributed mode) | no | no, by decision |
| Workers | threads; counts after a violation depend on timing | forked processes, merged in one worker's order | threads; every result is one worker's at any count |
| Liveness, simulation | yes | yes; simulation draws TLC's behaviors from the same seed | yes; simulation's traces are its own |
| Tooling | Toolbox, VS Code extension, coverage, trace specifications | `-lint`, `-fmt`, a C API, WebAssembly, an experimental symbolic mode | `-result` JSON, `-reach`, `-tui`, a digest of the reachable set |

Manyan's column is from its README, manual and `docs/optimizations.md` as read on 2026-11-25, except the fingerprint width, which is from the 0.16.1 build run here.

### Measured

All on one machine (AMD Ryzen Threadripper 1950X, 16 cores, 62 GB, NVMe; [docs/BASELINE.md](docs/BASELINE.md) has every row with its date and load). All three gave the same verdict on each model, and the same counts wherever the search does not stop early at many workers.

| Model | Workers | TLC | manyan | kripke |
| --- | --- | --- | --- | --- |
| `DrF_Vac_Leased` (bulkhead) | 1 | 68.95 s, 8.51 GB | 29.64 s, 211 MB | 37.25 s, 211 MB |
| `DrF_Vac_Leased` | 16 | 11.85 s, 8.35 GB | 2.23 s, 262 MB | 3.03 s, 364 MB |
| `L2_Crashes_Fixed1`, 289 million distinct states | 16 | 31 min 23 s, 15.43 GB | 6 min 59 s, 31.50 GB | 8 min 20 s, 19.80 GB |
| `DrF_Apart_Site1_Link`, 5.79 billion distinct states | 12 (TLC), 16 (kripke) | 16 h 02 min | not run | 7 h 05 min, a kill and a recovery included |

The first three rows are one session on the idle machine (2026-11-26, the profile-guided builds of kripke and manyan, medians of three runs on `DrF_Vac_Leased`); TLC at 16 workers stops at the violation when a worker reports it, so its time there is to that point. The last row is two runs on a shared machine. On the 5.79 billion state run kripke found 2.2 times as many distinct states a minute as TLC at the same point of the search, on 16 workers to TLC's 12. TLC's estimate of a fingerprint collision on that run was 1.3, kripke's 4.3 × 10⁻⁷. Kripke's disk use peaked at 182 GB, most of it the trace log at 21 bytes a state.

### Which to use

- **TLC** when the answer has to be the reference's, when a specification uses a part of TLA+ or an option the others refuse, when the check is spread over several machines, or when the Toolbox or the VS Code extension drives it. A result of kripke's or manyan's that matters is worth confirming with TLC where TLC can finish the run.
- **Manyan** when speed matters most and the state space fits in memory: it was the fastest of the three on every model timed here (about 1.2 to 1.4 times kripke's pace on `DrF_Vac_Leased` and `L2_Crashes_Fixed1`), and uses the least memory on small models, though the most of the three on `L2_Crashes_Fixed1` (31.5 GB to kripke's 19.8 and TLC's 15.4). It has no checkpoints and documents no disk tier, and its fingerprints are TLC's width.
- **Kripke** for the runs between: state spaces of hundreds of millions to billions of states that outgrow memory and last hours, at about twice TLC's pace, with checkpoints that cost little, a collision estimate small enough to trust one run, and the same counts and counterexample at any number of workers. It is the youngest of the three and has been compared with TLC on two corpora only.

## Building

Rust 1.100.0 or newer.

```bash
cargo build --release
target/release/kripke -help
```

For long runs, `scripts/pgo.sh` builds a binary from profiles of kripke's own runs on tlaplus/Examples and bulkhead, 10 to 12% faster on bulkhead's models (BASELINE.md, "Profile-guided optimization"); it needs both checkouts and `rustup component add llvm-tools` (`scripts/pgo.sh --help`).

Linux on x86-64 is where kripke is developed and measured. CI builds and tests Linux on x86-64 and aarch64; its macOS and Windows jobs are written and have not run yet (ROADMAP B1). FreeBSD and Linux on a Raspberry Pi are checked by hand: `scripts/remote-check.sh TARGET` copies the tree to an ssh destination, builds it, runs the tests and a search of a million states there (`scripts/remote-check.sh --help`).

## Reading specifications

Kripke reads modules with its own front end, which gives the semantic tree that SANY, TLC's parser, gives on every module of tlaplus/Examples and bulkhead. Java is not needed. It refuses by name what it does not read yet: subexpression names with arguments or selectors other than a number, `:` or a label (`A(x)!1`, `Op!<<`).

- **`KRIPKE_TLA_LIBRARY`** names directories of further modules, separated as in `PATH`, as TLC's `TLA-Library` does: the TLAPS library, or CommunityModules' `.tla` files unpacked.
- **`KRIPKE_SANY_JAR`** names `tla2tools.jar`, to read modules through SANY instead, which needs Java (`KRIPKE_JAVA` names another `java`).
- **`-xml FILE`** reads a SANY export made beforehand.

## Usage

`kripke -help` lists every option. TLC's keep TLC's spelling and meaning; an option kripke does not support is refused, not ignored.

### From a script or an agent: TLC's output

Without `-tui`, kripke prints TLC's messages on stdout and exits with TLC's statuses, so a script or an AI agent written for `java -jar tla2tools.jar` runs unchanged with `kripke` in its place, and whatever reads a TLC log reads kripke's:

```bash
kripke -workers auto -deadlock -config X.cfg X.tla > X.out
echo $?
grep -E 'is violated|No error has been found|distinct states found' X.out
```

The output is plain text: no colours, no cursor movement, a progress line a minute. A counterexample is printed as TLC prints it (`State 1: <Initial predicate>`, `State 2: <Next line 13, col 9 to line 13, col 39 of module X>`, each state's variables as `/\ x = 1`). What differs from TLC's text is in DESIGN.md, "Differences from TLC": the first line is `kripke 0.1.0`, times are UTC, and there are no `Parsing file` lines.

| Exit status | Meaning |
| --- | --- |
| 0 | no error found, or every `-reach` goal reached |
| 10 | an `ASSUME` or `POSTCONDITION` is false, or could not be evaluated |
| 11 | deadlock |
| 12 | an invariant is violated |
| 13 | an action or temporal property is violated |
| 14 | an `Assert` is false (in an `ASSUME`: 10, as TLC) |
| 75 | an evaluation error in the specification |
| 255 | the run was stopped or failed |

### From a script or an agent: the JSON result

`-result FILE` writes the run's result as JSON as well, so that the verdict and the counts need no parsing of the log:

```bash
kripke -workers auto -result X.json -config X.cfg X.tla > X.out
```

```json
{
  "kripke": "0.1.0",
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

### At a terminal: the view

`-tui` replaces the progress lines with a view of the search: the pace, the queue, the levels, memory and disk, then the result and its counterexample.

```bash
kripke -tui -workers auto -checkpoint 30 -metadir runs/x -config X.cfg X.tla
```

`q` or Ctrl-C, then `q` again, stops the search at the next batch boundary and, unless `-checkpoint 0` turned checkpoints off, writes a checkpoint there; the output says where it is, and `-recover` goes on from the stop. At the result, `q`, Enter or Esc closes the view. The full output, the plain run's line for line, is written to `kripke.out` in the run's directory as the run goes, and stdout gets a short summary once the view closes. Exit statuses and `-result` are the same. Without a terminal (a pipe, a script) `-tui` prints TLC's messages as a plain run does. `NO_COLOR` draws it without colours.

### Long runs, simulation, reachability

```bash
kripke -workers 12 -deadlock -checkpoint 30 -metadir runs/x -config X.cfg X.tla
kripke -recover runs/x -workers 16 -deadlock -config X.cfg X.tla
kripke -simulate num=3000000 -depth 80 -deadlock -config X.cfg X.tla
kripke -reach Elected,~Quorum -config X.cfg X.tla
```

- **Stopping a long run:** Ctrl-C, or SIGINT or SIGTERM from a script (`timeout --signal=INT`), stops a run that writes checkpoints at its next batch boundary, with a checkpoint of there, a line saying where it is and exit status 255; `-recover` goes on from the stop. A second signal ends it at once. With `-checkpoint 0` the signal kills the run, as it does TLC.
- **Checkpoints** are kripke's own format: TLC cannot recover one, nor kripke TLC's. `-recover` refuses a checkpoint whose specification, configuration or `-fp` changed; the number of workers may change.
- **`-simulate num=N`** runs N traces in all rather than N on each worker (DESIGN.md, "Differences from TLC").
- **`-reach P,~Q`** reports the shortest behavior to each of several state predicates in one search.
- **`-fpmem F`** is the share of physical memory the set of seen states takes before it goes to `-metadir` (0.25 by default, as TLC's).

## Documents

| File | Holds |
| --- | --- |
| [docs/DESIGN.md](docs/DESIGN.md) | Goals, architecture, decisions, improvements over TLC, differences from TLC, risks |
| [docs/ROADMAP.md](docs/ROADMAP.md) | The plan: sections by priority, items, corpora, open decisions |
| [docs/REFERENCES.md](docs/REFERENCES.md) | Other model checkers read as references or run as oracles, and the rules for each |
| [docs/BASELINE.md](docs/BASELINE.md) | TLC's measured runs on the 16-core machine, and kripke's and manyan's beside them |
| [docs/tutorials/](docs/tutorials/) | Examples built step by step: [a Sudoku solved by model checking](docs/tutorials/sudoku.md), [a cube solved in the fewest turns](docs/tutorials/cube.md), [the Towers of Hanoi from an existing specification](docs/tutorials/hanoi.md) |
| [examples/](examples/README.md) | The examples' specifications and their front end, `kripke-puzzle` |
| [CHANGELOG.md](CHANGELOG.md) | What changed |
| [CLAUDE.md](CLAUDE.md) | Repository layout, conventions and the Definition of Done |

## Licence

MIT OR Apache-2.0.
