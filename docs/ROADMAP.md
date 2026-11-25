# Kripke: Roadmap

2026-11-24 · Companion to [DESIGN.md](DESIGN.md)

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
| `examples` | a checkout of [tlaplus/Examples](https://github.com/tlaplus/Examples) (MIT), named by `KRIPKE_CORPUS_EXAMPLES`: 83 specifications its CI checks, each with a `manifest.json` giving each model's `mode`, `result`, `distinctStates`, `totalStates`, `stateDepth` and `runtime` as TLC found them | X1 |

## Phase 1: safety on SANY's tree

Where it stands (2026-11-24): 61 of the 129 bulkhead configurations had TLC records, all at one worker with a minute's limit, and every one TLC finished gave kripke TLC's verdict, distinct states and depth. A scan of all 129 with kripke (30 s each) refused only the five liveness configurations (L1, L2).

Exit: every safety configuration in `bulkhead` that TLC finishes in under 10 minutes gives TLC's verdict, violated name, distinct states and depth, at 1 and at 12 workers; `L2_Crashes_Fixed1` timed against TLC on the idle 16-core machine (BASELINE.md).

- **O1b TLC's records for the bulkhead corpus** (S, machine time; running). `kripke-oracle run --corpus corpus/bulkhead.toml --workers 1 --timeout 600`, then the same at `--workers 12`, so phase 1's exit has TLC's results for every configuration under 10 minutes and a timeout record for the rest; then `kripke-oracle compare` at both worker counts, and any difference explained.

## Phase 2: the examples corpus

TLC's own examples as a second corpus: a check that kripke is right on specifications it was not written against, a ranked list of what the language phase must add, and more datapoints for speed against TLC and manyan.

Exit: every `examples` model in exhaustive mode either gives the manifest's result and counts or is refused naming what it lacks, with the refusals counted by cause.

- **X1 The manifest, continued** (S). `corpus/examples.toml` reads the checkout's manifests (191 exhaustive-search models, 128 with TLC's counts) and `kripke-oracle compare --reference manifest` compares with what they record. What is left: TLC run through `kripke-oracle` on the 63 models the manifests give no counts for, with the class path the examples' CI gives it (CommunityModules, the TLAPS library, Apalache's modules), and the same library path for SANY when kripke reads them.
- **X2 The first comparison, continued** (S). Run on the 191 exhaustive models (2026-11-24, 8 workers, 3 minutes each): 68 gave the manifest's result, 108 were refused or differed, 7 ran out of time, 8 have no recorded result; every refusal counted by cause (liveness 91), which ordered phases 3 and 4, and the fixes since bring about a dozen more to the manifest's result. Two wrong results found and fixed (`SYMMETRY` by the group its permutations generate; `MCFlashWithMutex`), one stale record found (`btree.kvstore`'s depth: TLC 2026.02.28 gives 9, as kripke, against the manifest's 11). What is left: the 7 models past 3 minutes, whether size or kripke's speed (`ElevatorSafetyMedium`, phase 4's note, is one).
- **O2 Manyan as a second oracle** (S). `kripke-oracle`'s `oracle` module runs manyan (REFERENCES.md, version in use) as it runs TLC: manyan prints TLC's messages and counts with one worker, reads the `.tla` files with its own parser, and refuses checkpoints. It gave TLC's counts on `DrR_Vac_Failback` and `DrF_Vac_Leased`; a second opinion where kripke and TLC disagree, and speed datapoints on `examples`.
- **T2 More oracles** (S). tla-mc and tla-rs as oracles on `examples`, to sort kripke bugs from TLC quirks.

## Phase 3: liveness

Exit: bulkhead's five liveness configurations (`L1_Crashes`, `L1_Links`, spike S16's `Crashes` and `Links`, spike S12's `Liveness`) and `examples`' liveness models give TLC's verdicts, and a seeded violation gives a valid lasso.

Before the rest of the language: X2 found liveness properties in 91 of the 108 `examples` models kripke did not check, every other cause in five or fewer (2026-11-24). The design is DESIGN.md's "Liveness".

