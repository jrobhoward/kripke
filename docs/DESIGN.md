# Kripke: Design

2026-11-22 · Companion to [ROADMAP.md](ROADMAP.md) and [REFERENCES.md](REFERENCES.md)

Kripke is a TLA+ model checker in Rust for model checking on one machine. It reads the same `.tla` and `.cfg` files as TLC, takes TLC's command line, and aims to give TLC's answers (verdict, violated name, distinct states, depth, shortest counterexample) faster and in less memory, on runs of billions of states that last many hours.

## Goals

1. **TLC's answers on the models that matter first.** The first corpus is the user's own models (bulkhead's `docs/tla` and spikes S12, S16 and S20): sets, functions, records and sequences with heavy `EXCEPT` and `UNCHANGED`, `CONSTRAINT`, `SYMMETRY`, `[][A]_vars` properties, a few small liveness configurations, random simulation, and exhaustive runs of 1 to 8.4 billion distinct states. tlaplus/Examples follows. Full parity with TLC is a direction, not a gate.
2. **Faster.** Native code, compact values, fingerprints computed per variable, and parallel search that keeps scaling past the point where TLC stops (tla-mc measured TLC no faster at 192 workers than at 48).
3. **Less memory and disk.** No garbage collector, compact state encodings in the queue, and a fingerprint store that holds more bits per byte than TLC's.
4. **Long runs survive.** Checkpoints and `-recover`, without pausing the search for a minute each time (BASELINE.md).
5. **Its own parser.** Kripke parses TLA+ itself (`kripke-syntax`), so Java is not needed; SANY's XML export, phase 1's input, stays as its oracle in tests and when asked for (`KRIPKE_SANY_JAR`, `-xml`).

Non-goals:

- **Distributed checking.** One machine only. TLC's distributed mode and tla-mc's `-cluster` are out of scope.
- **The Toolbox, PlusCal translation and proofs.** TLC's own translator turns PlusCal into TLA+; kripke checks the translation in the file. Proofs are parsed and skipped, as TLC skips them.
- **Symbolic checking.** Apalache's territory.

## Principles

- **TLC is the semantic reference.** Where TLA+ leaves a choice open (the order of `CHOOSE`, set enumeration, integer overflow), kripke does what TLC does, unless DESIGN.md's "Differences from TLC" says otherwise and why.
- **Refuse rather than check less.** An option, operator, configuration entry or temporal formula kripke does not support is an error that names it, never silently skipped. tla-mc and tlx follow the same rule.
- **Every answer is checked against an oracle.** A feature is done when the oracle harness shows it giving TLC's results on its corpus (REFERENCES.md has the rules).
- **Measured, or said to be unmeasured.** Performance claims carry their machine and date (BASELINE.md); a design choice made for speed is spiked first where the gain is in doubt.

## Architecture

```
.tla ──(SANY: java tla2sany.xml.XMLExporter)──► XML ──► kripke-sany ─┐
.tla ──────────────────────────────────────────► kripke-syntax (P1) ─┴─► kripke-ir
.cfg ──► kripke-cfg ──────────────────────────────────────────────────────────┐
kripke-ir ──► kripke-eval (uses kripke-value) ──► kripke-check ◄──────────────┘
                                                       │
                                                  kripke (CLI)
kripke-oracle: runs TLC and the other oracles on the same inputs, compares results
```

| Crate | Job | Depends on (planned) |
| --- | --- | --- |
| `kripke-ir` | The semantic tree: modules, definitions, resolved expressions, levels, locations | none |
| `kripke-sany` | SANY's XML export into `kripke-ir` | `kripke-ir`, an XML reader |
| `kripke-cfg` | TLC configuration files | none |
| `kripke-value` | Values with TLC's equality and ordering; fingerprints | none |
| `kripke-eval` | Initial states, successors, state and action predicates | `kripke-ir`, `kripke-value` |
| `kripke-check` | Search, fingerprint store, queue, traces, checkpoints, simulation, liveness | `kripke-eval`, `kripke-cfg`, `kripke-value` |
| `kripke-oracle` | Oracle runs, a result cache, comparison | none of the above; reads kripke's output as it reads TLC's |
| `kripke` | The command line, and the terminal view (`-tui`) | `kripke-check`, `kripke-sany`, `kripke-cfg`; ratatui with the `tui` feature |

A crate gains a dependency on another when it first uses it (cargo warns on unused ones), so the table is the plan, not the manifests.

## Decisions

### The semantic tree is the front end's boundary

Everything after the front end reads `kripke-ir` only. SANY's XML export carries what is needed: full definition bodies (`OpApplNode`, `body`), resolved references (`OpDeclNodeRef`, `FormalParamNodeRef`, `UserDefinedOpKindRef`), levels and locations. Measured 2026-11-22 on the 16-core machine: `DrFailover.tla` (986 lines) exports in 0.9 s to 4.7 MB of XML. Kripke's own front end (`kripke-syntax`, P1) produces the same tree: it is the command's unless `KRIPKE_SANY_JAR` or `-xml` asks for SANY, and the XML import is its oracle in `kripke-syntax`'s tests (each definition's printed form, substitutions, location and levels, on every module of both corpora, 2026-11-25).

What the import found (2026-11-22, TLC 2026.02.28's jar, bulkhead's seven specs and `tests/specs`):

- **No version and no `originallyDefinedInModule`.** The export names no schema version, and this jar omits `originalOperator` and `originallyDefinedInModule`, which the schema requires and TLC's current source writes. A definition's module is therefore the first module, in the export's dependency order, that lists it; a `LET` definition's is that of the definition around it.
- **`LOCAL INSTANCE` copies definitions.** Sequences and FiniteSets `LOCAL INSTANCE Naturals`, and the export gives each its own copies of `+`, `..` and the rest under new UIDs. The evaluator recognizes standard operators by the module a definition belongs to and its name (`Spec::standard_module`), as TLC overrides them by module, so the copies are recognized too; their bodies are never evaluated.
- **Declarations in SANY's order are TLC's order.** A module lists its variables in an order that is not the declaration order, and TLC prints a state's variables in that same order (checked on spike S20's 25 variables against a TLC counterexample). `kripke-ir` keeps it. The order is that of the `java.util.Hashtable` SANY keeps a module's symbols in (`tla2sany.semantic.Context`), enumerated and reversed: it depends on the names' `String.hashCode`, on every name in the context (the 72 built-ins, what `EXTENDS` and `INSTANCE` bring in) and on the capacity the table grew to. `kripke-syntax`'s `context` simulates that table; on the 438 modules of tlaplus/Examples and bulkhead that SANY accepts, it gives SANY's order of constants and variables (2026-11-25).

### Values follow TLC's ordering; fingerprints do not

TLC's ordering of values decides what `CHOOSE` returns and in which order sets are enumerated, and so which states a model reaches and in what order. Kripke reproduces it (tla-rs's `EVALUATION.md` and tla-mc's `docs/DESIGN.md` record what that took). From TLC's `compareTo` methods (`tlc2.value.impl`):

- **Strings and model values compare by intern order, not text.** `UniqueString.compareTo` subtracts the two strings' positions in TLC's intern table: the order TLC first met each text. A `Symbol` is a position in kripke's table, and comparing symbols is comparing positions; reproducing TLC's positions is V2's job.
- **Other kinds:** `FALSE < TRUE`; integers numerically; sets by size, then element by element in normalized order; functions (tuples and records too) by domain size, then domain elements, then values. An untyped model value is below every value that is not a model value.
- **Comparisons across kinds are errors**, and so is equality: TLC fails on `1 = "a"` and cannot build `{1, "a"}`. `tlc_cmp` and `tlc_eq` return `Result`, and sets are sorted with a merge sort that stops at the first error (the standard library's sorts may panic on a comparison that is not a total order).
- **One representation per value.** Constructors normalize: a function whose domain is empty or `1..n` is a tuple, one whose domain is all strings is a record, and a set is sorted without duplicates. Large or infinite sets (`SUBSET S`, `[S -> T]`, `Nat`) stay descriptions until enumerated, with membership tested from the description where it can be. Fingerprints are only compared with each other, so they need not be TLC's: kripke uses a wider hash of a canonical encoding of each variable's value, combined per state, so a successor that leaves a variable unchanged reuses that variable's hash (tla-mc measured this as its first large gain).

### TLC's string order, reproduced

As built in V2 (`kripke_sany::tlc_string_order`, adapted from tla-rs): before it checks a spec TLC interns, in order, the configuration's values, its startup strings, every token of every module in the order SANY parses the modules (the root first, then a depth-first search of `EXTENDS`, then `INSTANCE`; string literals as written, quotes included), SANY's semantic prelude, the contents of string literals in the order SANY analyzes the modules, and its `TLCGet` names. Kripke lexes the `.tla` files to the same list, interns it first (`Model::new_ordered`), and so compares strings, model values and record fields as TLC does. A string's rank is usually its contents' place among the literals; one that is also an identifier (a definition, a record field) ranks with the tokens, earlier. The standard modules' tokens count, so kripke embeds the jar's own standard modules (`crates/kripke-sany/standard-modules`, refreshed by `scripts/standard-modules.sh` with a new jar). The startup strings are tla-rs's list from a later jar (2026.10.24); a difference from 2026.02.28's would show as a string order that differs, and has not.

### Fingerprints: more bits for the same bytes

TLC stores 64-bit fingerprints. At 5.79 billion states its estimate of a collision is 1.3 (BASELINE.md), so a run is repeated with another `-fp` to cover the states a collision may have hidden, at 12 to 18 hours a run. For n states and b bits the expected number of collisions is about n²/2^(b+1):

| Bits | 5.79 billion states | 8.4 billion states |
| --- | --- | --- |
| 64 | about 1 | about 2 |
| 85 (the in-memory table at load 0.93, S1) | about 4 × 10⁻⁷ | about 9 × 10⁻⁷ |
| 96 | about 2 × 10⁻¹⁰ | about 4.5 × 10⁻¹⁰ |
| 128 | about 5 × 10⁻²⁰ | about 1 × 10⁻¹⁹ |

The plan, measured by spike S1 (`spikes/s1-fpstore/README.md`, 2026-11-22) before it is built:

- **In memory**, an open-addressing table indexed by the top k bits of a 128-bit fingerprint stores the next 62 bits in an 8-byte slot (one bit marks it taken), filled lock-free by compare-and-swap with linear probing. An entry keeps 62 + log₂(n / slots a lookup compares) bits: 85.2 at 10⁹ entries in 2³⁰ slots (8.6 bytes an entry, load 0.93), 91.6 in 2³¹ (load 0.47). Inserts: 7 to 10 million a second on one thread, 73 to 97 million on 16, three to four times a sharded SipHash `HashSet` of `u128` at less than half its memory.
- **On disk**, full tables become sorted runs of 96-bit fingerprints in blocks of 1,024, each coded with Elias-Fano: 8.53 bytes a fingerprint at 10⁹ (2 + (96 − log₂ n) bits, so about 8.2 at 5.8 billion), again about TLC's cost for 32 more bits. An index entry a block in memory (0.02 bytes a fingerprint) makes a lookup one read of about 8.7 KB: 2 million a second from the page cache on 16 threads, 93,000 from the disk. A Bloom filter a run (1.25 bytes a fingerprint in memory, 0.8% false positives) keeps most lookups of new states off the disk (tla-mc's layout); duplicates of spilled states still read it, which K3 measures before choosing between lookups and a merge of each level's candidates against the runs.

As built in K3c, the set holds whole fingerprints in a `HashSet` until it reaches a quarter of the table `-fpmem` allows, where the two take about the same memory, so a run that never gets that big uses no more than before. The table's slot keeps the 55 bits after the home slot's and, in 8 bits, how far past its home the entry lies, so that a full table is written as a run in order of home slot, sorted a chunk at a time, without collecting its keys: a run's keys are a fingerprint's top b + 55 bits (85 at 2^30 slots), 11 bytes each, not yet coded with Elias-Fano. A fingerprint that would lie more than 255 slots past its home goes to a `HashSet` beside the table. The table is written at three quarters full, at a batch boundary only: phase 1 looks each successor up on the workers, in memory and in the runs (a positional read of one block when the Bloom filter does not rule it out), and phase 2 inserts in TLC's order those phase 1 did not find on disk. Measured on `L2_Crashes_Fixed1` (BASELINE.md, "Fingerprint store"), duplicates' originals are mostly recent: from the last 4 states found, or from the last 2^20 to 2^24, a level or two back; with a table of 2^26 entries written out whole, 8.4% of duplicates are of states on disk, 3% of the states generated, so lookups suffice. Collisions are estimated from the bits kept: 128 before the table, b + 55 after.

`-fp N` stays, as a seed for the hash, so a run can still be repeated with other fingerprints.

### Traces from fingerprints

As built in K1: the search keeps, per distinct state, its fingerprint and its parent's index (24 bytes), not the state. A counterexample walks the parents back to an initial state, then runs the actions again from it, taking at each step the successor whose fingerprint is the next one; each step is labelled with the action that produced it, located at its definition's body as TLC locates it (`<Next line 13, col 9 to line 13, col 39 of module Counter>`). Under `SYMMETRY` a state's fingerprint is the least over the permutations, and the trace shows the states the actions actually reached.

### Breadth first, level by level

Workers expand one BFS level at a time. Counts, depth and the first counterexample are then the same for any number of workers, every safety counterexample is a shortest one, and any batch boundary is a point a checkpoint can be taken at ("Checkpoints at batch boundaries"). tla-mc and tlx search level by level too.

As built in K2 and K2b, each level's frontier is taken in batches of 16,384 states, each batch in three phases:

1. **In parallel:** each state's successors, and for each successor its constraints, fingerprint and `[][A]_v` properties, which do not depend on what has been seen. The fingerprint set does not change during the phase, so a successor already in it is not new in any order: the worker that made it drops it there, keeping its fingerprint and flags (and the state, if it violates a property). The others have their invariants checked there too; a duplicate within the batch then has the same result as the first of it, which is the one TLC's order checks.
2. **In TLC's order, on one thread:** which successors are new (the fingerprint set), recorded in the trace log.
3. **In TLC's order:** the first violation, with the counts, depth and queue as of that moment; new states move to the next level.

Since K2c, phases 2 and 3 of a batch run on the main thread while the workers run phase 1 of the next batch of the level; the two meet before the set of seen states moves into its table or writes a run, before a checkpoint, at a stop and at the end of a level. Phase 1 reads the set only to drop successors already seen early: one inserted meanwhile and missed there is found by phase 2's insert, and one moved to disk since phase 1 looked is looked up in the runs written since, so the set of new states is the same. The set is read while written: shards of whole fingerprints behind locks, then the table's slots as atomics filled by compare and swap. The main thread then works beside the `-workers` threads. The batch's successors, and each finished level, are then freed, by the workers at a level's end. The result is one worker's for any number of workers or any batch size (`check____workers_and_batches____give_one_workers_results` tests batch sizes down to one state). Workers are rayon's, whose parallel iterators keep results in order; spike S3's question (rayon or a queue of blocks) was settled by measuring K2 itself.

What limited scaling in K2b was threads touching values other threads made (BASELINE.md, "Workers, continued"): an `Arc`'s count shares its cache line with its first bytes, so a value every worker cloned moved between cores at each clone, and each thread kept its own copy of the model's constants. Since E5 values have no counts ("Values in arenas"), and every worker reads the constants and the queue's tables' values in place. Phases 2 and 3 on one thread were a fifth of a 16-worker run of `DrF_Vac_Leased` until their fingerprint set stopped hashing fingerprints again and a successor waiting for them shrank to 64 bytes (BASELINE.md, "Phase 2 in TLC's order"). The `kripke` binary uses mimalloc: with glibc's allocator, freeing a batch's states on other threads than those that allocated them cost a fifth of the run.

### States in the queue are small

The queue of states waiting to be expanded, not the fingerprint set, is most of TLC's disk use on long runs: 52 of 68 GB, for 38.5 million queued states (about 1.4 KB each), against 12 GB of trace and 4.1 GB of fingerprints on disk (BASELINE.md). Kripke stores a state as a vector of small integers, each the index of the variable's value in a table of that variable's distinct values (SPIN's collapse compression), and compresses spilled blocks with zstd. Spike S2 (`spikes/s2-states/README.md`, 2026-11-22) measured it on 10⁶ states of `DrF_Vac_Leased`: 39.7 bytes a state as indices and 3.6 to 3.8 with zstd on blocks of 1,024, against TLC's 1.4 KB, from tables of 1,886 values (0.2 MB); 22 of its 39 variables take one value. States read back share their values with the tables, 17 times as fast as K4's snapshots. Writing is the slow part (0.2 million states a second on one thread), and tables shared by the workers need sharding.

