# Spike S1: the fingerprint store

2026-11-22 · ROADMAP S1 · DESIGN.md, "Fingerprints"

Two questions before K2b and K3:

1. In memory: how fast is DESIGN.md's quotient table (8-byte slots indexed by a fingerprint's top bits, holding the next 62) against sharded `HashSet<u128>`s, at 1 to 16 threads, and how many bits of a fingerprint does an entry really keep?
2. On disk: how many bytes a fingerprint does an Elias-Fano run of 10⁹ take, and what does a lookup cost with one index entry a block in memory and a Bloom filter beside it?

## Method

- **Machine:** the 16-core machine (16 threads, 62 GB, NVMe), other work running (load 1 to 10), release build.
- **The stream** (`src/memory.rs`): for j in 0..n, insert fingerprint j, and for odd j fingerprint j/2 again: n distinct of 1.5n inserts, about the ratio of TLC's states generated to distinct on the models kripke was written for. Threads take blocks of 65,536 in turn. Fingerprints are SplitMix64 of j, 128 bits.
- **The sets:** the quotient table, lock-free (one compare-and-swap an insert, linear probing, bit 62 marking a taken slot); 256 `Mutex<HashSet<u128>>` shards by the top byte, with SipHash (what kripke uses now, unsharded) and with the fingerprint's own bits as the hash.
- **Bits an entry:** a lookup of a new fingerprint compares, on average, the taken slots from its home slot to the next empty one, each equal with probability 2⁻⁶²; a set of b-bit fingerprints of n entries is wrong with probability n·2⁻ᵇ, so an entry keeps b = 62 + log₂(n / slots compared) bits. The table is scanned for the mean.
- **The run** (`src/disk.rs`): 10⁹ random 96-bit fingerprints sorted, in blocks of 1,024, each coded with Elias-Fano on its own (its first key whole, the rest as offsets from it), so a lookup reads one block; an index entry a block (first key, offset) in memory. Lookups of present and absent keys, with the run in the page cache (read whole first) and evicted (`posix_fadvise(DONTNEED)`). A Bloom filter of 10 bits a key and 7 probes, from the keys' own bits.

## Results

### In memory, 2 × 10⁸ distinct (3 × 10⁸ inserts)

Million inserts a second; no set gave a wrong answer.

| Threads | Quotient, 2²⁸ slots (load 0.75) | `HashSet` × 256, identity hash | `HashSet` × 256, SipHash |
| --- | --- | --- | --- |
| 1 | 10.1 | 5.3 | 2.9 |
| 2 | 18.8 | 8.0 | 5.5 |
| 4 | 34.9 | 13.4 | 10.1 |
| 8 | 62.8 | 23.2 | 17.8 |
| 12 | 82.9 | 30.5 | 23.8 |
| 16 | 96.9 | 34.9 | 28.2 |
| Bytes an entry | 10.7 | 22.8 | 22.8 |

### The quotient table at 10⁹ distinct

| Slots | Bytes an entry | Load | 1 thread | 4 threads | 16 threads | Slots a new lookup compares | Bits an entry |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 2³¹ | 17.2 | 0.47 | 8.6 M/s | 29.9 M/s | 65.3 M/s | 1.25 | 91.6 |
| 2³⁰ | 8.6 | 0.93 | 7.3 M/s | | 72.9 M/s | 105.6 | 85.2 |

### A run of 10⁹ on disk

| What | Measured |
| --- | --- |
| Size | 8.53 GB, 8.528 bytes a key (68.1 bits: 66 low bits, about 2 high, 19 bytes of header a block) |
| Sort 10⁹ keys, 16 threads | 17.0 s |
| Encode, 16 threads | 18.7 s, 53 million keys a second |
| Write and sync | 9.6 s, 0.89 GB/s |
| Index in memory | 0.023 bytes a key |
| Bloom filter in memory | 1.25 bytes a key; 0.81% false positives on 200,000 absent keys; 78 million checks a second on 16 threads; built in 29 s |

Thousand lookups a second (each one block of about 8.7 KB read, decoded and searched); every present key found, no absent one:

| Keys | Cache | 1 thread | 16 threads |
| --- | --- | --- | --- |
| present | page cache | 202 | 2,044 |
| absent | page cache | 203 | 2,115 |
| present | evicted | 10 | 93 |
| absent | evicted | 10 | 93 |

## What it changed

- **The fingerprint set does not limit K2's scaling.** K2's in-order phase inserts into one SipHash `HashSet`; at 12 workers `DrF_Vac_Leased` asks it for about 135,000 inserts a second, under 5% of what one thread does (2.9 million at 2 × 10⁸ entries). K2b now starts by profiling a 12-worker run instead of sharding the set.
- **The quotient table keeps fewer bits than DESIGN.md said at TLC's memory**: 85.2 bits at 8.6 bytes an entry (load 0.93), not about 92; 91.6 at load 0.47. Either is far from TLC's 64: at 5.79 billion states the expected collisions are about 4 × 10⁻⁷ at 85 bits, against TLC's 1.3. It is also 3.5 times as fast as the SipHash set on one thread, and lock-free, so it can take inserts from the workers if a later profile asks for that.
- **A run on disk costs what DESIGN.md said**: 8.53 bytes a key at 10⁹, about 8.2 at 5.8 × 10⁹ by the same formula (2 + 96 − log₂ n bits), with 0.02 bytes a key of index in memory.
- **Random lookups from the disk are slow, so K3 must keep most off it.** 93,000 a second on 16 threads from NVMe. A Bloom filter keeps 99.2% of absent keys off the disk for 1.25 bytes a key in memory (7.2 GB at 5.8 × 10⁹); a duplicate of a state whose fingerprint is on disk still costs a read. Whether that is fast enough depends on how many duplicates are of states already spilled, which K3 measures first; if too many, K3 merges a level's candidates against the runs in one sequential pass.

The plan these numbers were taken for, as DESIGN.md gave it then: in memory, the next 62 bits of a fingerprint in an 8-byte slot (one bit marking it taken), filled lock-free by compare-and-swap with linear probing; on disk, sorted runs of 96-bit fingerprints in Elias-Fano blocks of 1,024, an index entry a block and a Bloom filter a run in memory (tla-mc's layout), with lookups or a merge of each level's candidates to be chosen by K3's measurement. K3c built something else in two places: the slot keeps 55 bits and an 8-bit distance from home, and a run's keys are b + 55 bits, b the table's bits (DESIGN.md, "Fingerprints").

## Rerun

```bash
cd spikes && cargo build --release
./target/release/s1-fpstore memory 2e8 1 2 4 8 12 16
./target/release/s1-fpstore quotient 1e9 31 1 4 16    # about 17 GB of memory
./target/release/s1-fpstore quotient 1e9 30 1 16      # about 9 GB
./target/release/s1-fpstore disk 1e9 /path/on/the/disk   # about 26 GB of memory, 8.5 GB of disk, removed after
```
