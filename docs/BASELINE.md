# Kripke: Baseline

2026-11-22 · Companion to [DESIGN.md](DESIGN.md)

TLC's numbers on the models kripke is first measured against, so that every kripke measurement has a TLC run on the same machine to compare with. Rows are added, never edited; a rerun is a new row with its date.

Many rows name models of the project kripke was written for, bulkhead: `L1_*`, `L2_*`, `DrF_*`, `DrR_*` and its spikes S12, S16 and S20. Those models are that project's and are not in this repository; the rows stay as what was measured. The rows on tlaplus/Examples' models (`MCBoulanger`, `ElevatorSafetyMedium`, `MultiPaxos_MC`, `SlushLarge`, `EWD998` and others) can be repeated from a checkout of it.

## Machine

The 16-core machine: AMD Ryzen Threadripper 1950X (16 cores as the kernel counts them), 62 GB of memory, NVMe disk, Linux 6.8. TLC 2026.02.28 (rev b9e4b69) on Temurin OpenJDK 21, `-XX:+UseParallelGC`.

None of the rows below was taken on an idle machine: the runs were made for their results, often several at once. They are the baseline as it stands, not a benchmark; ROADMAP K1's exit takes TLC and kripke on the same idle machine.

## Exhaustive runs

From that project's record of what it verified and its run logs (configurations as committed there on each date).

| Date | Spec / config | Workers | Distinct states | Generated | Depth | Time | Collision estimate | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-10-11 | FailoverL2 / `L2_Crashes_Fixed1` | 16 | 147,491,679 | | 310 | 16 min 20 s | 0.00064 | `scripts/check.sh` running alongside for part of it |
| 2026-10-11 to 13 | FailoverL2 / `L2_NoSerial` | 16 | 648,649,768 | | 311 | 1 h 09 min | 0.018 | `-fp 95` |
| 2026-10-11 to 13 | FailoverL2 / `L2_Links_Fixed_loss2` | 16 | 5,551,730,526 | | 362 | 11 h 58 min | 1.0 | `-fp 88` |
| 2026-10-11 to 13 | FailoverL2 / `L2_Crashes_Fixed` | 16 | 7,887,243,231 | | 334 | 18 h 07 min | 1.0 | `-fp 77`; about 250 GB of disk |
| 2026-11-21 to 22 | DrFailover / `DrF_Apart_Site1_Link` | 12 | 5,786,226,695 | 9,790,461,065 | 392 | 16 h 02 min | 1.3 (optimistic) | `-fp 16`, 27,307 MB heap, `-checkpoint 30` |

## Throughput and disk during a run

DrFailover / `DrF_Apart_Site1_DCrash`, 12 workers, `-Xmx30g`, `-checkpoint 30`, observed 2026-11-22 from 12:03 to 12:32 while it ran:

- **Rate:** 10.7 to 11.8 million states generated and 6.8 to 7.2 million distinct states per minute (about 115,000 distinct states a second), at 0.78 to 0.96 billion distinct states.
- **Disk (metadir)**, at 958,385,411 distinct states with 38,488,436 on the queue: 68 GB, of which 52 GB queue files, 12 GB trace (`.st`), 4.1 GB fingerprints on disk (`MSBDiskFPSet`), 5.5 MB checkpoint records.
- **Memory:** 28.5 GB resident.

## Checkpoints

From `DrF_Apart_Site1_Link`'s log (2026-11-21): each checkpoint, every 30 minutes, stops progress reports for about 60 seconds (18:43:48 to 18:44:48 at 235 million distinct states; 19:13:48 to 19:14:51 at 466 million). About 3% of the run, more as the state space grows.

## Simulation

| Date | Spec / config | Workers | Traces | States | Time | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-10 | PairReplication / `Sim2Design` | 12 | about 9.4 million | 575 million | 30 min | spike S20's README |
| 2026-10-16 | FailoverL2 / `L2_Links_Fixed` | 4 | 536,362 | 326,984,820 | 30 min | traces up to 400 steps, `-deadlock`, three runs at once on an otherwise idle machine |
| 2026-10-16 | FailoverL2 / `L2_NoSerial` (no operator confirmations) | 4 | 735,149 | 398,701,065 | 30 min | as above |

## Kripke

### Evaluator against TLC, one worker (2026-11-22)

The 16-core machine, idle (load under 1), one run each. TLC is a whole `java -jar tla2tools.jar -workers 1` run: JVM start, parsing, search. Kripke is SANY's XML export (a JVM of its own), then kripke-eval's search through the test BFS in `crates/kripke-eval/tests/common` (release build), which keys its seen set by each state's full encoding; ROADMAP K1 replaces it. Every row gives TLC's verdict and counts exactly. TLC rows marked * were taken while a 12-worker TLC run used the machine.

| Config | Distinct / generated | TLC | Kripke: SANY + search | Kripke after the select and EXCEPT fixes |
| --- | --- | --- | --- | --- |
| `L1_Safe` | 2,728 / 20,821 | 0.9 s | 0.37 + 0.22 s | |
| `L1_Adversarial` | 6,096 / 47,681 | 1.6 s* | 0.36 + 0.45 s | |
| `s20.Vac_Truncate` | 7,060 / 17,043 | 1.8 s* | 0.53 + 0.62 s | |
| `L2_Vacuity` | 12,619 / 15,795 | 1.9 s* | 0.54 + 0.87 s | |
| `DrR_Vac_Failback` | 118,330 / 349,141 | 6.5 s | 0.56 + 9.4 s | 0.55 + 7.1 s, 0.3 GB peak |
| `DrF_Vac_Leased` | 1,849,568 / 2,770,378 | 67.8 s, 5.9 GB peak (14 GB heap) | 0.63 + 146 s, 8.6 GB peak | 0.61 + 118 s, 8.6 GB peak |

- **Small models:** kripke finishes in under a second; TLC's 1 to 2 s is mostly the JVM starting and parsing.
- **Large models:** TLC sustains about 41,000 generated states a second on `DrF_Vac_Leased`, kripke about 23,500 after the fixes (19,000 before).
- **Memory:** kripke's peak is the test BFS's seen set, each state's full encoding in a `HashSet`, against TLC's 8-byte fingerprints.