As built in K3a, the queue holds rows only: a level is blocks of rows, one block a batch, and a state is decoded on the worker that expands it. Tables are keyed by the XXH3-128 hash of the value's snapshot bytes, so a value comes back in the representation it went in with; a successor's unchanged variable takes its parent's index without a lookup; each thread keeps a cache of the indices it has looked up, so that workers seldom share a lock; the tables' values are in the search's arena, read in place by every worker ("Values in arenas"). Indices are given in the order workers insert values, which depends on timing, and nothing else does. Each value is kept with its fingerprint hash, so a state taken off the queue comes with its variables' hashes, and its successors' fingerprints need not encode it again (E3b). On `DrF_Vac_Leased` the peak memory fell from 1.52 to 0.30 GB on one worker, and a 12-worker run from 9.2 to 7.5 s, since a state's values are now its expanding thread's own (BASELINE.md, "Queue").

### Checkpoints at batch boundaries

Every batch boundary is a point in the order one worker takes the states in, so a checkpoint taken there and recovered gives what the uninterrupted run gives, whatever the workers before and after. As built in K4, at the first batch boundary after `-checkpoint` minutes (TLC's 30 by default), into `-metadir` (TLC's `states/<yy-MM-dd-HH-mm-ss>` beside the specification by default, made only when the first checkpoint is written):