- **L1 Behaviour graph and fairness** (L). Properties and fairness into disjunctive normal form of always-eventually and eventually-always conditions, quantifiers expanded; the behaviour graph recorded by the search, in memory; strongly connected components after the search, checked against each disjunct; TLC's counterexample, a lasso. Covers `WF`, `SF`, `[]<>P`, `<>[]P` and disjunctions of them (bulkhead's `Available`), without a tableau. Done (2026-11-24): `WF`, `SF`, `[]<>P`, `<>[]P`, `<>P` and `[]P` of state and action predicates, with conjunctions, disjunctions, `IF` and quantifiers, constant operands evaluated as TLC does; a property's state predicates, `[]P` and `[][A]_v` conjuncts checked as TLC's implied inits, invariants and actions; the lasso nearest an initial state. Bulkhead's `L1_Crashes`, `L1_Links` and spike S16's `Crashes` and `Links` give TLC's results. Of the 98 `examples` models X2 refused for liveness (8 workers, 3 minutes each), 35 give the manifest's result (one a liveness violation), none a wrong verdict; 48 need `~>` (L2); `PrisonerLightUnknown` and `SpanTree` differ from the manifest only in depth, where TLC 2026.02.28 gives kripke's (stale records, as `btree.kvstore`); the rest are phase 4's (`TLCGet`, `RandomElement`, Bags, `POSTCONDITION`, infinite sets) or out of time (`EnvironmentController`, two hours in the manifest; `MCQuicksort`, set filters below). Not yet: the graph on disk, and checkpoints that hold it.
- **L2 Tableau** (M). TLC's tableau for the parts that need one, the product of graph and tableau, promises: `~>` (bulkhead's spike S12, and most of `examples`), `<>` and `[]` nested in them.

## Phase 4: the rest of the language

What `examples` and `bulkhead` use that kripke refuses, in the order X2's counts give; each refused now with a message naming it. Full compliance where practical: what TLC itself refuses (unbounded quantifiers over infinite sets, real numbers, action composition) is refused as TLC does.

Exit: every `examples` model in exhaustive mode without liveness properties gives TLC's result, except those using a feature this phase records as not planned, with the reason.

