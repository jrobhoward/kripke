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
| `specs` | `tests/specs/` in this repository: small models written for one feature each (`Counter`, `Shapes`); `scripts/sany-fixtures.sh` writes their SANY exports for kripke-sany's tests | F1 |
| `bulkhead` | a bulkhead checkout's `docs/tla/` and `spikes/s12`, `s16`, `s20`, named by `KRIPKE_CORPUS_BULKHEAD` (not copied); tests that read it skip, saying so, when it is unset; `corpus/bulkhead.toml` is its manifest for `kripke-oracle` (129 models) | C1, O1b |
| `examples` | a checkout of [tlaplus/Examples](https://github.com/tlaplus/Examples), with its manifest of TLC's results | phase 5 |

## Phase 1: safety on SANY's tree

Where it stands (2026-11-22, `kripke-oracle compare` of the `kripke` binary with TLC 2026.02.28 at one worker): 36 bulkhead configurations give TLC's verdict, distinct states and depth (layer 1 and spike S16's safety configurations, L2_Vacuity, the DR and spike S20 vacuity configurations, and spike S12's eight that finish within a minute, under `SYMMETRY`); the four layer-1 liveness configurations are refused (`PROPERTY Available`, phase 3); the rest have no TLC result within the time limit yet (O1b).

Exit: every safety configuration in `bulkhead` that TLC finishes in under 10 minutes gives TLC's verdict, violated name, distinct states and depth, at 1 and at 12 workers; `L2_Crashes_Fixed1` timed against TLC on the idle 16-core machine (BASELINE.md).

- **O1b TLC's records for the bulkhead corpus** (S, machine time). `kripke-oracle run --corpus corpus/bulkhead.toml --workers 1 --timeout 600` on the idle 16-core machine, then the same at `--workers 12`, so phase 1's exit has TLC's results for every configuration under 10 minutes and a timeout record for the rest. Twelve (L1 and S16, 1 worker) are recorded so far, all matching VERIFICATION.md's counts.
- **O2 Manyan as a second oracle** (S). `kripke-oracle`'s `oracle` module runs manyan (REFERENCES.md, version in use) as it runs TLC: manyan prints TLC's messages and counts with one worker, reads the `.tla` files with its own parser, and refuses checkpoints. It gave TLC's counts on `DrR_Vac_Failback` and `DrF_Vac_Leased`; a second opinion where kripke and TLC disagree.
- **E2 The rest of the language** (M). In `kripke-eval`: unbounded quantifiers and `CHOOSE` (refused now), `ENABLED`, `ACTION_CONSTRAINT`, operator definitions with arguments in the configuration (`F(a) = v`), module-scoped configuration entries, string `\o`, `ToString`, and lazy functions (`[x \in Nat |-> e]` as a value). Each refused now with a message naming it.
- **E3b Evaluator speed, continued** (M). Manyan checks `DrF_Vac_Leased` on one worker in 29.5 s to kripke's 64.5 (BASELINE.md, "Manyan"). The same profile grouping on both put kripke behind in three places. Fingerprints are done (10.0 s against manyan's 1.3, now 3.9: each value in the queue's tables keeps its hash, so an expanded state is no longer encoded again; BASELINE.md, "Fingerprints from the queue's tables"); hash sums kept in each set and function, as manyan's, would take the rest and change `Value`. A first pass at evaluation is done (BASELINE.md, "Evaluator frames and results"): frames on one vector per evaluation instead of a reference-counted allocation each, an action's frames read in place, a 24-byte result from `eval` instead of 64 (errors boxed), the common built-in operators apart from the rest (the frame of each `builtin` call 424 bytes instead of 4,296), and values built in one allocation where they went through a vector; 3% on `DrF_Vac_Leased`, 4% on `DrR_Vac_Failback`, on one worker. Counted on `DrF_Vac_Leased`: 127 million frames pushed and 173 million lookups, each walking 1.4 frames on average, so parameters resolved to slots would save little. What is left, in order of the time each may save: allocation, freeing and reference counts (manyan allocates a state's temporaries from an arena reset after each state, and its values have no atomic counts); successor states built and dropped whole although a third are already seen; dispatch over the semantic tree, which only compiling it (E4) removes. Measured against the rows before, with the counts unchanged.
- **E5 Values in an arena** (L; next after phase 2's exit run). Where kripke stands against manyan after E3b and K3c (BASELINE.md, "Manyan" and the rows after): 1.9 times manyan's time on one worker on `DrF_Vac_Leased` (55.5 s against 29.5), 2.4 times on 12 and 16 workers, 2.0 and 2.4 times on `DrR_Vac_Failback`. Most of the gap is values: `Arc`-shared trees, an allocation each and an atomic count at each clone and drop, against manyan's arena of a state's temporaries reset after each state, hash sums kept in values, and forked workers that share no counts. Each worker evaluates a state's temporaries into an arena of its own, freed at once after the state, and only a new distinct value of a variable is copied out, into the queue's tables, which already hold every value a queued state needs; constants stay shared, read-only (DESIGN.md, "Values in arenas": references into `bumpalo` arenas, not handles). A rewrite of `kripke-value`, the evaluator and the search's use of values, in one change, since the value type is in every signature; then the per-thread copies of constants and tables' values go. Expected to take the gap on one worker to about 1.3 to 1.5 times, and to narrow it on many workers, where shared counts move cache lines between cores; measured against the rows before. The rest of the gap is the tree walk itself, which only compiling the specification (E4) removes, and what kripke keeps on purpose: 128-bit fingerprints, one worker's results at any number of workers, and the disk tiers.
- **E4 Profile-guided optimization** (S). The release binary built from a profile of its own runs (rustc's `-Cprofile-generate` and `-Cprofile-use`, `llvm-profdata` from the `llvm-tools` component, or `cargo-pgo`), trained on `tests/specs` and a few bulkhead configurations; a `scripts/` step, not a change to the code. Manyan's README reports 10 to 25% from its PGO build; built here with GCC 13 it gave 3% on `DrF_Vac_Leased` and nothing on `DrR_Vac_Failback`. Kept only if it pays on both, measured. Manyan's `make` trains on its conformance suite, not on the model checked, and its `docs/optimizations.md` reports training on its benchmark specifications gains about as much. Two follow-ons:
  - **A profile of the model being checked.** First measured: a build trained on the corpus against one trained on `DrF_Vac_Leased`, each timed on `DrF_Vac_Leased` and `DrR_Vac_Failback`. Only if the model's own profile is clearly faster: a run that starts instrumented, writes its first checkpoint, rebuilds with that run's profile and continues with `-recover` (recovery compares the package version, so a rebuild of the same commit recovers). Costs to weigh: LLVM's counters are not atomic, so the instrumented phase is slow on many workers; a rebuild takes minutes and needs `llvm-tools` beside cargo; a binary that runs cargo has more ways to fail.
  - **Compiling the specification.** Each action, invariant and operator translated to Rust and compiled for the model, in place of evaluating the semantic tree; the evaluator kept as the reference and for what the translation does not cover. A larger change than PGO, with a larger possible gain on evaluation (25.5 s of `DrF_Vac_Leased` on one worker, BASELINE.md); not before E3b's evaluator work is measured.

## Phase 2: long runs

Where it stands (2026-11-24): the exit is met. `DrF_Apart_Site1_Link` finished on the 16-core machine on 16 workers, killed once 3 h 05 min in and recovered, with TLC's counts exactly (5,786,226,695 distinct, 9,790,461,065 generated, depth 392): 7 h 05 min against TLC's 16 h 02 min, 23.8 GB peak memory, 182 GB peak disk (BASELINE.md, "Phase 2's exit run"). What is left in this phase is not needed for it. E5 is next.

Exit: `DrF_Apart_Site1_Link` (5.79 billion states, TLC 16 h 02 min on 12 workers) finishes on the 16-core machine, killed once and recovered, with TLC's distinct count; time, peak memory and peak disk in BASELINE.md beside TLC's.

- **K2c Scaling, continued** (S). After K2b `DrF_Vac_Leased` runs 6.9 times as fast on 12 workers as on one and 8.4 on 16, using 937% of 12 cores, its parallel work taking 1.35 times one worker's CPU (BASELINE.md, "Workers, continued"). What is left: expanding a state on the thread that made it, so its values stay in that core's cache; the in-order phase's fingerprint inserts moved to the workers with S1's lock-free table; a profile of a bulkhead run at 16 workers first.
- **K3 Disk tier** (L). K3a, the queue as collapse indices in memory, K3c, the fingerprint store, and K3d, the trace log on disk, are done (DESIGN.md, "States in the queue are small" and "Checkpoints at batch boundaries"). What `DrF_Apart_Site1_Link` would hold in memory without the rest, by kripke's layout: the set of seen fingerprints, about 23 bytes a state, 132 GB; the queue at TLC's 38.5 million queued states, about 40 bytes a state as rows, 1.5 GB. What is left, in this order:
  - **K3c The fingerprint store** (done, 2026-11-23; DESIGN.md, "Fingerprints"): whole fingerprints in a `HashSet` while few, then a table of 2^b 8-byte slots sized by `-fpmem` (TLC's meaning: a share of physical memory, 0.25 by default), written at three quarters full to the run's directory as a sorted run of (b + 55)-bit keys, with an index entry a block of 1,024 and a Bloom filter a run in memory. Phase 1 looks successors up on the workers, on disk too; phase 2 inserts in TLC's order. Measured first (BASELINE.md, "Fingerprint store"): on `L2_Crashes_Fixed1`, 289 million states, a table of 2^26 entries written out whole would leave 8.4% of duplicates (3% of states generated) on disk, so lookups suffice and no merge is needed. What is left: runs coded with Elias-Fano (8.2 bytes a key at 5.8 billion, against 11 now); runs merged when there are many, since each adds a Bloom filter's false positives; the table before last kept in memory as a second generation (duplicates' originals are mostly from the last 2^20 to 2^24 states found, so this would leave about a third as many on disk); checkpoints hard-linking the runs, so that recovery reads them rather than rebuilding the set from the log; the move from the `HashSet` into the table without both at full size (20.5 GB at peak on `L2_Crashes_Fixed1` with the default `-fpmem`, against 4.5 GB with a table that spills).
  - **K3b The queue on disk**: blocks of rows past `-queue-mem` compressed with zstd level 1 (S2: about 4 bytes a state) and written to `-metadir`, read back in order; how the tables grow past 10⁶ states, measured on a bulkhead run that long. Not needed for the exit's run, whose queue fits in memory as rows; for wider ones.
  - **K3d The trace log on disk** (done, 2026-11-23): 21 bytes a state (122 GB at 5.79 billion), kept in memory up to 4 million entries and then appended to `log.bin` in the run's directory, the file checkpoints already kept; read back to build a counterexample and, streamed, to rebuild the seen set on recovery. A state's place in the log is 40 bits (1.1 trillion states), where 32 placed 4.3 billion, fewer than the exit's run has (BASELINE.md, "Trace log on disk").
- **K5 Simulation** (M). `-simulate num=N`, `-depth`, `-seed`, many workers; distinct states and actions covered reported at the end.
- **K6 Several reachability goals in one search** (S). An option naming several predicates; each reported with its shortest trace or as unreachable. Checked against bulkhead's `Vac_*` configurations run one at a time.
- **K7 Reachable-set digest** (S). An order-independent digest of all fingerprints reached, in the JSON result and the final report. Checked on `DrF_Off1` against `L2_Crashes_Fixed1`.

## Phase 3: liveness

Exit: bulkhead's five liveness configurations (`L1_Crashes`, `L1_Links`, spike S16's `Crashes` and `Links`, spike S12's `Liveness`) give TLC's verdicts, and a seeded violation gives a valid lasso.

- **L1 Behaviour graph and fairness** (L). `WF` and `SF`, the behaviour graph built during the search, strongly connected components, `~>`, `<>[]`, `[]<>`.
- **L2 Tableau** (M). TLC's tableau construction for any temporal formula, so `Available == <>[]P \/ <>[]Q` and other shapes are checked rather than refused.

## Phase 4: kripke's own parser

Exit: kripke's front end and SANY's XML give the same semantic tree for every module in `bulkhead` and `examples`.

- **P1 Parser and semantic analysis** (L). `kripke-syntax`: lexer, parser for TLA+ 2 (REFERENCES.md: tree-sitter-tlaplus's grammar and test corpus), name resolution, `INSTANCE`, level checking, SANY's errors where practical. Compared through `Spec::show` with the SANY import. Declarations keep SANY's order, which is the order TLC prints a state's variables in (DESIGN.md), so the parser must reproduce it.
- **P2 Fuzzing** (S). `fuzz/` as its own workspace (cargo-fuzz, nightly), as in bulkhead: targets for the parser, the configuration reader (`kripke_cfg::parse` never panics; what parses prints back to text that parses the same) and the XML reader; a nightly CI job.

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