- **The trace log** (`log.bin`, 21 bytes an entry: the fingerprint and a 40-bit place of the parent) only grows. A run keeps up to 4 million entries in memory and appends the rest to `log.bin` as it goes, read back only to build a counterexample (K3d), so a checkpoint writes what is still in memory and syncs the file. The fingerprint set is not written again: its runs on disk (`fp-N.bin`, immutable once written) hold the log's first fingerprints in the log's order, each run with a sidecar (`fp-N.idx`: its block index and Bloom filter, with a digest), and the manifest names them; a recovery reopens them from their sidecars and inserts only the log's later fingerprints, reading `log.bin` through once for its digest. A checkpoint without them, or whose runs cannot be reopened as they were (a missing or damaged sidecar, a table of other bits after `-fpmem` changed), rebuilds the set from the whole log.
- **The states still to expand**, the rest of the level and the next level so far (`states-N.bin`), as the queue holds them: each variable's table of values (`kripke_value::snapshot`: symbols by index, sets in their stored order), then the rows of indices with their parents' places in the log (format 2, K3a).
- **The manifest** (`checkpoint.json`) holds the counts, the log's length and both files' XXH3-128 digests, and is replaced in one rename after the rest is synced; a run killed while writing a checkpoint leaves the one before, and log entries past the manifest's count are dropped on recovery.
- **Refusals.** `-recover DIR` refuses a checkpoint of another format or kripke version, or whose digests of the specification (SANY's export and TLC's string order), the configuration file or the options that change results (`-fp`, `-deadlock`) differ from the run's, naming which. The number of workers may change.