- **E2 Language** (L). Done from X2's first findings: SANY's library path (`KRIPKE_TLA_LIBRARY`) and its own error messages; models of assumptions alone; `\cup`, `\cap`, `\` and `UNION` with an infinite operand kept as descriptions; `SYMMETRY` by the group its permutations generate (a wrong count before); `INSTANCE` with substitutions; module-scoped configuration entries (`c <- [M] d`); standard operators copied by `LOCAL INSTANCE`; values for names the specification lacks ignored, as TLC; `ALIAS`; `VIEW` (not yet with `SYMMETRY`); declared operators replaced by actions, and assignments through parameters; specifications and named theorems through instances; `ENABLED`. What is left, in about the order X2 meets them: liveness properties (phase 3); set filters over infinite sets (`{n \in Nat : n > 0}` inside `[S -> ...]`, which needs a value holding a predicate, TLC's `SetPredValue`), which would also test membership in a filter without enumerating it (`MCQuicksort`'s `Inv` enumerates `SUBSET SUBSET (1..4)` in every state, past 3 minutes where TLC takes 5 s); `RECURSIVE` operators and `LAMBDA`; `POSTCONDITION`; `TLCGet`/`TLCSet`, `ToString`, `RandomElement`, string `\o`; `CHOOSE` TLC evaluates without a bound; operator definitions with arguments in the configuration (`F(a) = v`); lazy functions (`[x \in Nat |-> e]` as a value); Bags; the CommunityModules TLC implements in Java (`Functions`, `SequencesExt`, `FiniteSetsExt` and others), natively, as each is met. Speed where `examples` finds kripke behind TLC: `ElevatorSafetyMedium` (records in functions, quantifiers over persons and elevators) generates about 18 million states a minute on 8 workers to TLC's 45 million (2026-11-24, one run each), with or without its `ENABLED` guards, so the evaluator's own work; the share in fingerprints and the queue's encoding was 22% of a one-worker profile.

## Phase 5: kripke's own parser

Kripke without Java: SANY stays an oracle in tests, compared through the semantic tree.

Exit: kripke's front end and SANY's XML give the same semantic tree for every module in `bulkhead` and `examples`, and kripke checks both corpora without `KRIPKE_TLC_JAR`.

- **P1 Parser and semantic analysis** (L). `kripke-syntax`: lexer, parser for TLA+ 2 (REFERENCES.md: tree-sitter-tlaplus's grammar and test corpus), name resolution, `INSTANCE`, level checking, SANY's errors where practical. Compared through `Spec::show` with the SANY import. Declarations keep SANY's order, which is the order TLC prints a state's variables in (DESIGN.md), so the parser must reproduce it.
- **P2 Fuzzing** (S). `fuzz/` as its own workspace (cargo-fuzz, nightly), as in bulkhead: targets for the parser, the configuration reader (`kripke_cfg::parse` never panics; what parses prints back to text that parses the same) and the XML reader; a nightly CI job.

## Phase 6: build and interface

- **E4 Profile-guided optimization** (S). The release binary built from a profile of its own runs (rustc's `-Cprofile-generate` and `-Cprofile-use`, `llvm-profdata` from the `llvm-tools` component, or `cargo-pgo`), trained on one part of `examples` and `bulkhead` and timed on another, so that the gain is not a model's own; a `scripts/` step, not a change to the code. Manyan's README reports 10 to 25% from its PGO build; built here with GCC 13 it gave 3% on `DrF_Vac_Leased` and nothing on `DrR_Vac_Failback`. Kept only if it pays on both, measured. Manyan's `make` trains on its conformance suite, not on the model checked, and its `docs/optimizations.md` reports training on its benchmark specifications gains about as much. Two follow-ons:
  - **A profile of the model being checked.** First measured: a build trained on the corpus against one trained on `DrF_Vac_Leased`, each timed on `DrF_Vac_Leased` and `DrR_Vac_Failback`. Only if the model's own profile is clearly faster: a run that starts instrumented, writes its first checkpoint, rebuilds with that run's profile and continues with `-recover` (recovery compares the package version, so a rebuild of the same commit recovers). Costs to weigh: LLVM's counters are not atomic, so the instrumented phase is slow on many workers; a rebuild takes minutes and needs `llvm-tools` beside cargo; a binary that runs cargo has more ways to fail.
  - **Compiling the specification.** Each action, invariant and operator translated to Rust and compiled for the model, in place of evaluating the semantic tree; the evaluator kept as the reference and for what the translation does not cover. A larger change than PGO, with a larger possible gain on evaluation (25.5 s of `DrF_Vac_Leased` on one worker, BASELINE.md); not before E3b's evaluator work is measured.
- **U1 A terminal interface** (M). Behind a cargo feature, off by default, so that the default output stays TLC's: an interactive view (ratatui and crossterm, both MIT, `cargo deny` first) of the time running, whether the state space is still growing (distinct states a minute and the queue, level by level), memory and disk in use, and an estimate of the time left, labelled as an estimate (fitted to the levels so far, as the exit run's monitoring did). Fed by the search's progress events and `/proc`; the plain output and `-result` JSON unchanged.

## Later

Not needed for the phases above; taken when a measurement or a model asks for them. Performance work stops at diminishing returns: after E5 and K2c, kripke takes 1.35 times manyan's time on one worker on `DrF_Vac_Leased` and 1.46 times on 16 (BASELINE.md).

- **E3b Evaluator speed, continued** (M). Manyan checks `DrF_Vac_Leased` on one worker in 29.5 s to kripke's 64.5 (BASELINE.md, "Manyan"). The same profile grouping on both put kripke behind in three places. Fingerprints are done (10.0 s against manyan's 1.3, now 3.9: each value in the queue's tables keeps its hash, so an expanded state is no longer encoded again; BASELINE.md, "Fingerprints from the queue's tables"); hash sums kept in each set and function, as manyan's, would take the rest and change `Value`. A first pass at evaluation is done (BASELINE.md, "Evaluator frames and results"): frames on one vector per evaluation instead of a reference-counted allocation each, an action's frames read in place, a 24-byte result from `eval` instead of 64 (errors boxed), the common built-in operators apart from the rest (the frame of each `builtin` call 424 bytes instead of 4,296), and values built in one allocation where they went through a vector; 3% on `DrF_Vac_Leased`, 4% on `DrR_Vac_Failback`, on one worker. Counted on `DrF_Vac_Leased`: 127 million frames pushed and 173 million lookups, each walking 1.4 frames on average, so parameters resolved to slots would save little. Allocation, freeing and reference counts are done with values in arenas (E5; BASELINE.md, "Values in arenas": 1.35 times manyan's time on one worker on `DrF_Vac_Leased`, 1.65 times on 16). What is left, in order of the time each may save: fingerprints and the queue's encoding, about a seventh of a one-worker run of `DrF_Vac_Leased` (each changed variable of a new successor is encoded for its fingerprint and written again as a snapshot for its table's key, two passes and two hashes where one might serve); successor states built whole although a third are already seen; dispatch over the semantic tree, which only compiling it (E4) removes. Measured against the rows before, with the counts unchanged.
- **K2c Scaling, continued** (S). Phases 2 and 3 beside the next batch's phase 1 are done (BASELINE.md, "Phases 2 and 3 beside the next batch"): `DrF_Vac_Leased` runs 12.3 times as fast on 16 workers as on one (3.21 s against 39.4; manyan 13.4 times). What is left: a level's last batch still waits for its phases 2 and 3 before the next level starts, which is most of `DrR_Vac_Failback`, whose levels mostly fit in one batch (the next level's first batch could start once its rows are in); phase 1 at about 80% of one worker's time spread over 16, its loss spread over every batch rather than in the partial ones; expanding a state on the thread that made it, so its values stay in that core's cache.
- **K3 Disk tier** (L). K3a, the queue as collapse indices in memory, K3c, the fingerprint store, and K3d, the trace log on disk, are done (DESIGN.md, "States in the queue are small" and "Checkpoints at batch boundaries"). What `DrF_Apart_Site1_Link` would hold in memory without the rest, by kripke's layout: the set of seen fingerprints, about 23 bytes a state, 132 GB; the queue at TLC's 38.5 million queued states, about 40 bytes a state as rows, 1.5 GB. What is left, in this order:
  - **K3c The fingerprint store** (done, 2026-11-23; DESIGN.md, "Fingerprints"): whole fingerprints in a `HashSet` while few, then a table of 2^b 8-byte slots sized by `-fpmem` (TLC's meaning: a share of physical memory, 0.25 by default), written at three quarters full to the run's directory as a sorted run of (b + 55)-bit keys, with an index entry a block of 1,024 and a Bloom filter a run in memory. Phase 1 looks successors up on the workers, on disk too; phase 2 inserts in TLC's order. Measured first (BASELINE.md, "Fingerprint store"): on `L2_Crashes_Fixed1`, 289 million states, a table of 2^26 entries written out whole would leave 8.4% of duplicates (3% of states generated) on disk, so lookups suffice and no merge is needed. What is left: runs coded with Elias-Fano (8.2 bytes a key at 5.8 billion, against 11 now); runs merged when there are many, since each adds a Bloom filter's false positives; the table before last kept in memory as a second generation (duplicates' originals are mostly from the last 2^20 to 2^24 states found, so this would leave about a third as many on disk); checkpoints hard-linking the runs, so that recovery reads them rather than rebuilding the set from the log; the move from the `HashSet` into the table without both at full size (20.5 GB at peak on `L2_Crashes_Fixed1` with the default `-fpmem`, against 4.5 GB with a table that spills).
  - **K3b The queue on disk**: blocks of rows past `-queue-mem` compressed with zstd level 1 (S2: about 4 bytes a state) and written to `-metadir`, read back in order; how the tables grow past 10⁶ states, measured on a bulkhead run that long. Not needed for the exit's run, whose queue fits in memory as rows; for wider ones.
  - **K3d The trace log on disk** (done, 2026-11-23): 21 bytes a state (122 GB at 5.79 billion), kept in memory up to 4 million entries and then appended to `log.bin` in the run's directory, the file checkpoints already kept; read back to build a counterexample and, streamed, to rebuild the seen set on recovery. A state's place in the log is 40 bits (1.1 trillion states), where 32 placed 4.3 billion, fewer than the exit's run has (BASELINE.md, "Trace log on disk").
- **K5 Simulation** (M). `-simulate num=N`, `-depth`, `-seed`, many workers; distinct states and actions covered reported at the end.
- **K6 Several reachability goals in one search** (S). An option naming several predicates; each reported with its shortest trace or as unreachable. Checked against bulkhead's `Vac_*` configurations run one at a time.
- **K7 Reachable-set digest** (S). An order-independent digest of all fingerprints reached, in the JSON result and the final report. Checked on `DrF_Off1` against `L2_Crashes_Fixed1`.

## Open decisions

- **FreeBSD.** Bulkhead treats it as a first-class platform; whether kripke does (a CI job, the cross check) is not decided. Linux on x86-64 and aarch64 is.
- **Compiling specs to native code.** Deferred until interpreter profiles exist (DESIGN.md, "An interpreter first"); see E4's follow-on.
- **Distribution across machines.** Not planned: one machine is the goal. Not ruled out either: DESIGN.md's "Room for a distributed search" lists what keeps it possible, and a change that would close it off says so.
- **Publishing.** The repository is private and `publish = false`; crates.io names are not reserved.

## Doc debt

None.