Profiled with `perf` on `DrR_Vac_Failback` (after the fixes, inclusive time within kripke's process): about 24% encoding states for the test BFS's seen set, about 43% evaluating guards, about 10% collecting the arguments of standard-module operators into vectors. Before the fixes, about a fifth went to copying a function's pairs to apply it or update it with `EXCEPT` (`epoch[n]` over model values, `q[<<n, m>>]`).

### The `kripke` binary, one worker (2026-11-22)

The same machine, load about 1.5. A whole `kripke -deadlock` run: SANY's export, then the search with its fingerprint set (16 bytes and a parent index per state) in place of the test BFS's encodings. Counts and verdicts as TLC's.

| Config | kripke | TLC (above) |
| --- | --- | --- |
| `DrR_Vac_Failback` | 6.2 s, 0.17 GB peak | 6.5 s |
| `DrF_Vac_Leased` | 93.9 s, 1.19 GB peak | 67.8 s, 5.9 GB peak (14 GB heap) |

### Workers (2026-11-22)

`DrF_Vac_Leased` (1,849,568 distinct states at its violation), the same machine, load under 1, whole runs. Kripke's counts are the same at every worker count; TLC's, after a violation with several workers, are not (it stops earlier, at 1,639,943 distinct states with 12 workers and 1,494,206 with 16), so the fair comparison is states generated a second.

| Workers | kripke, glibc malloc | kripke, mimalloc | TLC |
| --- | --- | --- | --- |
| 1 | 116.6 s | 94.6 s, 1.5 GB | 67.8 s |
| 4 | 43.3 s | | |
| 8 | 28.6 s | | |
| 12 | 23.1 s | 20.5 s, 1.5 GB | 14.1 s (2,445,031 generated), 6.0 GB |
| 16 | 20.3 s | | 13.3 s (2,227,580 generated) |

At 12 workers kripke generates about 135,000 states a second and TLC about 174,000.

### Evaluator (E3, 2026-11-22)

The same machine, one worker, the search alone (`-xml` from a saved SANY export, which takes about 0.6 s more in a whole run). The machine was running other work (load 1 to 9), so the build before E3 (the K2 commit) and the one after were run in turn, best and worst of each given. Counts as TLC's in every run.

| Config | before E3 | after E3 | TLC, whole run (above) |
| --- | --- | --- | --- |
| `DrR_Vac_Failback` | 7.37 to 7.61 s (10 runs) | 4.47 to 4.63 s (3 runs) | 6.5 s |
| `DrF_Vac_Leased` | 101.1 s (1 run) | 68.6 to 69.2 s (2 runs) | 67.8 s |

What each change gave, measured as it went in (`DrR_Vac_Failback` unless named): functions' pairs iterated in place rather than copied, for encoding, comparison and membership, 7.85 to 6.20 s as whole runs, 5.6 s for the search alone; string literals resolved to symbols once and overrides kept in a table by definition, 5.6 to 5.5 s; thunks and `LET` definitions without parameters keeping their values, with standard-module operators' arguments on the stack, 5.5 to 4.8 s; one buffer for a state's successors across its actions, and quantifier bindings iterated rather than collected, 4.8 to 4.5 s. On `DrF_Vac_Leased`, after those: functions built from bindings without sorting their arguments, 77 to 75 and 77 s (within the noise); tuples and records compared for equality element by element, and a value equal to itself without comparing, 75 to 69 s.

### Checkpoints (K4, 2026-11-22)

`DrF_Vac_Leased`, the same machine (load about 10 from other work), `-xml` from a saved SANY export. A run on one worker with `-checkpoint 1` wrote its first checkpoint at 60 s and was killed with SIGKILL just after; `-recover` at 12 workers finished it. Its verdict, counts and counterexample (1,644 lines of output, times left out) were the uninterrupted run's.

| What | Measured |
| --- | --- |
| The checkpoint: at | 1,572,479 distinct states, 224,055 to expand |
| The search's wait while it was written | 1.24 s |
| `log.bin` | 31.4 MB (20 bytes an entry) |
| `states-1.bin` | 175 MB (about 780 bytes a state) |
| `-recover` at 12 workers, reading the checkpoint and finishing | 5.3 s, 2.8 GB peak (1.5 GB uninterrupted: states read back share no values, ROADMAP K4b) |

### Workers, continued (K2b, 2026-11-22)

`DrF_Vac_Leased`, the same machine, load 0 to 3, `-xml` from a saved SANY export, whole runs. Counts as TLC's at one worker, and the same at every worker count.

| Workers | before K2b | after K2b | CPU used after | TLC (above) |
| --- | --- | --- | --- | --- |
| 1 | 68.3 s | 63.6 s | 99% | 67.8 s |
| 4 | 28.7 s | 21.1 s | 366% | |
| 8 | 19.0 s | 12.1 s | 677% | |
| 12 | 16.0 s | 9.2 s | 937% | 14.1 s (2,445,031 generated) |
| 16 | 14.2 s | 7.5 s | 1,183% | 13.3 s (2,227,580 generated) |

At 12 workers kripke generates about 301,000 states a second and TLC about 174,000. `DrR_Vac_Failback`: 4.13 s on one worker, 0.77 s on 12.

Before K2b, a 12-worker run (16.0 s) spent, on the main thread: 2.75 s freeing each batch's successors, 1.70 s freeing each finished level, 0.66 s deciding which successors are new, 0.25 s on the first violation and the counts. Its parallel phases took 1.7 times the cycles of one worker's: workers contended for the reference counts of values shared between threads. What each change gave at 12 workers, measured as it went in:

| Change | 12 workers | 16 workers |
| --- | --- | --- |
| K2, as committed | 16.0 s | 14.2 s |
| Batches and finished levels freed by the workers | 12.2 s | 10.7 s |
| Each thread its own copy of the constants (definitions computed once, the configuration's values) | 10.5 s | 9.0 s |
| Successors already seen dropped, and invariants checked, by the worker that made them (one parallel phase fewer) | 9.9 s | 8.5 s |
| A variable's function read in place for `f[x]` and `r.h`, not copied | 9.5 s | 8.2 s |
| Batches of 16,384 states rather than 4,096 | 9.1 s | 7.5 s |

After K2b the 12-worker run takes 1.35 times one worker's CPU time, most of it in touching states another thread made (cloning, encoding and freeing their values).

### Queue (K3a, 2026-11-22)

`DrF_Vac_Leased`, the same machine, load 1 to 2, `-xml` from a saved SANY export, whole runs. The queue holds collapse rows instead of states. Output identical to the runs above at every worker count.

| | before K3a (K2b) | after K3a | TLC (above) |
| --- | --- | --- | --- |
| 1 worker | 63.6 s, 1.52 GB peak | 64.5 s, 0.30 GB | 67.8 s, 5.9 GB |
| 12 workers | 9.2 s, 1.57 GB | 7.5 s, 0.41 GB | 14.1 s, 6.0 GB |
| 16 workers | 7.5 s, 1.59 GB | 6.0 s, 0.43 GB | 13.3 s |

`DrR_Vac_Failback`: 4.44 s and 0.18 GB on one worker, 0.62 s on 12. A checkpoint of `DrF_Vac_Leased` at 1,732,315 distinct states with 256,915 to expand: `states-1.bin` 11.9 MB (175 MB in K4's format at 1.57 million states), the search's wait 0.17 s (1.24 s); `-recover` on 12 workers 0.86 s to the end, 0.38 GB peak (2.8 GB), with the uninterrupted run's output.

### Manyan (2026-11-22)

Manyan 0.16.1 (REFERENCES.md), built from source on the same machine, load about 1.4, reading the `.tla` files with its own parser. Both configurations gave TLC's verdict, states generated, distinct states, states left and depth. Kripke's are K3a's rows, its search alone (`-xml`).

| Config | Workers | manyan | kripke | TLC (above) |
| --- | --- | --- | --- | --- |
| `DrR_Vac_Failback` | 1 | 2.09 s, 17 MB peak (plain build 2.07 s) | 4.44 s, 0.18 GB | 6.5 s |
| `DrR_Vac_Failback` | 12 | 0.23 s, 24 MB | 0.62 s | |
| `DrF_Vac_Leased` | 1 | 29.5 s, 0.22 GB (plain build 30.4 s) | 64.5 s, 0.30 GB | 67.8 s, 5.9 GB |
| `DrF_Vac_Leased` | 12 | 2.77 s, 0.27 GB, 1,116% CPU | 7.5 s, 0.41 GB | 14.1 s |
| `DrF_Vac_Leased` | 16 | 2.20 s, 1,435% CPU | 6.0 s | 13.3 s |

Where the time goes on `DrF_Vac_Leased`, one worker, `perf` samples grouped by function into kinds of work (seconds of the run):

| Work | kripke | manyan |
| --- | --- | --- |
| Evaluating expressions | 25.5 | 9.0 |
| Allocating and freeing, reference counts | 15.7 | 1.7 |
| Fingerprints and the set of seen states | 10.0 | 1.3 |
| Walking actions (assignments, `UNCHANGED`) | 7.1 | 6.5 |
| The queue's encoding (manyan: its store of every state) | 1.9 | 8.8 |
| The rest | 4.3 | 2.2 |

Manyan's fingerprints are 64 bits, TLC's width; its workers are forked processes, which share no reference counts.

### Fingerprints from the queue's tables (E3b, 2026-11-23)

The same machine, load about 1, `-xml` from a saved SANY export, whole runs. Each value in the queue's tables keeps its fingerprint hash, so an expanded state's variables are not encoded again for its successors' fingerprints. Output identical to K3a's at every worker count.

| Config | Workers | K3a | now |
| --- | --- | --- | --- |
| `DrF_Vac_Leased` | 1 | 64.5 s | 57.8 s, 0.29 GB |
| `DrF_Vac_Leased` | 12 | 7.5 s | 6.9 s |
| `DrF_Vac_Leased` | 16 | 6.0 s | 5.5 s |
| `DrR_Vac_Failback` | 1 | 4.44 s | 4.33 s |
| `DrR_Vac_Failback` | 12 | 0.62 s | 0.59 s |

Profiled as in "Manyan" on `DrF_Vac_Leased`, one worker: fingerprints and the set of seen states 3.9 s (10.0 before), most of it encoding successors' changed variables.

### Evaluator frames and results (E3b, 2026-11-23)

The same machine, load 1.5 to 2.5, `-xml` from a saved SANY export, whole runs; each row the median of runs alternating with the build before (three for `DrF_Vac_Leased`, five for `DrR_Vac_Failback`). Output identical to the build before's at 1 and 12 workers on all 36 bulkhead configurations of the determinism check.

| Config | Workers | before | now |
| --- | --- | --- | --- |
| `DrF_Vac_Leased` | 1 | 57.9 s, 0.29 GB | 56.1 s, 0.29 GB |
| `DrF_Vac_Leased` | 12 | 6.88 s | 6.73 s |
| `DrF_Vac_Leased` | 16 | 5.49 s | 5.38 s |
| `DrR_Vac_Failback` | 1 | 4.31 s | 4.13 s |
| `DrR_Vac_Failback` | 12 | 0.60 s | 0.56 s |

Each step against the one before it, `DrF_Vac_Leased` on one worker:

| Step | before | after |
| --- | --- | --- |
| Frames on a vector made for each evaluation, not an `Arc` each | 57.6 s | 59.2 s |
| The vector kept by each worker (`Scratch`) | 57.6 s | 57.8 s |
| `UNCHANGED`'s variables on a reused list; `EXCEPT`, short tuples and successor states built in one allocation | 58.4 s | 56.3 s |
| The common built-in operators apart from the rest: `builtin`'s frame 4,296 bytes, now 920 | 56.7 s | 55.9 s |
| Errors boxed: `eval`'s result 64 bytes, now 24; `builtin`'s frame 424 bytes | 56.0 s | 54.8 s |

With frames copied from each action for each state, `DrR_Vac_Failback` took 4.93 s on one worker against 4.30 before; read in place, 4.13. Counted on `DrF_Vac_Leased`, one worker: 127 million frames pushed, 173 million lookups, 240 million frames walked by them (1.4 a lookup).

### Trace log on disk (K3d, 2026-11-23)

`DrF_Vac_Leased`, the same machine, load about 1, `-xml` from a saved SANY export, `-checkpoint 0`, one run each. Output identical to the build before's at 1 and 12 workers. The build with a cap of 4,096 entries (the default is 4 million, past this run's 1.85 million) writes all but the last 2,272 entries to `log.bin`.

| Build | Workers | Time | Peak memory | `log.bin` |
| --- | --- | --- | --- | --- |
| before (32 bytes an entry in memory) | 1 | 55.7 s | 294 MB | |
| now, log in memory (24 bytes an entry) | 1 | 55.5 s | 284 MB | |
| now, cap 4,096 | 1 | 55.4 s | 239 MB | 38.8 MB (21 bytes an entry) |
| before | 12 | 6.73 s | 401 MB | |
| now, log in memory | 12 | 6.63 s | 388 MB | |
| now, cap 4,096 | 12 | 6.67 s | 347 MB | 38.8 MB |

Killed and recovered with the cap of 4,096: on one worker pinned to one core beside a busy loop, so that `-checkpoint 1` fell inside the run, killed with SIGKILL after its first checkpoint (1,026,640 distinct states, 135,506 to expand; `log.bin` 21.6 MB, `states-1.bin` 6.9 MB); `-recover` at 12 workers read the log through and finished in 3.25 s, 356 MB peak. Its verdict, counts and counterexample were the uninterrupted run's.

### Fingerprint store (K3c, 2026-11-23)

**Duplicates of states on disk.** `L2_Crashes_Fixed1` (FailoverL2 as of bulkhead's last commit, Oct 31), 16 workers, with each fingerprint's place in the log recorded in a measurement build. Of 445,710,149 states generated, 156,946,368 were duplicates. A duplicate's original is on disk if a table of M entries, written out whole when full, was written after the original was found:

| M | Tables a run | Duplicates of states on disk | Of states generated |
| --- | --- | --- | --- |
| 2²² | 69 | 75,078,467 (47.8%) | 16.8% |
| 2²⁴ | 17 | 38,658,057 (24.6%) | 8.7% |
| 2²⁵ | 8.6 | 25,229,603 (16.1%) | 5.7% |
| 2²⁶ | 4.3 | 13,186,660 (8.4%) | 3.0% |
| 2²⁷ | 2.2 | 5,999,844 (3.8%) | 1.3% |

By age (states found since the original): 30.3 million under 8, 25.4 and 20.2 million in [2²⁰, 2²¹) and [2²¹, 2²²), 7.5 million at 2²⁵ or more, 170,556 at 2²⁶ or more.

**Whole runs.** The same configuration, the same machine, load 3 to 12 from the runs before, `-checkpoint 0`. TLC (2026.02.28, `-Xmx24g`, its default `-fpmem`) and kripke give the same counts: 288,754,513 distinct states, 445,710,149 generated, depth 340, no error (bulkhead's VERIFICATION.md, from before the model's last changes, gives 147,491,679 to 154,973,387 at depth 310).

| Checker | Time | Peak memory | Seen states on disk | Collision estimate |
| --- | --- | --- | --- | --- |
| TLC, 16 workers | 31 min 29 s | | | 0.0025 |
| kripke, 16 workers, `-fpmem` 0.25 (table 2³⁰ slots, used from 268 million states) | 14 min 55 s | 20.5 GB | none | 1.1 × 10⁻⁹ |
| kripke, 16 workers, `-fpmem 0.017` (table 2²⁷ slots) | 14 min 36 s | 4.5 GB | 2 runs, 2.2 GB (11 bytes a key) | 8.6 × 10⁻⁹ |

The default run's peak is the move into the table at 268 million states, when both the `HashSet` and the table are full size.

**`DrF_Vac_Leased`**, `-xml`, one run each, output identical to the build before's at 1 and 12 workers, including with a table small enough to write 4 runs:

| Build | 1 worker | 12 workers |
| --- | --- | --- |
| before | 55.45 s, 294 MB | 6.71 s, 400 MB |
| now | 55.51 s, 288 MB | 6.69 s, 401 MB |
| now, `-fpmem 0.00007` (2¹⁹ slots, 4 runs) | 56.46 s, 190 MB | 6.73 s, 292 MB |

### Phase 2's exit run (2026-11-23 to 24)

`DrF_Apart_Site1_Link` (bulkhead's DrFailover as committed 2026-11-21, unchanged since TLC's run), the 16-core machine idle otherwise, kripke at the K3c commit with TLC's options of that run (`-deadlock -checkpoint 30`, `nice -n 10`) on 16 workers, the default `-fpmem` (a table of 2³⁰ slots), SANY from tla2tools.jar. Killed with SIGKILL 3 h 05 min in, five minutes after its sixth checkpoint, and recovered with `-recover` (`~/tla-runs/kripke-2026-11-24`: the driver, both logs, samples every 30 s).

| | TLC (2026-11-21 to 22) | kripke |
| --- | --- | --- |
| Verdict | no error | no error |
| States generated | 9,790,461,065 | 9,790,461,065 |
| Distinct states | 5,786,226,695 | 5,786,226,695 |
| Depth | 392 | 392 |
| Workers | 12, `-fp 16` | 16 |
| Time | 16 h 02 min, uninterrupted | 7 h 05 min wall, kill and recovery included: 3 h 05 min 40 s, then 3 h 58 min 29 s recovered |
| Peak memory | 27,307 MB heap | 23.8 GB resident (20.2 GB before the kill) |
| Least memory free during the run | | 37.8 GB of 62 |
| Peak disk | 68 GB at 38.5 million queued states (BASELINE above) | 182 GB: the trace log (121.5 GB, 21 bytes a state), 7 fingerprint runs (about 8.7 GB each), the states file |
| Collision estimate | 1.3 (optimistic), 1.0 (actual fingerprints) | 4.3 × 10⁻⁷ (85 bits kept) |

- **The kill.** The sixth checkpoint (2,689,086,460 distinct states, level 156, 24,349,747 to expand) completed at 00:00:58; the kill came at 2,759,397,206 distinct, so about five minutes' work was done twice. Recovery rebuilt the set of seen states from `log.bin` on one thread, writing new runs as it filled, and resumed about 16 minutes after the restart; checkpoints hard-linking the runs would remove most of that (ROADMAP K3c).
- **Pace.** About 16 million distinct states a minute (27 million generated) in the first hour, 14 to 15 million through most of the run, 12 million at the end; 2.2 times TLC's pace at the same distinct count throughout, and the queue the same as TLC's there to within a few hundred thousand states (peaks of 42.5 million near 1.1 billion states and 30.6 million near 3.4 billion).
- **Writing a fingerprint run** (about 800 million keys) paused the search about 3 minutes each, seven times; lookups of duplicates on disk did not show in the pace.
- **The estimate before the run** was 7 to 10 hours, 20 to 25 GB, about 200 GB.


### Phase 2 in TLC's order (2026-11-24)

The same machine, `-xml` from a saved SANY export, whole runs; each row the median of runs alternating with the build before (three for `DrF_Vac_Leased`, five for `DrR_Vac_Failback`), load 4 to 7 from another build. Output identical to the build before's at 1 and 12 workers on all 36 bulkhead configurations of the determinism check.

| Config | Workers | before | now |
| --- | --- | --- | --- |
| `DrF_Vac_Leased` | 1 | 55.8 s, 287 MB | 54.0 s, 278 MB |
| `DrF_Vac_Leased` | 12 | 6.68 s | 6.11 s |
| `DrF_Vac_Leased` | 16 | 5.45 s | 5.00 s |
| `DrR_Vac_Failback` | 1 | 4.20 s, 183 MB | 4.00 s, 160 MB |
| `DrR_Vac_Failback` | 12 | 0.55 s | 0.50 s |

On 16 workers `DrF_Vac_Leased` used 993% CPU before: phase 1 took 3.84 s of the run, phases 2 and 3, on one thread, 1.07 s, and freeing the batches 0.35 s (timers in a measurement build, one run each, load about 1). Each step, phases 2 and 3 on 16 workers:

| Step | Phases 2 and 3 | Run |
| --- | --- | --- |
| before | 1.07 s | 5.42 s |
| The set of seen states and the queue's maps hash fingerprints by folding them, not with SipHash (a third of phase 2) | 0.85 s | 5.18 s |
| Successors 64 bytes, not 288: errors and violations boxed apart, each state's rows in one buffer, states cloned only to report one | 0.64 s | 4.87 s, 1,300% CPU |

What is left of phase 2 is inserting into the set of seen states, reading the successors made on other threads, and growing the next level's rows.

### Values in arenas (E5, 2026-11-24)

The same machine, load 0.8 to 1.7 rising to 6 near the end, `-xml` from a saved SANY export, whole runs; each row the median of runs alternating with the build before (three for `DrF_Vac_Leased`, five for `DrR_Vac_Failback`). Output identical to the build before's at 1 and 12 workers on all 36 bulkhead configurations of the determinism check. Manyan's times are from "Manyan" above; TLC's (2026.02.28) from the first tables: 67.8 s and 14.1 s on `DrF_Vac_Leased`, 6.5 s on `DrR_Vac_Failback`, on one and 12 workers.

| Config | Workers | before | now | manyan |
| --- | --- | --- | --- | --- |
| `DrF_Vac_Leased` | 1 | 54.2 s, 279 MB | 39.9 s, 229 MB | 29.5 s |
| `DrF_Vac_Leased` | 12 | 6.07 s, 383 MB | 4.50 s, 329 MB | 2.77 s |
| `DrF_Vac_Leased` | 16 | 4.86 s | 3.63 s | 2.20 s |
| `DrR_Vac_Failback` | 1 | 3.97 s, 160 MB | 3.08 s, 58 MB | 2.09 s |
| `DrR_Vac_Failback` | 12 | 0.49 s | 0.39 s | 0.23 s |
| `DrR_Vac_Failback` | 16 | 0.42 s | 0.33 s | |

Against manyan: 1.35 and 1.47 times its time on one worker, 1.62 and 1.70 times on 12, 1.65 times on 16 (2.0 to 2.4 times before E3b's last steps and this). Profiled as in "Manyan" on `DrF_Vac_Leased`, one worker: allocating, freeing and dropping went from about a fifth of the samples to about 3.5%; the largest parts left outside evaluation are encoding values for fingerprints and the queue (`encode`, the queue's snapshots and their hashes), about a seventh. Memory fell most on `DrR_Vac_Failback`, where each thread's copies of the tables' values had been most of it.

### Phases 2 and 3 beside the next batch (K2c, 2026-11-24)

The same machine, load 3.5 to 7 from builds running beside, `-xml` from a saved SANY export, whole runs; each row the median of runs alternating with the build before (five, three for `DrF_Vac_Leased` on one worker). Output identical to the build before's at 1 and 12 workers on all 36 bulkhead configurations of the determinism check.

| Config | Workers | before | now | manyan |
| --- | --- | --- | --- | --- |
| `DrF_Vac_Leased` | 1 | 40.65 s | 39.39 s | 29.5 s |
| `DrF_Vac_Leased` | 12 | 4.49 s | 3.94 s | 2.77 s |
| `DrF_Vac_Leased` | 16 | 3.63 s | 3.21 s | 2.20 s |
| `DrR_Vac_Failback` | 1 | 3.07 s | 3.09 s | 2.09 s |
| `DrR_Vac_Failback` | 12 | 0.39 s | 0.38 s | 0.23 s |
| `DrR_Vac_Failback` | 16 | 0.34 s | 0.33 s | |

`DrF_Vac_Leased` on 16 workers is 1.46 times manyan's time (1.65 before), on 12 1.42 times (1.62). Before, timers in a measurement build gave phases 2 and 3 0.59 to 0.74 s of a 16-worker run on one thread. `DrR_Vac_Failback` does not change: most of its levels fit in one batch, and a level's last batch has no next batch to run beside.

### The terminal view (U1, 2026-11-24)

The same machine, load 1.0 to 5.5, `-xml` from a saved SANY export, `-deadlock -checkpoint 0`, whole runs; each row the median of runs alternating between a plain run and `-tui` on a pseudo-terminal of 100 by 30 (five, three for `DrF_Vac_Leased`), the time the `-result` JSON's `seconds`. The view's thread draws four times a second and samples memory, CPU and disk every two seconds; the search reports to it every second instead of every minute. Output identical with and without the view on 42 bulkhead configurations at 4 and 12 workers.

| Config | Workers | plain | `-tui` |
| --- | --- | --- | --- |
| `DrF_Vac_Leased` | 1 | 40.09 s | 40.06 s |
| `DrF_Vac_Leased` | 16 | 3.21 s | 3.24 s |
| `DrR_Vac_Failback` | 1 | 3.18 s | 3.19 s |
| `DrR_Vac_Failback` | 12 | 0.40 s | 0.40 s |

No difference beyond the runs' spread. A first measurement gave `-tui` 0.15 to 0.19 s more on every row: the run's time was taken when the view noticed the search's end, up to a frame (250 ms) after it; it is now taken on the search's thread.

### Profile-guided optimization (E4, 2026-11-25)

The same machine, load under 2, nothing else running; `-xml` from a saved SANY export, `-deadlock`, whole runs; each row the median of runs alternating between the plain release build and the build `scripts/pgo.sh` makes (five, three on one worker), wall time from `/usr/bin/time`. The profile comes from 14 other models of `examples` and `bulkhead`, 60 s each on 4 workers; neither configuration below is among them. Output identical between the builds.

| Config | Workers | plain | PGO |
| --- | --- | --- | --- |
| `DrF_Vac_Leased` | 1 | 41.4 s, 0.21 GB | 36.4 s, 0.21 GB |
| `DrF_Vac_Leased` | 12 | 4.14 s | 3.72 s |
| `DrF_Vac_Leased` | 16 | 3.31 s | 2.99 s |
| `DrR_Vac_Failback` | 1 | 3.30 s | 2.90 s |
| `DrR_Vac_Failback` | 12 | 0.41 s | 0.36 s |

The build the script made on its own (a second training run, the code of the same day) gave 3.73 s against 4.14 s on `DrF_Vac_Leased` at 12 workers. On `MCBinarySearch` of tlaplus/Examples, not trained on either, 8 workers, through SANY: 10.47 s against 10.57 s, most of the run in SANY and the liveness check.

### Corpus results (X2, L1, L2, P1, K5, U2; 2026-11-24 to 25)

Moved here from the roadmap's accounts of finished work on 2026-11-26; the runs are as the roadmap recorded them, on the same machine, shared with other runs.

- **tlaplus/Examples against the manifests (X2).** The 191 exhaustive models, 8 workers, 3 minutes each. 2026-11-24: 68 gave the manifest's result, 108 were refused or differed, 7 ran out of time, 8 have no recorded result; liveness was the cause of 91 refusals, every other cause five or fewer. Two wrong results found and fixed (`SYMMETRY` by the group its permutations generate; `MCFlashWithMutex`). Rerun 2026-11-25 after L1, L2 and E2's fixes: 155 gave the manifest's result, 15 differed, 13 ran out of time, 8 have no recorded result. Of the 15, 7 differ only in depth by one where TLC 2026.02.28 agrees with kripke, stale records: `btree.kvstore` (TLC gives 9, the manifest 11), `PrisonerLightUnknown`, `SpanTree`, `EWD840`, `braf`, `VoteProof`, `ElevatorSafetySmall`. With the fixes after that (2026-11-25, through kripke's own front end): 161 of 191.
- **Liveness (L1, L2).** Of the 98 `examples` models first refused for liveness, 35 gave the manifest's result once L1 was done (one a liveness violation), none a wrong verdict, and 48 needed `~>` (2026-11-24). Spike S12's `Liveness` (2,010,268 distinct states, three quantified properties, 24 of TLC's branches): both pass, at depth 39, kripke in 541 s and 11.3 GB, TLC in 9,861 s (6 workers each, 2026-11-25). All five of bulkhead's liveness configurations give TLC's results.
- **Kripke's own front end (P1).** On tlaplus/Examples it gives the manifest's result on the same 155 models as through SANY (8 workers, 3 minutes each), and on all 36 bulkhead configurations of the determinism check its output is the same as through SANY (12 workers; 2026-11-25).
- **Simulation (K5).** On bulkhead's `L2_Code`, `L2_Crashes_Code` and `L2_Links_Code`, `-simulate` finds bug 1 (`AtMostOneRunning`) within 20 traces of 400 steps, as TLC's simulation does; tlaplus/Examples' three simulation models give their manifests' results (`EWD687a_anim` and `EWD840_anim` a safety violation, `SmokeEWD998` success; 100 traces, 4 workers; 2026-11-25).
- **The estimate of the time left (U2).** A geometric fit of the levels, replayed on the second part of phase 2's exit run (`KRIPKE_REPLAY_LOG`): at each tenth of its 225 minutes it said "growing" five times, and otherwise was 59%, 43% and 30% short, and 6% over at 80%. Fitting 16 or 32 levels instead of 8 was worse (97% to 1,835% over in the last half). Replayed on eight finished runs in `~/tla-runs` (seven of TLC's on bulkhead's DR and S20 models, 40 minutes to 16 hours, and the exit run), at each tenth of each run: an estimate at 22 of the 72 points and "growing" at the rest, on models bounded by a constant (`DrF_Apart_TrustDisk`) until the end; 15 of the 22 short, by 27% to 96%, and 7 over, by 6% to 909%; 9 within 50%. The view gives no estimate since (DESIGN.md, "TLC's command line, TLC's output, and a JSON result").

### Three checkers (R9, 2026-11-26)

The 16-core machine (above), 03:30 to 04:30, nothing else running but a 4-core virtual machine and a browser (about 15% of one core together; load 0.01 before the first run; the O1b comparison was not running). TLC 2026.02.28 (rev b9e4b69), `-XX:+UseParallelGC -Xmx24g`; manyan 0.16.1, commit 9d7a3fb, its profile-guided build (REFERENCES.md); kripke's profile-guided build at 376ce76. Each reads the `.tla` files itself (kripke through its own front end), with a fresh `-metadir`; wall time and peak resident memory from `/usr/bin/time -v`. The DR rows are the median of three runs, the checkers alternating within each round (manyan's three runs came after the others', as a first set used its training binary by mistake); the `L2_Crashes_Fixed1` row is one run each.

Every run gave the same verdict. Kripke and manyan gave the same distinct states, depth and states generated as TLC on one worker on every row (`DrR_Vac_Failback` 118,330 at depth 12, `DrF_Vac_Leased` 1,849,568 at depth 40, both an invariant violated; `L2_Crashes_Fixed1` 288,754,513 at depth 340, 445,710,149 generated, no error). TLC at 12 and 16 workers stops at a violation when a worker reports it, so its counts there vary by run (251,503 to 629,391 distinct on `DrR_Vac_Failback`), and its time is to that point.

| Config | Workers | TLC | manyan | kripke |
| --- | --- | --- | --- | --- |
| `DrR_Vac_Failback` | 1 | 6.34 s, 1.31 GB | 2.08 s, 16 MB | 2.91 s, 59 MB |
| `DrR_Vac_Failback` | 12 | 4.25 s, 4.33 GB | 0.23 s, 23 MB | 0.32 s, 109 MB |
| `DrR_Vac_Failback` | 16 | 4.12 s, 4.28 GB | 0.19 s, 23 MB | 0.26 s, 129 MB |
| `DrF_Vac_Leased` | 1 | 68.95 s, 8.51 GB | 29.64 s, 211 MB | 37.25 s, 211 MB |
| `DrF_Vac_Leased` | 12 | 13.04 s, 8.41 GB | 2.79 s, 268 MB | 3.71 s, 336 MB |
| `DrF_Vac_Leased` | 16 | 11.85 s, 8.35 GB | 2.23 s, 262 MB | 3.03 s, 364 MB |
| `L2_Crashes_Fixed1` | 16 | 31 min 23 s, 15.43 GB | 6 min 59 s, 31.50 GB | 8 min 20 s, 19.80 GB |

Manyan ran `L2_Crashes_Fixed1` under a 48 GB memory limit and finished inside it. Peak memory a distinct state there: manyan about 117 bytes, kripke about 74, TLC about 57 (within a 24 GB heap). Spread of the three runs: within 4% of the median for kripke and manyan, up to 40% for TLC on the violated models at 12 and 16 workers.

### Reachable-set digest (K7, 2026-11-26)

The 16-core machine, 04:30 to 04:52, after R9 above, nothing else running (load 4.4 before the first run, from R9's last; the O1b comparison not running). Kripke's profile-guided build at 376ce76, 16 workers, its own front end. `DrF_Off1` and `L2_Crashes_Fixed1` (bulkhead's VERIFICATION.md: DrFailover with its DR switches off has FailoverL2's states exactly), each through a module extending its specification with `VIEW` the tuple of FailoverL2's 29 variables; `DrF_Off1` with `-deadlock`, as its group runs. Neither uses `SYMMETRY`.

| Config | Distinct states | Generated | Depth | `reached_digest` | Time | Peak memory |
| --- | --- | --- | --- | --- | --- | --- |
| `L2_Crashes_Fixed1`, `VIEW` | 288,754,513 | 445,710,149 | 340 | `02ad6e522a58b3e59aafb1f6c83b6d73` | 10 min 17 s | 19.81 GB |
| `DrF_Off1`, `VIEW` | 288,754,513 | 445,710,149 | 340 | `02ad6e522a58b3e59aafb1f6c83b6d73` | 11 min 25 s | 19.97 GB |

The same digest: the two runs reached the same set of views. Under `VIEW`, `L2_Crashes_Fixed1` took 10 min 17 s against 8 min 20 s without it in R9's row.

### X2's memory (2026-11-26)

The 16-core machine, 05:20 to 05:49, nothing else running (load 4.6 falling to 1.2; the O1b comparison not running). tlaplus/Examples' `MCInnerSerial` (SpecifyingSystems), 1 worker, each under a 40 or 48 GB memory limit: TLC 2026.02.28 (`-XX:+UseParallelGC -Xmx24g`) and kripke's profile-guided build at 376ce76 through its own front end. Both pass with 195 distinct states, 6,181 generated, depth 5. The 8-worker row is the same build, 03:04 that night (load falling from 15 after a run).

| Checker | Workers | Time | Peak memory |
| --- | --- | --- | --- |
| TLC | 1 | 10 min 38 s | 1.48 GB |
| kripke | 1 | 17 min 29 s | 6.77 GB |
| kripke | 8 | 2 min 32 s | 39.33 GB |

`detector_chan96`'s `EnvironmentController` under kripke, 1 worker, 40 GB limit: stopped by the limit 33 s after its one initial state. ROADMAP X2 says why both use so much.

`MultiPaxos_MC` (MultiPaxos-SMR, `SYMMETRY` over 3 replicas and 2 writes), 16 workers, both passing with 37,078,209 distinct states at depth 37, the machine otherwise idle: kripke's profile-guided build at 376ce76, 1,614.8 s (26 min 55 s; through `kripke-oracle`, 05:50, peak not recorded); TLC 2026.02.28, `-Xmx24g`, 7 min 17 s and 10.36 GB peak (06:31, load 7.6 falling from kripke's run). ROADMAP X2 has where kripke's time goes.

### Simulation's throughput (K5, 2026-11-26)

The 16-core machine, 16:25 to 16:47, nothing else running but the runs below, one after another (load 15.5 falling at the first, from a run that had just ended; 4 to 5 at the others). Bulkhead's FailoverL2 / `L2_Links_Fixed`, `-simulate` with 100,000 traces of at most 400 steps, `-deadlock`: TLC 2026.02.28 with `num=` divided by the workers (its `num` is per worker; DESIGN.md, "Simulation"), `-XX:+UseParallelGC -Xmx16g`; kripke's profile-guided build of a47b8e9 (`num=100000`). Time and peak memory from `/usr/bin/time`, whole runs.

| Checker | Workers | Time | States checked | Peak memory |
| --- | --- | --- | --- | --- |
| TLC | 4 | 345.0 s | 60,976,244 | 3.53 GB |
| kripke | 4 | 250.5 s | 60,756,802 | 0.28 GB |
| TLC | 4 | 336.2 s | 60,965,132 | 3.51 GB |
| kripke | 4 | 244.8 s | 60,764,402 | 0.28 GB |
| TLC | 16 | 92.0 s | 60,971,628 | 5.73 GB |
| kripke | 16 | 66.4 s | 60,760,881 | 0.45 GB |

- **Pace:** kripke takes about 0.72 of TLC's time at 4 and at 16 workers, in about a twelfth of its memory.
- **The same work:** both check about 61 million states for the 100,000 traces (0.3% apart). Each trace of kripke's runs to 400 steps; TLC reports a mean length of 361 at 4 workers and 314 at 16 for the same number of states checked, so its length statistic is not the mean of the traces' lengths, and the two are not compared.

### The idle-machine window (X2a, E3b; 2026-11-26)

The 16-core machine, 17:38 to 19:29, nothing else running but the runs below, one after another (load 1.2 at the start; the load column of each row is the one-minute average left by the run before). Kripke's profile-guided builds of a47b8e9 (before) and of 8d45242 (after, with the day's symmetric fingerprints), alternating where a group has several runs; TLC 2026.02.28 with `-XX:+UseParallelGC -Xmx24g`. Whole runs through kripke's own front end, time and peak memory from `/usr/bin/time`, each under a 40 GB limit. Every pair gives the same verdict and counts.

Models with `SYMMETRY`, 16 workers:

| Model | Distinct states | Before | After | TLC |
| --- | --- | --- | --- | --- |
| `MultiPaxos_MC` (12 permutations) | 37,078,209, depth 37 | 1,670.0 s, 4.63 GB | 1,044.3 s, 4.99 GB | 455.8 s, 10.87 GB |
| `MCCheckpointCoordination` (3 runs each) | 901,692, depth 29 | 71.5 to 72.1 s, 0.34 GB | 36.4 to 36.6 s, 0.33 GB | |
| `MCKVSSafetyMedium` | 17,220,672, depth 22 | 206.9 s, 0.96 GB | 168.8 s, 0.97 GB | |

No `SYMMETRY`: bulkhead's `DrF_Vac_Leased` (`-deadlock`, its violation at 1,849,568 distinct states), 5 runs each, alternating:

| Workers | Before | After |
| --- | --- | --- |
| 1 | 37.12 to 37.35 s, mean 37.23 s, 0.21 GB | 37.01 to 37.47 s, mean 37.19 s, 0.22 GB |
| 16 | 3.01 to 3.18 s, mean 3.12 s, 0.36 GB | 3.02 to 3.14 s, mean 3.09 s, 0.36 GB |

`ElevatorSafetyMedium` (MultiCarElevator), the model where one-minute runs had found kripke at about 0.8 of TLC's pace: whole runs, both passing with 17,997,111 distinct states, 120,792,180 generated, depth 54.

| Workers | kripke (after) | TLC |
| --- | --- | --- |
| 1 | 966.9 s, 0.90 GB | 977.1 s, 4.85 GB |
| 8 | 138.2 s, 0.97 GB | 134.8 s, 9.87 GB |
| 16 | 75.2 s, 1.02 GB | 87.8 s, 10.20 GB |

- **Symmetry:** the day's fingerprints take `MultiPaxos_MC` from 1,670 s to 1,044 s (0.63), `MCCheckpointCoordination` to 0.51 of its time and `MCKVSSafetyMedium` to 0.82, in the same memory. `MultiPaxos_MC` is still 2.3 times TLC's time (3.7 times before).
- **No symmetry:** `DrF_Vac_Leased` within its run-to-run spread at 1 and 16 workers.
- **ElevatorSafetyMedium:** level with TLC over whole runs at 1 and 8 workers and faster at 16, in a tenth of its memory at 8 and 16; the one-minute figures, on a shared machine, do not hold over a whole run.

### The behavior graph's steps (2026-11-27)

The 16-core machine shared with one TLC run at one worker and a build (load 9 to 10), 00:46 to 00:50. `EWD998` (tlaplus/Examples, `N = 4`, its `Liveness` and `TDSpec` properties), 8 workers, two minutes each under a 20 GB limit, peak memory from `/usr/bin/time`; release builds of 6e33129 and of the same with a step of the behavior graph in 24 bytes rather than 48 (its target's fingerprint as two words rather than an `Option<u128>`, whose alignment doubled it). The same configuration without its two properties, the profile-guided build of 8d45242 (00:36): 9,107,514 distinct states in 0.75 GB, about 82 bytes a state.

| Build | Distinct states at two minutes | Peak memory | Bytes a state |
| --- | --- | --- | --- |
| 6e33129 | 5,133,140 | 2.96 GB | 576 |
| steps in 24 bytes | 5,189,436 | 1.40 GB | 270 |

- **Where it went:** the behavior graph took about 490 of the 576 bytes a state (EWD998 makes about 6.6 successors a state, each step kept); it now takes about 190.
- **EWD998 whole:** at 47 million distinct states, where the 32 GB limit stopped it (ROADMAP X2), that is about 13 GB rather than 27.

### MCBoulanger at one worker (E3b, 2026-11-27)

The 16-core machine idle, 04:54 to 05:03. `MCBoulanger` (tlaplus/Examples, Bakery-Boulangerie, its configuration as given), one worker each, run side by side, each pinned to a core of its own (`taskset`; TLC's JVM threads on its one core), peak memory from `/usr/bin/time`: kripke's profile-guided build of 8d45242 and TLC 2026.02.28 (`-XX:+UseParallelGC -Xmx24g`, SANY's library path given). Both pass with 63,482,135 states generated, 7,866,982 distinct, depth 84.

| Checker | Time | Peak memory | States generated a minute (steady) |
| --- | --- | --- | --- |
| kripke | 540.5 s | 0.47 GB | about 7.0 million |
| TLC | 320.5 s | 9.11 GB | about 12.4 million |

- **The gap:** kripke takes 1.69 times TLC's time at one worker. TLC's 539.3 s of 2026-11-26 was on the shared machine, which made the two look level.
- **Where kripke's time goes** (`perf`, 60 s, the same build and core): the evaluator, `Model::builtin` 18.5%, `Model::place` 14.6%, `builtin_rest` 13.5%, `Model::eval` 12.3%, `apply_def` 3.1%; set membership 6.8%; sorting to normal form 4.6%; TLC's value comparison and equality 8.1%. As on `ElevatorSafetyMedium`, spread over the interpreter's dispatch with no one place to fix (ROADMAP E3b).

### Fingerprint runs written faster (K3c, 2026-11-27)

The 16-core machine idle. The store alone (`cargo test --release -p kripke-check --lib -- --ignored timing --nocapture`): a table of 2²⁷ slots filled to three quarters with random fingerprints from 16 threads and written as a run of 100.7 million keys, four times over, then 20 million lookups from 16 threads of fingerprints in the runs and of new ones; files on the NVMe disk, each run synced.

| Build | Writing a run | Lookups in 4 runs, on disk | Lookups in 4 runs, new |
| --- | --- | --- | --- |
| 7cf55c1 | 22.5 s | 8.2 s | 3.0 s |
| a Bloom filter in blocks of 512 bits, chunks sorted and blocks coded on rayon's threads | 2.9 to 3.5 s | 8.3 s | 3.0 s |
| and no lock taken to read an empty overflow set | 2.8 s (2 runs) | 7.7 s (2 runs) | 0.5 s (2 runs) |

- **The pause** of phase 2's exit run, about 3 minutes a run of 800 million keys, was the filter's seven probes a key over a gigabyte, on one thread; not measured again at that size.
- **Results:** bulkhead's 60 quick configurations at 16 workers with `-fpmem 0.000002` (a table of 2¹³ slots, a run every 6,144 states) give the output of 7cf55c1 byte for byte, timing lines apart.

### Fingerprint runs merged, the table made as the shards move (K3c, 2026-11-27)

The same harness and machine as the section above, the machine otherwise idle but for a model run at low priority.

| What | Before | Now |
| --- | --- | --- |
| The fourth write of a run of 100.7 million keys, which merges four into one of 403 million | 3.1 s, 4 runs to ask | 16.2 to 16.5 s, 1 run |
| 20 million lookups of new fingerprints, 16 threads, after four writes | 3.0 s in 4 runs (0.5 s in 2 without the lock) | 0.34 s in 1 run |
| The move into a table of 2²⁸ slots (67.1 million fingerprints): resident before, peak during, after | 2.24 GB, about 3.1 GB (the table and a vector of the fingerprints, by their sizes; not measured), 2.14 GB | 2.24 GB, 2.25 GB, 2.14 GB; 6.6 s |

- **A merge** reads and writes about 30 million keys a second on 16 threads, as a write of the table does.
- **Writing a run** held a second copy of its Bloom filter while its sidecar was written (a peak 0.7 GB over the table's 2 GB for a run of 201 million keys); the sidecar is now written a piece at a time.

`L2_Crashes_Fixed1` on 16 workers, the build of the merge (before the move by shards), `-fpmem 0.0005` (a table of 2²² slots, written about 90 times, merged over three levels), `-checkpoint 1`; builds and short runs beside it, so the times are upper bounds:

| Run | Result | Time | Peak memory |
| --- | --- | --- | --- |
| whole | 288,754,513 distinct, 445,710,149 generated, depth 340, no error: BASELINE's ("Fingerprint store") | 616.9 s | 1.58 GB |
| killed with SIGKILL at 250 s (four checkpoints written, four runs on disk, one of them merged), then `-recover` | the same counts and reached-set digest as the whole run | 461.0 s recovered | 1.54 GB |

The recovery reopened the checkpoint's four runs, without rebuilding the set from the log, and the run's directory was empty at the end of both.

### The queue on disk (K3b, 2026-11-27)

The 16-core machine idle, 16 workers, peak memory from `/usr/bin/time`. The 3 × 3 × 3 cube of `examples/` scrambled with seven turns (`R U F' L D2 B R2`: 103,791,228 distinct states and 141,173,191 generated when its solution is found at depth 8, 95,948,272 on the queue) and `HanoiSeq` with 15 disks (14,337,985 distinct states), each through `kripke-puzzle`, the cube also as its model run directly:

| Build | Cube, seven turns | `HanoiSeq`, 15 disks |
| --- | --- | --- |
| before (the merge of fingerprint runs): the queue in memory, a cache of indices a thread | 87.9 s, 23.7 GB | 43.9 s, 7.5 GB |
| the caches bounded to 262,144 entries a thread, blocks past 1 GB of a level on disk | 102.9 s, 8.6 GB (102.5 s and 10.1 GB with the queue in memory) | 41.5 s, 7.0 GB |
| and the tables' indices read without a lock, no caches | 84.8 s, 8.4 GB | 36.7 s, 7.1 GB (with a lock in shards, before the caches went) |

- **Where the memory was** (the search's report with `KRIPKE_MEMORY_REPORT` set): the cube's six tables hold 10,009,302 values, each face about 1.67 million of the 6⁸ it can take, and every thread's cache came to hold most of them; 3,610 blocks of the queue (59 million states) went to disk. `HanoiSeq`'s one table holds every state (14,348,907 values), which the queue on disk does not change (ROADMAP D5).
- **A kill and a recovery** of the cube's run with checkpoints every minute, killed at 70 s (a states file of 2.0 GB, 68 million states to expand): the same verdict, counts and solution as the whole run; 10.1 GB at the recovery's peak, which reads the states file whole.
- **Results elsewhere:** `DrF_Vac_Leased` gives the same result in the same time as 7cf55c1 (3.44 s against 3.48 s on 16 workers, 42.1 s against 42.5 s on one); bulkhead's 60 quick configurations with `-queuemem 0 -fpmem 0.000002` (every block on disk, a fingerprint run every 6,144 states) give 7cf55c1's output byte for byte, timing lines apart.

### The queue on disk, continued (K3b, 2026-11-27)

The same machine, idle, 16 workers, the build of 0be1275 through `kripke-puzzle`: the 3 × 3 × 3 cube scrambled with eight turns (`R U F' L D2 B R2 D'`), which docs/tutorials/cube.md records as not tried, more than the machine's 62 GB.

| Run | Result | Time | Peak memory |
| --- | --- | --- | --- |
| eight turns | solved in 8 turns (`D R2 B' D2 L' F U' R'`), 415,991,370 distinct states; level 8 complete at 100,803,036 states, the literature's count at seven turns | 344.9 s | 16.1 GB |

- **On disk:** 20,457 blocks of the queue (335 million states); the set of seen states stayed in memory (its table of 2³⁰ slots from 268 million states).
- **Recovery a frame at a time** (the build after, checkpoint format 4): the seven-turn run killed at 70 s (a states file of 1.9 GB, 65.5 million states to expand) and recovered peaks at 7.9 GB, where the recovery that read the file whole took 10.1 GB; the same verdict, counts and solution as the whole run (84.0 s, 8.5 GB).

### One variable (D5, 2026-11-27)

The same machine, idle, 16 workers, through `kripke-puzzle`: `HanoiSeq` (tlaplus/Examples), whose one variable is the three pegs.

| Build | 15 disks (14,337,985 states) | 16 disks (43,003,031 states) |
| --- | --- | --- |
| 7cf55c1's layout: every state a value of the variable's table (docs/tutorials/hanoi.md for 16 disks, 2026-11-25; the build before the queue on disk for 15) | 43.9 s, 7.5 GB | 123 s, 25 GB |
| the tables' indices read without a lock | 36.7 s, 7.1 GB | |
| rows that hold the value, no table | 30.0 s, 0.58 GB | 83.8 s, 1.56 GB |

Both solve the puzzle in the fewest moves (32,767 and 65,535), with the tutorial's state counts.

### `L2_Crashes_Fixed1` at the default `-fpmem`, again (K3c, 2026-11-27)

As "Fingerprint store" above (16 workers, `-checkpoint 0`, a table of 2³⁰ slots that the set moves into at 268 million states), the build of ffcbc32, a build at low priority beside it:

| Build | Time | Peak memory | Result |
| --- | --- | --- | --- |
| 2026-11-23 | 14 min 55 s | 20.5 GB | 288,754,513 distinct, 445,710,149 generated, depth 340 |
| ffcbc32 | 9 min 25 s | 9.9 GB | the same, and the reached-set digest of the run with a table of 2²² slots |

The peak is no longer the move: the shards of whole fingerprints before it (268 million at about 34 bytes) and the table after it (8 GB) are never held together. The time is also that of everything since 2026-11-23 (values in arenas, phases 2 and 3 beside the next batch), not of the store alone.

### MCBoulanger, profiled (E3b, 2026-11-27)

The 16-core machine idle, `MCBoulanger` (tlaplus/Examples; 63,482,135 states generated, 7,866,982 distinct, depth 84, no error), one worker pinned to a core, kripke's ordinary release builds (not profile-guided: the profile-guided build of 8d45242 took 540.5 s on 2026-11-27, "MCBoulanger at one worker").

**Counters** (`perf stat`, 60 s each from the start): kripke 448 billion instructions in 222 billion cycles (2.02 a cycle, 1.45% of branches missed), TLC 428 billion in 221 billion (1.93, 0.86%). The two run their instructions equally fast; kripke, at 7.0 million states generated a minute against TLC's 12.4 million, ran nearly twice as many a state.

**Where the time was** (`perf` with call graphs for kripke, Java Flight Recorder's execution samples for TLC): kripke spent 74% of its time under the invariants' check, TLC about 50% (`Worker.doNextCheckInvariants`; most of its samples' stacks are cut at 64 frames, so at least that). TLC checks a state's invariants when it is new; kripke checked them for every successor not yet in the set of seen states, so for each occurrence of a new state among a batch's successors, and each state here is generated eight times. In what was left, sorting sets and comparing values were 14%: `TypeOK`'s and `IInv`'s sets (`{"ncs", "e1", "exit"}`, `[Procs -> Nat]`, `Nat \cup {-1}`) were built again at each evaluation, where TLC evaluates a constant expression once.

| Build | Whole run, one worker | Peak memory |
| --- | --- | --- |
| be06844 (before) | 615.7 s | 0.46 GB |
| 3d72047: a new state's invariants checked once a batch | 440.4 s | 0.48 GB |
| and constant subexpressions evaluated once | 365.8 s | 0.49 GB |
| TLC 2026.02.28 (2026-11-27, "MCBoulanger at one worker") | 320.5 s | 9.11 GB |

The counts are the same in every row. After both, `perf` puts 71% of kripke's time under predicates (invariants 35%, the rest the state constraint, evaluated for each successor), with `Model::builtin` 18% and `Model::place` 13% by themselves.

Checks: bulkhead's 60 quick configurations give 7cf55c1's output byte for byte after each of the two (16 workers; one worker too for the first). tlaplus/Examples against its manifests (8 workers, 30 s a model) with both: 150 the same, 9 different, 24 not compared, as on 2026-11-26 but for `MCKVSSafetySmall`, which now ends within the 30 s.

### Profile-guided builds, 2026-11-26 against 2026-11-27 (E3b)

The 16-core machine idle, 12:46 to 12:57, `scripts/pgo.sh`'s builds of 8d45242 (2026-11-26) and of 058270c (the day's head: a new state's invariants checked once a batch, constant subexpressions evaluated once, and the day's disk tier), `-checkpoint 0`:

| Model | 8d45242 | 058270c | TLC |
| --- | --- | --- | --- |
| `MCBoulanger`, one worker pinned to a core, whole | 540.5 s, 0.47 GB ("MCBoulanger at one worker") | 310.8 s, 0.50 GB | 320.5 s, 9.11 GB |
| `ElevatorSafetyMedium`, one worker pinned, states generated in 125 s (and in its second minute) | 13.72 million (6.66 million) | 17.37 million (8.55 million) | 6.25 million a minute on 2026-11-26, the machine shared |
| `DrF_Vac_Leased`, one worker, whole | 37.27 s, 223 MB | 37.29 s, 209 MB | |
| `DrF_Vac_Leased`, 16 workers, whole | 3.10 s, 362 MB | 3.15 s, 320 MB | |

The counts are the same in each pair. `MCBoulanger` and `ElevatorSafetyMedium` were the two models of `examples` on which kripke was behind TLC at one worker; `DrF_Vac_Leased`, whose states are each generated 1.5 times and whose invariant is small, gains nothing from either change.

### Images kept under symmetry (X2, 2026-11-27)

The 16-core machine idle. tlaplus/Examples' MultiPaxos-SMR under its `SYMMETRY`, the ordinary release builds of 058270c and of the build that keeps a value's images' hashes by the value's hash:

| Model | 058270c | Images kept | TLC |
| --- | --- | --- | --- |
| `MultiPaxos_MC_small`, one worker (343,796 distinct states) | 43.4 s, 156 MB | 24.5 s, 166 MB | |
| `MultiPaxos_MC_small`, 16 workers | 2.97 s | 1.82 s | |
| `MultiPaxos_MC`, 16 workers (37,078,209 distinct states, 101,413,181 generated) | 1,044 s on 2026-11-26, the profile-guided build of 8d45242 ("The idle-machine window"); not run again | 306.7 s, 4.4 GB | 456 s (2026-11-26) |

With `scripts/pgo.sh`'s build of 7c7d3fd (13:40, the machine idle), the build like the one of 2026-11-26's 1,044 s: `MultiPaxos_MC` at 16 workers in 265.8 s and 4.4 GB, 0.58 of TLC's 456 s.

The counts are the manifest's and the same in each pair. That morning's `perf` of `MultiPaxos_MC` (60 s at 16 workers, the build of 8d45242) had `encode` at 35% of the time, `permute` at 23%, `tlc_cmp` at 11%: the images of each successor's changed variables. The 306.7 s is also after the day's other changes (a new state's invariants checked once, constants evaluated once), whose share was not measured apart on this model. Checks: tlaplus/Examples against its manifests (8 workers, 30 s a model) 151 the same, 9 different, 23 not compared: as the build before but for `MCCheckpointCoordination`, under `SYMMETRY` too, which now ends within the 30 s; bulkhead's 60 quick configurations give 7cf55c1's output byte for byte.

### The queue's blocks compressed (K3b, 2026-11-27)

The 16-core machine with a browser in use beside the runs (load 5 to 16), 16 workers, `-checkpoint 0`, the ordinary release builds of 058270c and of the build that compresses the queue's blocks with zstd at level 1; the bytes are the search's own count (`KRIPKE_MEMORY_REPORT`), of blocks as a checkpoint writes them (each state's parent's place, 8 bytes, its row's length and its row) and as written to `queue-N.bin`.

| Run | Blocks on disk | As rows and parents | As written | Time without, with |
| --- | --- | --- | --- | --- |
| `DrF_Vac_Leased`, `-queuemem 0` (every block; 1,849,568 states) | all | 90.2 MB, 48.8 bytes a state | 11.0 MB, 5.9 bytes a state | 3.73 s, 3.84 s |
| the 3 × 3 × 3 cube at seven turns, the default `-queuemem` (59 million states on disk) | 3,610 | 1,568 MB, 26.6 bytes a state | 1,110 MB, 18.8 bytes a state | 96.5 s, 99.5 s |

The cube's rows are six indices into tables of 1.68 million values each, about 21 bits of each index its own: little for zstd to find. Bulkhead's 60 quick configurations with `-queuemem 0 -fpmem 0.000002` give 7cf55c1's output byte for byte.

### `SUBSET`, generated counts and growing variables (2026-11-27, evening)

The 16-core machine shared with a second session's runs and examples A/Bs (load 8 to 16), so the times below are of pairs run back to back, not idle-machine figures. Builds without profile guidance. TLC 2026.02.28, `-XX:+UseParallelGC`.

| Model | What | Before | After | TLC |
| --- | --- | --- | --- | --- |
| `MCInnerSerial`, 1 worker | peak memory, whole run | 6.77 GB (idle, 17 min 29 s) | 62.5 MB (21 min 48 s, shared) | 1.48 GB, 10 min 38 s (idle) |
| `EnvironmentController`, 1 worker, to depth 24 | states generated, time | 420,160, 34.8 s | 48,604, 27.6 s | 48,604, 29.2 s |
| `TLCSailfish2`, 1 worker, at 190,000 distinct states | resident memory | 790 MB | 289 MB | 1.8 GB (heap) |
| `TLCSailfish2`, 1 worker, first minute | states generated a minute | 396,000 to 398,000 | 415,000 to 419,000 | 509,000 |
| `TLCSailfish2`, 1 worker, first minute, profile-guided build of 5bb4f9a beside TLC | states generated a minute | | 557,000 | 508,000 |
| `byzpaxos.VoteProof`, 1 worker | time, generated | 2.1 s, 27,727 | (unchanged) | 18.6 s, 318,877 |

- **`MCInnerSerial`:** quantifiers and filters over a large `SUBSET` one subset at a time in a scratch arena (ROADMAP X2); the same counts. Its time beside the other session's runs says nothing yet about its time idle.
- **`EnvironmentController`:** the next-state action evaluated once every variable has its value, as TLC's `getNextStatesAllAssigned`; before, a `\/` inside `\A m \in inTransit'` after the assignments gave a successor per true disjunct. The same distinct states.
- **`TLCSailfish2`:** memory from a variable whose table grew with the states found now keeping its values in the rows (D5); pace from operator arguments no longer checked for functions over sets that cannot be listed. At about 0.82 of TLC's pace at one worker with a build without profile guidance, and 1.10 times it with the profile-guided build (`scripts/pgo.sh`), the two run side by side.
- **bulkhead's spike S12 `Liveness`** (2,010,268 distinct states, three quantified properties; 6 workers, `-deadlock`, the machine shared): today's build (444719e) 272.4 s and 1.30 GB, the morning's (af81d12) 269.6 s and 1.88 GB, the same counts; on 2026-11-25 it took 541 s and 11.3 GB. The liveness check's edges and a component's steps in arrays (5bb4f9a, ca7495e).
- **`VoteProof`:** TLC walks an action's application of a function it has not made yet; kripke evaluates it, so it generates fewer states, on purpose (DESIGN.md, "Differences from TLC").


### Spike S20's `NoKeepSuffix` at one worker, profile-guided (2026-11-28)

The 16-core machine, 10:05 to 10:24, nothing else running but a browser and the two runs of each pair, side by side (the other session ran only edits; load 7.9 falling to 1.5 at the first pair, from runs that had just ended). Bulkhead's spike S20 `NoKeepSuffix.cfg` (`PairReplication.tla`), one worker, as the oracle's record of TLC runs it (no `-deadlock`). Kripke's profile-guided build (`scripts/pgo.sh`) of c9ba2b0 with the front end's changes then not committed, which change nothing in the search; TLC 2026.02.28, `-XX:+UseParallelGC`. Both find `LeaderComplete` violated at depth 19 after 29,620,656 states generated, 7,597,129 distinct, 2,875,943 left on the queue.

| Pair | kripke | TLC | kripke against TLC |
| --- | --- | --- | --- |
| 1 | 482.0 s, 619 MB | 577.0 s, 5.5 GB | 0.84 of the time, 0.11 of the memory |
| 2 | 482.2 s, 610 MB | 562.3 s, 5.5 GB | 0.86 of the time, 0.11 of the memory |

- **Against the oracle's record:** TLC's 574.5 s at one worker (2026-11-26) is within these two; kripke's build of 2026-11-26 had not finished within 600 s.

### Liveness memory and `MCInnerSerial` (2026-11-28)

The 16-core machine shared with the other session's runs (load 6 to 15), 11:00 to 14:30, peak memory from `/usr/bin/time`, release builds. Peak memory of the same build varied by up to 90 MB from run to run, so each figure is a range or a pair.

`EWD998` (tlaplus/Examples) with `N = 3` (`EWD998N3.cfg`, its `Liveness` property), 8 workers, whole runs, the same counts (11,238,019 generated, 1,520,618 distinct):

| Build | Time | Liveness check | Peak memory |
| --- | --- | --- | --- |
| 302b85b | 29.0 to 30.2 s | 6 s | 1.33 to 1.39 GB |
| eca07b7 (the check's memory) | 28.3 to 29.1 s | 5 s | 692 to 780 MB |
| 4930270 (20-byte steps) | 28.5 to 28.6 s | 5 s | 717 MB |
| TLC 2026.02.28, its default heap | 49.5 s | 17 s | 6.05 GB |
| TLC, `-Xmx300m` | | | out of memory in the liveness check |
| TLC, `-Xmx600m` | 51.7 s | | 810 MB |

heaptrack (a build without mimalloc) put the peak at 1.27 GB before: the search's graph alive through the check (267 MB), the check's arrays grown by doubling with 8-byte targets (268 MB), the lasso search's per-node vectors and a vector for each of millions of one-node components (268 MB), a component's steps (134 MB), the map from fingerprints to places (69 MB). After eca07b7, 525 MB, at the check's start: the search's steps, the map and the arrays made at their size.

Bulkhead's S12 `Liveness` (`RemoteLinks.tla`, `-deadlock`), 8 workers, 2,010,268 distinct states:

| Build | Time | Liveness check | Peak memory |
| --- | --- | --- | --- |
| 302b85b | 222.6 to 227.4 s | 116 s | 1.32 to 1.35 GB |
| eca07b7 | 214.6 to 214.8 s | 108 to 109 s | 905 to 954 MB |

`EWD998` with `N = 4` (`EWD998.cfg`, `Liveness` only), 8 workers, stopped at two minutes (about 4.4 million distinct states, 2.2 million on the queue): 2.12 GB with 24-byte steps (eca07b7), 1.92 GB with 20 (4930270), about 45 bytes a state less.

`MCInnerSerial` (tlaplus/Examples, SpecifyingSystems), one worker, TLC's counts (6,181 generated, 195 distinct, depth 5): 1,037.9 s with the profile-guided build of 5bb4f9a (2026-11-27), 4.2 s with 302b85b, whose action's loop over `opOrder'`'s values keeps `totalOpOrder'` (a filter of 512 subsets) for the state; TLC 614.3 s. With `Val = {v1}` (1,270 generated): 257.9 s (a12), 194.6 s (acea10a), 0.97 s (302b85b); TLC 131.4 s.

### Profile-guided builds trained on tlaplus/Examples alone (RC16, 2026-11-28)

The 16-core machine idle (load 1.9 at the start), 23:55 to 00:08, three builds of 96879e4 run in turn, `-checkpoint 0`: the plain release build; `scripts/pgo.sh`'s build as it was, trained on nine models of tlaplus/Examples and five of the project kripke was written for; and `scripts/pgo.sh`'s build since, trained on fourteen models of tlaplus/Examples (the nine, and `MCGermanControl`, `FastPaxos`, `MCPaxos`, `MCFlashWithMutex` and `BufferedRandomAccessFile`). The counts are the same in every run of a model.

| Model | Workers | Plain | Trained on both | Trained on tlaplus/Examples |
| --- | --- | --- | --- | --- |
| `DrF_Vac_Leased`, three runs each | 1 | 45.06 to 45.21 s, 215 MB | 37.70 to 37.95 s, 214 MB | 37.84 to 38.23 s, 214 MB |
| `DrF_Vac_Leased`, three runs each | 16 | 3.63 to 3.71 s, 323 MB | 3.21 to 3.23 s, 322 MB | 3.19 to 3.23 s, 307 MB |
| `ElevatorSafetyMedium`, two runs each | 16 | 67.48 and 68.25 s, 0.99 GB | 57.51 and 57.34 s, 1.00 GB | 57.50 and 57.71 s, 0.99 GB |

- **The training set:** a profile of tlaplus/Examples alone gives the build trained on both within half a percent, on a model of the other project too.
- **The gain:** 15 to 16% of a plain build's time on these, where 10 to 12% was measured on 2026-11-25.
- **Since 2026-11-27:** `DrF_Vac_Leased` at one worker took 37.29 s then with the profile-guided build and takes 37.8 s; the applications counted in the action's walk and the stack measured at each (2026-11-28) are what changed on its path.


### Bulkhead's `StreamReplication` against TLC, idle (2026-12-02)

The 16-core machine idle (load 0.51 at the start; kripke's finished `Str_Design1` view still open, using no CPU), 05:03 to 05:47, one run at a time, 16 workers each. TLC 2026.02.28 (rev b9e4b69), `-XX:+UseParallelGC -Xmx40g`, `-checkpoint 0`; kripke 0.9.1, profile-guided. Peak memory is the maximum resident set size.

| Config | TLC | kripke | TLC's time over kripke's |
| --- | --- | --- | --- |
| `Str_Off1`, in full: 29,630,926 distinct, 152,168,640 generated, depth 47, no error, both | 5 min 09 s, 16.5 GiB | 2 min 47 s, 1.5 GiB | 1.85 |

`Str_Design1`, TLC stopped at 30 minutes, against the first 29 minutes of kripke's full run (begun the evening of 2026-11-30, below). Distinct states found by each:

| After | TLC | kripke | kripke over TLC |
| --- | --- | --- | --- |
| 15 min | 55,904,165 (237,132,324 generated) | 108,165,904 (470,818,124 generated) | 1.93 (1.99 generated) |
| 29 min | 103,111,467 (450,161,760 generated) | 207,104,892 (930,620,204 generated) | 2.01 (2.07 generated) |

At each minute the ratio was between 1.85 and 2.05. The state set fit in memory throughout, for both. The depth each reports at a minute is not compared: TLC's progress lines label levels differently (its level 24 at about 46 million distinct states, kripke's starting at 102 million).

Kripke's full run of `Str_Design1`, 2026-11-30 to 2026-12-02: 9,022,450,981 distinct states, 56,064,096,439 generated, depth 70, no error, in 34 h 23 min, peak memory 21.3 GiB, collision estimate 1.1 × 10⁻⁶ (85 bits kept). TLC was not run to the end.

Disk, measured for kripke and estimated for TLC. Kripke's run directory held 219 GiB at level 45, with the trace log at 21.0 bytes a state and the fingerprint runs at about 7 bytes a state (21.6 GB for 3.10 billion). TLC was run on `Str_Design1` for 3 minutes with a checkpoint (06:14, about 13 million states): its trace took about 13 bytes a state, its queue about 190 bytes a queued state against kripke's 12 in queue files (45 in a checkpoint), and its fingerprints 8 bytes. At this run's sizes (9.02 billion distinct, a queue of 533 million at level 40) that gives kripke a peak of about 250 to 270 GB, at the end, when the trace log is largest, and TLC about 260 to 330 GB, near the queue's peak or at the end. The two are within the estimate's error.

### A quantifier's memory (E7, 2026-12-02)

The 16-core machine, load 0.6 to 3.2, ordinary release builds (not profile-guided) of 0.9.1 and of the same with a quantifier's body evaluated in scratch arenas once it has made a megabyte (DESIGN.md, "Values in arenas"). Peak memory is the maximum resident set size. TLC 2026.02.28, `-XX:+UseParallelGC -Xmx4g`, with CommunityModules.

| Model | Workers | 0.9.1 | After | TLC |
| --- | --- | --- | --- | --- |
| `VectorClocksTests` (CommunityModules; assumptions alone) | 1 | 73.8 s, 16.3 GiB | 59.8 s, 47 MiB | 21.1 s, 1.4 GiB |
| `EWD998` with `N = 3` and `Liveness`, three runs each | 1 | 72.5 to 73.7 s | 70.5 to 71.2 s | |
| `MCBoulanger`, the two builds side by side, each pinned to a core | 1 | 379.4 s | 371.0 s | |

The counts are the same in each pair.

### Everystate (2026-12-02)

[Everystate](https://github.com/mattzcarey/everystate) is another TLA+ checker in Rust, found after kripke's development had started (REFERENCES.md). The 16-core machine with a desktop session open (load about 3 before the first run), 21:31 to 21:55, one run of each. Everystate 0.4.6, commit 5f62624, with its `sqlite` feature; kripke 0.9.2 at 9f3e1f9; both ordinary release builds (kripke's not profile-guided). The models are tlaplus/Examples' at 334c398. Peak memory is the maximum resident set size. TLC was not run beside these: its runs of `ElevatorSafetyMedium`, `MultiPaxos_MC` and `MCBoulanger` on this machine are in "The idle-machine window" and "MCBoulanger at one worker".

Both checkers gave the same verdict (no error), distinct states, states generated and depth on every row.

| Model | Distinct states | Workers | everystate | kripke | everystate's time over kripke's |
| --- | --- | --- | --- | --- | --- |
| `PaxosCommit` | 1,321,761 | 16 | 6.0 s, 1.38 GiB | 11.6 s, 1.69 GiB | 0.52 |
| `MCBoulanger` | 7,866,982 | 16 | 17.3 s, 659 MiB | 28.4 s, 683 MiB | 0.61 |
| `MCBoulanger` | 7,866,982 | 1 | 242.1 s, 577 MiB | 375.8 s, 469 MiB | 0.64 |
| `ElevatorSafetyMedium` | 17,997,111 | 16 | 52.1 s, 2.02 GiB | 71.5 s, 996 MiB | 0.73 |
| `MultiPaxos_MC` (`SYMMETRY`) | 37,078,209 | 16 | 434.5 s, 19.06 GiB | 306.8 s, 4.22 GiB | 1.42 |

Disk, its peak sampled once a second. Everystate's `-store sqlite:FILE` keeps the states in a database and the fingerprints in memory, and runs on one worker. Kripke's limits were set low so that its fingerprints went to disk too.

| Model | Workers | Run | Time | Peak memory | Peak disk |
| --- | --- | --- | --- | --- | --- |
| `MCBoulanger` | 1 | everystate, in memory | 242.1 s | 577 MiB | none |
| `MCBoulanger` | 1 | everystate, `-store sqlite:FILE` | 241.7 s | 419 MiB | 537 MiB |
| `MCBoulanger` | 1 | kripke, default limits | 375.8 s | 469 MiB | 84 MiB |
| `MCBoulanger` | 1 | kripke, `-fpmem 0.0005 -queuemem 1` | 383.2 s | 433 MiB | 137 MiB |
| `ElevatorSafetyMedium` | 16 | kripke, default limits | 71.5 s | 996 MiB | 336 MiB |
| `ElevatorSafetyMedium` | 16 | kripke, `-fpmem 0.001 -queuemem 16` | 72.0 s | 687 MiB | 438 MiB |

The four one-worker runs of `MCBoulanger` ran side by side, each pinned to a core. No run was larger than the machine's memory.

The models of README.md's table, the same builds and session, 22:36 to 22:57 (load 0.5 at the start), and manyan's 23:01 to 23:13 (load 1.7), one run of each. `EWD998` is `EWD998.cfg` with `N = 3` and `Liveness` as its only property; TLC 2026.02.28 and kripke ran it too, since the earlier runs of it were on a shared machine ("Liveness memory and `MCInnerSerial`"). TLC had `-XX:+UseParallelGC` and its default heap. Manyan is the profile-guided build of 0.16.1 (REFERENCES.md), on copies of the models with the library modules they extend beside them; its workers are processes, so its memory is their control group's peak. The counts are the same for every checker.

| Model | Workers | TLC | manyan | everystate | kripke |
| --- | --- | --- | --- | --- | --- |
| `EWD998`, `N = 3`, `Liveness` (1,520,618 distinct) | 8 | 35.7 s, 5.67 GiB | 6.7 s, 703 MiB | 8.6 s, 563 MiB | 14.5 s, 695 MiB |
| `ElevatorSafetyMedium` | 16 | | 33.8 s, 1.27 GiB | 50.8 s, 1.99 GiB | |
| `MultiPaxos_MC` (`SYMMETRY`) | 16 | | 159.5 s, 4.88 GiB | 426.1 s, 19.30 GiB | |
| `ElevatorSafetyMedium` | 1 | | 457.1 s, 897 MiB | 710.1 s, 1.41 GiB | |
| `MCBoulanger` | 1 | | 159.1 s, 360 MiB | 241.8 s, 574 MiB | |

Each checker's two one-worker runs ran side by side, each pinned to a core.
