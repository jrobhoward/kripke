# Spike S2: the encoding of queued states

2026-11-22 · ROADMAP S2 · DESIGN.md, "States in the queue are small"

The queue of states to expand, not the fingerprint set, is most of TLC's disk on long runs: 52 of 68 GB for 38.5 million queued states, about 1.4 KB each (BASELINE.md). How small are states with collapse compression (each variable's distinct values in a table, a state as an index a variable) and zstd, and how fast are they written and read back?

## Method

- **Machine:** the 16-core machine, load 1 to 2, release build, one thread.
- **States:** the first 10⁶ distinct states of `DrF_Vac_Leased` (`DrFailover.tla`, 39 variables) found by a breadth-first search over `kripke-eval`, in the order a queue holds them. Read with SANY's export saved by `java -cp tla2tools.jar tla2sany.xml.XMLExporter -o -t DrFailover.tla`.
- **Encodings** (`src/main.rs`): the canonical encoding fingerprints hash (by text; for reference, it cannot be read back); `kripke_value::snapshot`, what K4's checkpoints write; that, concatenated in blocks of 1,024 states and compressed with zstd at levels 1, 3 and 9; collapse, a LEB128 index a variable into tables keyed by the value's snapshot bytes; and collapse indices compressed with zstd in the same blocks.
- **Rates:** states a second, encoding all 10⁶ and decoding all back into values. A row's encode rate counts only its own step: the zstd rows after the snapshot row come after the snapshot's own encoding.

## Results

| Encoding | Bytes a state | Encode, million states/s | Decode, million states/s | Notes |
| --- | --- | --- | --- | --- |
| TLC's queue (BASELINE.md, a larger `DrFailover` run) | about 1,400 | | | |
| canonical (fingerprints'), by text | 2,790 | 0.23 | | not decodable |
| snapshot (K4's checkpoints) | 685 | 0.25 | 0.09 | values read back share nothing |
| snapshot, zstd 1, blocks of 1,024 | 13.4 | 2.01 after the snapshot | 0.09 | decode includes reading the snapshots |
| snapshot, zstd 3 | 13.6 | 1.52 after the snapshot | 0.09 | |
| snapshot, zstd 9 | 6.8 | 0.35 after the snapshot | 0.09 | |
| collapse, an index a variable | 39.7 | 0.20 | 1.58 | tables of 1,886 values, 0.2 MB; values read back shared from them |
| collapse, zstd 1, blocks of 1,024 | 3.8 | 11.1 after the indices | 24.9 before the indices | |
| collapse, zstd 3 | 3.6 | 10.1 after the indices | 25.3 before the indices | |

Distinct values a variable in those 10⁶ states: `view` 1,554, `q` 127, `confAge` 49, `seenAge` 47, `chan` 22, `wSiteAge` 13, `retry` 9, `wRenewedAge` 7, `phase` 5, five variables with 4, two with 3, six with 2, and 22 with one value. Every index but `view`'s past its 128th value fits in a byte.

## What it changed

- **Collapse compression is the queue's encoding**, as DESIGN.md planned: 39.7 bytes a state without compression and 3.6 to 3.8 with zstd on blocks, against TLC's 1.4 KB and the 685 bytes of K4's checkpoints. TLC's 52 GB queue of 38.5 million states would be about 1.5 GB of indices, or about 150 MB compressed. zstd level 1 is enough: level 3 saves 5% more (level 9 was not tried on indices).
- **Reading back shares values.** States read from collapse tables share each value with the table, 17 times as fast as reading snapshots (1.58 against 0.09 million a second), which share nothing. K4b's memory growth after a recovery (2.8 GB against 1.5 GB) goes away if checkpoints write collapse indices and the tables; K4's states file of 224,055 states would be about 9 MB of indices, about 1 MB compressed, instead of 175 MB.
- **The frontier in memory could be indices too**: 40 bytes a state against a kripke state's 39 × 24 bytes of `Value`s plus its share of what they point to. K3 measures it against the cost of turning indices back into values for each expansion.
- **Encoding is the slow part**: 0.20 million states a second on one thread; by the code, each variable's snapshot is written and hashed to look it up in its table (not profiled). A state shares most of its values with its parent, so a cache of the parent's indices, kept with the frontier state, would skip most lookups; and many threads writing to the tables need them sharded. Values read back from shared tables are shared between threads, which is what K2b found costly; per-thread copies of the tables, as for constants, if a profile shows it.
- **Unmeasured:** how the tables grow past 10⁶ states (`view` has the most values and is still growing at 10⁶) and on other specifications; whether a variable with many values calls for LTSmin's tree compression of pairs of indices instead.

## Rerun

```bash
cd spikes && cargo build --release
java -cp ~/tla/tla2tools.jar tla2sany.xml.XMLExporter -o -t DrFailover.tla > DrFailover.xml   # in bulkhead's docs/tla
./target/release/s2-states DrFailover.xml .../bulkhead/docs/tla/DrF_Vac_Leased.cfg 1000000
```