The search waits while a checkpoint is written: 0.17 s on `DrF_Vac_Leased` at 1.73 million states, whose states file is 11.9 MB (BASELINE.md), where TLC pauses its workers for about a minute on bulkhead's long runs. The fingerprint store's runs are reopened in place rather than copied into the checkpoint (2026-11-25); on the exit run's second part, rebuilding the set from 2.69 billion log entries took 16 minutes of recovery, which reopening its runs leaves to the reading of the log (not yet measured).

### TLC's command line, TLC's output, and a JSON result

Scripts written for TLC (`dr-run.sh` greps `is violated|No error has been found` and `distinct states found`) run unchanged: the same options, messages and exit codes. Each run also writes a JSON result (verdict, violated name, counts, depth, time, collision estimate, workers, machine, kripke's version, hashes of the inputs), so tables such as bulkhead's `VERIFICATION.md` come from data rather than log scraping, with the machine and date the docs require.

`-tui`, an option of kripke's own and never a default, is the one exception, and only for a person at a terminal: a view of the search in place of the progress lines, then the result. Its stdout once the view closes is a summary (the verdict, the counterexample's length, the counts, and where the full output is), not TLC's messages; the full output, the plain run's line for line, goes to `kripke.out` in the run's directory as the run goes, so a run killed midway keeps it up to then, and `-recover` appends to it. Exit codes and the JSON result do not change, and without a terminal `-tui` prints TLC's messages as a plain run does. The view lives in the `kripke` crate behind the `tui` cargo feature, fed by the search's progress events through the callback every run has, so `kripke-check` knows nothing of it; the search reports every second for it instead of every minute, which changes no result: a report is taken at a batch boundary and does not move one ("Breadth first, level by level").

