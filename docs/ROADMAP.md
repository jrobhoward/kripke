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
- **E2 The rest of the language** (M). In `kripke-eval`: unbounded quantifiers and `CHOOSE` (refused now), `ENABLED`, `ACTION_CONSTRAINT`, operator definitions with arguments in the configuration (`F(a) = v`), module-scoped configuration entries, string `\o`, `ToString`, and lazy functions (`[x \in Nat |-> e]` as a value). Each refused now with a message naming it.
- **E3b Evaluator speed, continued** (M). After E3 the profile of `DrF_Vac_Leased` at one worker is flat (DESIGN.md, "An interpreter first"); in order of the time each may save: each expanded state's variables encoded again for its successors' fingerprints, about 10% (keep the hashes computed when it was a successor with the frontier state, 16 bytes a variable, to weigh with K3; or cache hashes in shared values); environments as frames of slots rather than a linked list of `Arc`s, about 5% in allocation and reference counts; `UNCHANGED`'s variables resolved once per expression, not at each evaluation, about 3%. Measured against E3's rows in BASELINE.md, with the counts unchanged.

## Phase 2: long runs

Exit: `DrF_Apart_Site1_Link` (5.79 billion states, TLC 16 h 02 min on 12 workers) finishes on the 16-core machine, killed once and recovered, with TLC's distinct count; time, peak memory and peak disk in BASELINE.md beside TLC's.

- **S2 Spike: state encoding** (S). Collapse compression and zstd on states dumped from `DrFailover.tla`: bytes per state against TLC's 1.4 KB (BASELINE.md), and encode and decode rates.
- **K2b Scaling past 12 workers** (M). K2 gives 4.6 times one worker's speed at 12 workers and 5.7 at 16 on `DrF_Vac_Leased` (BASELINE.md). Spike S1 ruled out the fingerprint set: the in-order phase asks it for about 135,000 inserts a second there, under 5% of one thread's 2.9 million. First a profile of a 12-worker run (time in the in-order phases against the parallel ones, waiting at each batch's barriers, allocation, memory bandwidth), then the fix it points to; S1's lock-free quotient table is there if inserts from the workers turn out to matter. Measured against K2 at 4, 12 and 16 workers.
- **K3 Disk tier** (L). The fingerprint store as spike S1 measured it (DESIGN.md, "Fingerprints"): the quotient table in memory, sized by `-fpmem`, spilling to sorted Elias-Fano runs with an index entry a block and a Bloom filter a run; the queue from S2, spilling past `-queue-mem`; trace records on disk. First, on a bulkhead run that spills, how many duplicates are of states already on disk: S1's 93,000 random reads a second from NVMe decide whether lookups suffice or each level's candidates are merged against the runs in one pass. Checkpoints (K4) then hard-link the runs.
- **K4b Checkpoints, continued** (S). States read from a checkpoint no longer share equal values (a successor shares its unchanged variables with its parent), so `DrF_Vac_Leased` recovered at 1.57 million states peaked at 2.8 GB against 1.5 GB uninterrupted (BASELINE.md): share equal values while reading. The states file is encoded whole in memory before it is written (175 MB there): write it in parts. The search waits while a checkpoint is written (1.2 s there); writing in the background while the next batches run, if bulkhead's long runs show the wait to matter. A kill test on `DrF_Apart_Site1_Link` belongs with phase 2's exit.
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
