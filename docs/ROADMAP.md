# Kripke: Roadmap

2026-11-22 · Companion to [DESIGN.md](DESIGN.md)

The single plan for remaining work: what is left, in what order, and which part of the code each piece touches. Finished work is not tracked here: [CHANGELOG.md](../CHANGELOG.md) records what landed and DESIGN.md why.

## How to use this plan

- **Phases** run in order. Items inside a phase can run in parallel unless one names another. An item found while working on another goes into the phase where it fits, not into the current change.
- **Finishing an item** removes it from this file, adds a CHANGELOG entry, and updates DESIGN.md if a decision changed. A partly done item keeps only what is left.
- **Spikes come first** where an item says so: each answers its questions in `spikes/s<n>/README.md`, and the items after it are sized from its answer.
- **Oracles decide "done".** A checking feature is done when `kripke-oracle` shows TLC's results on the item's corpus (REFERENCES.md, "Rules").
- **Checks** are one command, `scripts/check.sh` (`--quick` while working); CLAUDE.md's Definition of Done lists what it runs.
- **Benchmarks** run on an idle machine, against TLC on the same machine, and land in BASELINE.md with machine and date.
- **Sizes** are relative: S = days, M = about a week, L = more than a week.

## Corpora

| Name | Where | Used from |
| --- | --- | --- |
| `specs` | `tests/specs/` in this repository: small models written for one feature each | F1 |
| `bulkhead` | a bulkhead checkout's `docs/tla/` and `spikes/s12`, `s16`, `s20` (path given to the harness, not copied) | O1 |
| `examples` | a checkout of [tlaplus/Examples](https://github.com/tlaplus/Examples), with its manifest of TLC's results | phase 5 |

## Phase 1: safety on SANY's tree

Exit: every safety configuration in `bulkhead` that TLC finishes in under 10 minutes gives TLC's verdict, violated name, distinct states and depth, at 1 and at 12 workers; `L2_Crashes_Fixed1` timed against TLC on the idle 16-core machine (BASELINE.md).

- **O1 Oracle harness** (M). `kripke-oracle`: a corpus manifest (TOML: spec, config, options, corpus root), oracle definitions (a command template and an output reader; TLC first), a result cache keyed by oracle version and input hashes, and a comparison that reports verdict, violated name, distinct and generated states, depth and trace length. A `kripke-oracle` binary runs a corpus against an oracle and compares two result sets. Runs TLC on `bulkhead`'s fast configurations to seed the cache.
- **C1 Configuration files** (S). `kripke-cfg`: every entry TLC's grammar has, `\*` and `(* *)` comments, `<-` substitutions, model values and sets of them; errors with line and column. Fuzzed once `fuzz/` exists (P2).
- **F1 SANY's XML into the semantic tree** (L). `kripke-ir`'s types and `kripke-sany`'s reader (an XML crate on deny.toml's allow-list), for `bulkhead`'s seven specs and the standard modules they use (Naturals, Integers, Sequences, FiniteSets, TLC). Runs SANY through `java` when given a `.tla`, or reads a given XML file. Checks the export's schema version.
- **V1 Values** (M). `kripke-value`: the value kinds bulkhead's models use, TLC's equality and ordering (REFERENCES.md: TLC's `tlc2/value/impl`, tla-rs's `EVALUATION.md`), lazy sets, the canonical encoding fingerprints hash. Property tests: ordering is total and consistent with equality; encoding is injective on the generated values.
- **E1 Evaluator** (L). `kripke-eval`: constants from the configuration, initial states, successors (TLC's action splitting and enumeration order), state and action predicates, `CHOOSE`, `LET`, `CASE`, `EXCEPT` with `@`, `UNCHANGED`, the standard modules' operators, `Permutations`. Evaluation errors with locations, as values.
- **K1 Search, one worker** (M). `kripke-check` and `kripke`: BFS with invariants, `[][A]_v` properties, `CONSTRAINT`, deadlock, `SYMMETRY`; traces rebuilt from parent records; TLC's messages and exit codes (TLC's `ExitStatus`); the JSON result. An in-memory fingerprint set (a `HashSet` until S1).
- **K2 Search, many workers** (M). Level-synchronous workers; counts equal to one worker's; the first counterexample by BFS order. After S3.
- **S3 Spike: work distribution** (S). Rayon against a block queue of its own, on a synthetic level of 10⁷ states with uneven successor counts, at 1 to 16 workers.