### Successors as TLC enumerates them

`kripke-eval` walks the initial predicate and the next-state action as TLC's `Tool.getNextStates` and `getInitStates` do (read 2026-11-22), and gives TLC's generated counts, not only its distinct states:

- **Every user definition is walked, guards included,** except the module-level constants TLC computes once (no parameters, constant level). A guard's `\/` and `\E` therefore branch as an action's do: `Ready(n) == turn = n \/ \E m : ...` with both disjuncts true gives the same successor twice, and TLC counts both as generated. Evaluating such a guard as a boolean gave the same distinct states and fewer generated (layer 1: 20,669 against TLC's 20,821).
- **`LET` definitions are never precomputed.** One at constant level may use the parameters around it (`Send(n, m) == LET c == <<n, m>> IN ...`); caching it by definition reused the first application's value and lost states. TLC precomputes only definitions a module lists.
- **The rest:** `x' = e` and `x' \in S` assign an unassigned variable and test an assigned one; `UNCHANGED` and `[A]_v` assign the current values; `<<A>>_v` requires a change; `IF`, `CASE` (first true guard) and `P => Q` evaluate their condition and walk the chosen branch; `\A x \in S : A` walks each instance as a conjunct. Operator arguments are passed by name (a thunk unless constant), so `Op(e) == e'` primes `e`.
- **Thunks keep their values where they cannot change.** A `LET` definition without parameters is bound as a thunk where the `LET` is entered, as TLC binds it to a `LazyValue`. A thunk of constant or state level evaluated unprimed in a complete state keeps its value for the rest of its scope; primed, or while the initial predicate is still giving the current state its values, it is evaluated at each use. The walk above still expands definitions in place, so this changes no count.

Checked 2026-11-22 against TLC 2026.02.28 at one worker: `tests/specs`' three models and 31 bulkhead configurations (layer 1 and spike S16's twelve, and twenty vacuity configurations of the other five specifications) give TLC's verdict, violated name, distinct states, states generated and depth.

### An interpreter first

Evaluation walks the semantic tree. After E3 (BASELINE.md, "Evaluator") a one-worker run takes about TLC's time on `DrF_Vac_Leased` and less on `DrR_Vac_Failback`, and the profile is flat: no function of the evaluator takes more than about 8% of a run. Since E3b an environment is an index into one vector of frames per evaluation, kept in the arena of the state being evaluated: a frame is pushed where a name is bound and taken off when the expression it was bound for has been evaluated, and an action's frames, made when the next-state relation was split, are read in place below them. A thunk's kept value lives in its frame, so it lasts one state at most. A lookup walks 1.4 frames on average on `DrF_Vac_Leased` (BASELINE.md, "Evaluator frames and results"), so resolving parameters to slots would save little. Since E5 values are in arenas ("Values in arenas"); what is left is fingerprints and the queue's encoding, and dispatch over the tree (ROADMAP E3b); tla-mc and tlx get 2 to 4 times more by compiling a spec to native code, at the cost of a compiler at run time and a second evaluator to keep equivalent. Compiling specifications is not a goal (decided 2026-11-25): kripke stays an interpreter, made faster by evaluator work and the profile-guided build.

### Values in arenas

As built in E5. A value is a `Value<'v>`: scalars inline, and sets, tuples, records, functions and described sets as references into an arena (`&'v [Value<'v>]`), 24 bytes and `Copy`, with no reference count and nothing to drop. Before E5 they were `Arc`-shared trees, and allocating, freeing, dropping and counting them were about a fifth of a one-worker run of `DrF_Vac_Leased` (BASELINE.md, "Phase 2 in TLC's order"), spread over the evaluator; manyan, about twice as fast on one worker, keeps a state's temporaries in an arena reset after each state.

Values live in three kinds of arena, by how long they last:

- **A worker's arena** (a `bumpalo::Bump` each of rayon's tasks keeps) holds what evaluating one frontier state makes: its successors, every temporary, and the evaluation's frames. It is reset before the next state, once the state's successors have been reduced to what leaves phase 1, fingerprints, rows and errors, so a state's values cost a pointer bump each and are freed together. The evaluator's calls take the arena to make values in.
- **The search's arena** (a `bumpalo_herd::Herd`, made by `check` and dropped with it) holds the queue's tables' values. A worker copies a successor's variable into it only when the value is new to its table, the only values that outlive a state; the parts that are the very parts of the parent's value (an `EXCEPT` of one entry, a set with one element added) are taken from the parent's value in the arena rather than copied, so table values share structure as `Arc`s did. Each thread allocates into its own part of it, so workers do not share a lock, and the values, read-only once made, are read by every worker in place: there are no reference counts for workers to contend on, and threads no longer keep their own copies of the tables' values.
- **The model's arena** (a `Herd` the model makes and never frees, one per model) holds the configuration's values, constant-level definitions computed once, the values split actions bind, and the states of a counterexample, which outlive the search. These are made once each, and their memory is given back only when the process ends.

Lifetimes say which arena a value may point into: a value in the search's arena outlives a worker's, so it may be used where a worker's value is expected, and the compiler rejects any value kept past its arena's reset. The arenas are references, not indices (handles) into vectors: an element is read as a slice, not looked up through the arena each time, and reading needs no borrow of an arena that evaluating may also be appending to. `bumpalo` and `bumpalo-herd` (both MIT OR Apache-2.0) hold the `unsafe` code, and kripke's crates keep `#![forbid(unsafe_code)]`. A one-worker run of `DrF_Vac_Leased` took 39.9 s instead of 54.2, 1.35 times manyan's, and 16 workers 3.63 s instead of 4.86; allocating and freeing went from about a fifth of the samples to about 3.5% (BASELINE.md, "Values in arenas").

### Liveness

L1 and L2 (ROADMAP phase 3) are built after TLC's method (`tlc2.tool.liveness`, MIT), since its verdicts are the reference. Formulas live in `kripke_eval::temporal` (expansion and predicates), `kripke_check::liveness` (normal form, graph and check) and `kripke_check::tableau`.