## Phase 2: long runs

Exit: `DrF_Apart_Site1_Link` (5.79 billion states, TLC 16 h 02 min on 12 workers) finishes on the 16-core machine, killed once and recovered, with TLC's distinct count; time, peak memory and peak disk in BASELINE.md beside TLC's.

- **S1 Spike: fingerprint store** (M). The quotient table (DESIGN.md, "Fingerprints"): insert and lookup rates at 1 to 16 threads against a sharded `HashSet` of `u128`; Elias-Fano runs on disk: bytes per fingerprint and lookup cost with a sparse index and Bloom filters, at 10⁹ entries.
- **S2 Spike: state encoding** (S). Collapse compression and zstd on states dumped from `DrFailover.tla`: bytes per state against TLC's 1.4 KB (BASELINE.md), and encode and decode rates.
- **K3 Disk tier** (L). The fingerprint store from S1 and the queue from S2, spilling past `-fpmem` and `-queue-mem`; trace records on disk.
- **K4 Checkpoints and `-recover`** (M). At level boundaries, without stopping workers for longer than a level boundary takes (DESIGN.md); refused when the spec, configuration or version changed. Tested by killing a run and comparing with an uninterrupted one.
- **K5 Simulation** (M). `-simulate num=N`, `-depth`, `-seed`, many workers; distinct states and actions covered reported at the end.
- **K6 Several reachability goals in one search** (S). An option naming several predicates; each reported with its shortest trace or as unreachable. Checked against bulkhead's `Vac_*` configurations run one at a time.
- **K7 Reachable-set digest** (S). An order-independent digest of all fingerprints reached, in the JSON result and the final report. Checked on `DrF_Off1` against `L2_Crashes_Fixed1`.

## Phase 3: liveness

Exit: bulkhead's five liveness configurations (`L1_Crashes`, `L1_Links`, spike S16's `Crashes` and `Links`, spike S12's `Liveness`) give TLC's verdicts, and a seeded violation gives a valid lasso.

- **L1 Behaviour graph and fairness** (L). `WF` and `SF`, the behaviour graph built during the search, strongly connected components, `~>`, `<>[]`, `[]<>`.
- **L2 Tableau** (M). TLC's tableau construction for any temporal formula, so `Available == <>[]P \/ <>[]Q` and other shapes are checked rather than refused.

## Phase 4: kripke's own parser

Exit: kripke's front end and SANY's XML give the same semantic tree for every module in `bulkhead` and `examples`.

- **P1 Parser and semantic analysis** (L). `kripke-syntax`: lexer, parser for TLA+ 2 (REFERENCES.md: tree-sitter-tlaplus's grammar and test corpus), name resolution, `INSTANCE`, level checking, SANY's errors where practical. Compared node for node with F1's import.
- **P2 Fuzzing** (S). `fuzz/` as its own workspace (cargo-fuzz, nightly), as in bulkhead: targets for the parser, the configuration reader and the XML reader; a nightly CI job.

## Phase 5: wider TLC coverage

Exit: a recorded share of `examples`' models accepted, every accepted model matching TLC's recorded result.

- **T1 Language** (L). `INSTANCE` with substitutions, `RECURSIVE`, `LAMBDA`, `TLCGet`/`TLCSet`, `Print`, `Assert`, `VIEW`, `ALIAS`, `ACTION_CONSTRAINT`, Bags, the CommunityModules written in TLA+.
- **T2 More oracles** (S). tla-mc, tla-rs and manyan as oracles on `examples`, to sort kripke bugs from TLC quirks.

## Open decisions

- **FreeBSD.** Bulkhead treats it as a first-class platform; whether kripke does (a CI job, the cross check) is not decided. Linux on x86-64 and aarch64 is.
- **Compiling specs to native code.** Deferred until interpreter profiles exist (DESIGN.md, "An interpreter first").
- **Publishing.** The repository is private and `publish = false`; crates.io names are not reserved.

## Doc debt

None.