- **What is checked.** A `PROPERTY` with temporal operators (`[]`, `<>`, `~>`, `[]<>`, `<>[]`, `WF`, `SF`, and `\A x \in S` over them) under the specification's fairness, its `WF` and `SF` conjuncts. In the corpora: `WF` 190 times in tlaplus/Examples, `~>` 62, `<>[]` 47, `[]<>` 25, `SF` 20; bulkhead's are `<>[]P \/ <>[]Q` and quantified `~>`. `\EE` and `\AA` are refused, as TLC refuses them.
- **The search for a counterexample.** For each property `P`, a behavior satisfying the fairness and `~P` is looked for. `Fairness /\ ~P` is put into disjunctive normal form; each disjunct (TLC's "order of solution") is a tableau for the part that needs one (`~(P ~> Q)` is `<>(P /\ []~Q)`) and conditions of two kinds on state and action predicates: always eventually (`[]<>A`: somewhere on the cycle) and eventually always (`<>[]A`: everywhere on it). Fairness gives these: `WF_v(A)` is `[]<>(~ENABLED <<A>>_v \/ <<A>>_v)`, `SF_v(A)` is `<>[]~ENABLED <<A>>_v \/ []<><<A>>_v`. Quantifiers over constant sets are expanded first. kripke has a third kind, always (`[]S`, `S` a state predicate: on every step of the path and the cycle), and initial-state conditions; the rest of a disjunct (from `~>`, or `[]` and `<>` over a formula that is not a predicate) is its tableau's. As in TLC, an action predicate anywhere but `[]<>A` and `<>[]A` is refused with TLC's message, a tableau's among them. Constant operands (`oi # oj => WF_v(...)`) are evaluated as the formula is expanded, as TLC does, so they multiply no cases. As in TLC, a property's state predicates, its conjuncts `[]P` and its conjuncts `[][A]_v` are not liveness: they are checked as implied inits, invariants and actions, a conjunct named by its location. `ENABLED <<A>>_v` holds when `A` has a successor in which `v` changes. When `A` is the specification's next-state action itself (`WF_vars(Next)`), both are read from the steps the search found rather than by evaluating `A` again: on such a step `<<Next>>_v` is whether `v` changes, and `ENABLED <<Next>>_v` is whether one of the state's successors, before constraints as `ENABLED` takes them, changes `v`. `MCQuicksort`, where evaluating `Next` on each step was most of the time, went from past 3 minutes to 10 s (2026-11-25, one worker, on a machine shared with other runs).
- **Strong fairness.** TLC puts `SF_v(A)`, a disjunction, into the normal form like the rest, doubling the cases for each (`ElevatorLivenessLarge`'s ten make 1,024 for each case of its property). kripke keeps each `SF` out of it as a pair of conditions and checks it on each component as a Streett condition: kept by a step of `<<A>>_v` in the component, or by `ENABLED <<A>>_v` false all along it; a component where a pair is neither is cut to the steps where it is false and split again. The verdicts are the cases' (the same question, decided without listing them); a counterexample's cycle passes through a step of each pair kept by its action. Cases that share a tableau and their initial and always conditions share a product and its components, as TLC's `OrderOfSolution` groups them, each case looking only within them.
- **The behaviour graph.** Recorded by the search in TLC's order (phases 2 and 3), so it is one worker's for any number of workers: each distinct state's successors, as places in the trace log, with the action predicates' values on each edge and the state predicates' (`ENABLED` terms among them) on each state, as bits. In memory first; a graph the size of phase 2's exit run needs a disk tier like the trace log's, not part of L1. A checkpoint holds it (`graph-N.bin`, its steps' conditions kept once in a table, the early products with it), so a run with liveness properties is recovered as any other. Each state's step to itself, stuttering, is in the graph, as in TLC.
- **The tableau.** As TLC's, after Manna and Pnueli: its nodes are particles, sets of formulas closed under expansion (`F /\ G` holding both, `F \/ G` one, `[]F` holding `F` and promising `[]F` of the next state, `<>F` holding `F` or promising `<>F`), a node told by what it holds and what it promises; a node's predicates are what a state at it must satisfy, and its successors are the particles of its promises. Each node's predicates are one more condition in the graph's bits, so the search records what the tableau needs without knowing of it. A case without a tableau has the tableau of `TRUE`, one node, and one check serves both.
- **TLC's early check.** TLC builds the product as it searches, and when a node that settles the case is reached (its predicates hold of its state and it steps to an accepting node, one that holds nothing and steps to itself) it reports the violation at once: a finite behavior, no lasso, exit 12, the search stopped (`TableauLiveChecker.addNextState`). It assumes any behavior can go on fairly, so it ignores the case's fairness (it reports even under fairness no behavior meets). kripke keeps the same product for each case with a tableau and no always condition (in TLC's tableau a `[]` that never settles), in phase 3's order, a state's steps added after its successors' invariants and its deadlock check, so the counts at the stop are TLC's.
- **The check.** After the search (TLC's `-lncheck final`), the strongly connected components of the product of the graph and the disjunct's tableau, reachable from the initial pairs, found with an iterative Tarjan's algorithm. A component with an edge, the tableau's promises fulfilled in it, every always-eventually condition true somewhere in it and every eventually-always condition true everywhere in it, is a violation. The counterexample is a shortest path (in states, a step between two tableau nodes of one state being stuttering) to the component nearest an initial state and a cycle in it through a witness of each always-eventually condition and a node keeping each promise, printed as TLC prints one: the states, then `Back to state n: <action>`, or `State n: Stuttering` for a cycle of one state's stuttering.
- **Symmetry and views.** A state stands for others under `SYMMETRY` or `VIEW`; a tableau node's predicates are tested of each step's very successor (TLC's `tnode.isConsistent(s1)`) and of the state the node leaves, the step recording its target's own state conditions. Without either the two tests are one.
- **What may differ from TLC.** The verdict and the violated property are TLC's; the lasso may be another (TLC's is not a shortest one either), so the oracle compares verdicts. With `SYMMETRY` TLC checks liveness and warns that it may miss violations; kripke does the same, with TLC's warning. With `VIEW` TLC checks it without a warning, and so does kripke.

### Room for a distributed search

Not planned: kripke checks on one machine. A later mode with one coordinating process and workers on other machines (states sent for expansion, the set of seen states split between them) is not ruled out, and what the design does now keeps it possible:

- **Results do not depend on who expands a state.** The search is level by level, and phases 2 and 3 decide in TLC's order which successors are new; workers on other machines would change nothing a run reports.
- **States travel as bytes.** A value's snapshot (`kripke_value::snapshot`) is self-contained given the symbol table, which every process builds alike from the same inputs, and a fingerprint is a pure function of the state.
- **The set of seen states splits by fingerprint.** Its table and runs are indexed by a fingerprint's top bits, so each machine could own a range.
- **What would change.** The queue's rows index each variable's table in one process, so states would cross machines as snapshots or with their tables' new values; a state's place in the trace log is 40 bits of one log, which would gain a machine's number. A change that makes either harder to undo says so in this file.

## Improvements beyond TLC

Planned in the roadmap, each to be measured against TLC on the same machine:

- **Wider fingerprints** at TLC's bytes per state (above): no reruns with another `-fp`.
- **A compact queue** (above): less disk on long runs.
- **Checkpoints without the pause** (above).
- **Several reachability goals in one search.** Bulkhead has dozens of vacuity configurations (`Vac_*`), each a separate run that shows one predicate is reachable. One search checks all of them and gives the shortest trace to each: `-reach P,~Q` (built 2026-11-25), each goal's first state in TLC's order taken in phase 2 from bits phase 1 computed on the workers, the search stopping when all are reached. On bulkhead's `DrR_Vac_DrWrite`, `_Failback`, `_Loss` and `_Ship` (four goals of one model) and `DrF_Vac_Leased` and `_Run` (two), each goal's trace is the counterexample of its configuration run alone.
- **A digest of the reachable set.** Bulkhead checks that a model with its new switches off has its parent's states by comparing counts. An order-independent digest of every fingerprint reached, `reached_digest` in the JSON result (built 2026-11-25: the wrapping sum of the fingerprints), compares the sets themselves.
- **The JSON result** (above).
- **Simulation that knows what it has seen.** Random simulation that reports how many distinct states and which actions its traces covered, and can bias choices towards actions rarely taken; reproducible per trace from its seed. Built (2026-11-25): the distinct states and the steps by each action in the JSON result, each trace reproducible from the seed and its number; not yet the bias.

## Differences from TLC

Each difference kripke keeps on purpose: what TLC does, what kripke does, and why.

- **Fingerprints.** TLC hashes states to 64 bits with its own polynomial; kripke hashes each variable's canonical encoding with XXH3's 128 bits, then the variables' hashes, seeded by `-fp` (not a polynomial index); a successor keeps the hash of a variable it holds unchanged from its parent. Counts agree; the estimate of a collision differs, and kripke's message says "kripke" and "128-bit".
- **Times are UTC.** TLC prints local time in `Starting...`, `Progress(...)` and `Finished...`; kripke prints UTC, to need no time-zone data.
- **Refusals.** kripke refuses what it does not check yet rather than checking less: `VIEW` with `SYMMETRY`, `POSTCONDITION` and temporal properties with `-simulate`, `-reach` with `-simulate` or `-recover`, and the operators ROADMAP E2 lists.
- **Simulation.** `-simulate num=N` runs N traces in all, where TLC runs N on each worker, so that with `num` the counts and the counterexample are the same at any worker count: trace k draws from a generator seeded from `-seed` and k, and results are counted in the order of the traces' numbers, the lowest-numbered violation reported. TLC's random choices are its own, so the traces are not TLC's; the messages are, and a run stopped by SIGINT or SIGTERM ends with them after `The simulation was stopped.`
- **Checkpoints are kripke's own.** A kripke checkpoint is not TLC's and TLC's is not kripke's; each `-recover`s only its own. A kripke checkpoint is taken at a batch boundary rather than mid-level, and records digests of the inputs, so it is refused, not resumed wrongly, after the specification or configuration changed.
- **Workers do not change results.** With several workers TLC's counts, depth and counterexample after a violation depend on timing; kripke's are one worker's for any number of workers ("Breadth first, level by level").
- **The size of the liveness check.** TLC's line before the check, `Checking N branches of temporal properties for the complete state space with M total distinct states`, counts in `M` the nodes of its products with the tableaux; kripke's gives the distinct states and leaves `N branches of` out. Its `Implied-temporal checking--satisfiability problem has N branches.` before the search is TLC's.
- **No `-nowarning`.** TLC follows some warnings with `(Use the -nowarning option to disable this warning.)`; kripke has no such option and leaves the line out. The other lines around the liveness check are TLC's.
- **`RandomElement` and `\cdot`.** TLC's `RandomElement` draws at random, from a generator reseeded at each state from its fingerprint and `-seed`; kripke's choice is a function of the set and `-seed`, the same on every worker and in every evaluation, which a specification may not rely on either way. TLC counts the states between the two halves of `A \cdot B` among the states generated; kripke counts only the states `A \cdot B` leads to, so its states generated are fewer (the distinct states and the depth agree).
- **The first message.** kripke prints `kripke 0.1.0` where TLC prints `TLC2 Version ...`, and no `Parsing file` or `Semantic processing` lines (SANY runs quietly).

## Risks

- **TLC's ordering is intricate.** Exact counts under `CHOOSE`, `SYMMETRY` and enumeration order depend on reproducing TLC's value ordering exactly; tla-mc found `SYMMETRY` with `VIEW` needed TLC's internal ordering too. The oracle harness finds the differences; the references explain them.
- **SANY's XML export has gaps.** F1 found two (above), both worked around. Configuration overrides (`Op <- Other`) are the checker's to apply, by name, and are untested until K1.
- **SANY's variable order must be reproduced by kripke's parser.** TLC's state printing, and anything else that follows TLC's variable order, depends on it; P1 has to find out how SANY orders declarations.
- **The fingerprint store is the hardest part to get right and fast.** Spike S1 measured it before the disk tier (above); the store gets property tests against a plain `HashSet`.
- **Others are moving fast.** At least five native TLA+ checkers appeared between September and November 2026 (REFERENCES.md). Kripke's reasons to exist are the improvements above, fit to the user's models, and its conventions; if one of them makes kripke's goals moot, that is worth knowing early.
