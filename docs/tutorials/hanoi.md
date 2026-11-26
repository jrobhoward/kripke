# Tutorial: the Towers of Hanoi, from an existing specification

2026-11-25 · The models are [examples/hanoi/HanoiSeq.tla](../../examples/hanoi/HanoiSeq.tla), which is [tlaplus/Examples' `HanoiSeq.tla`](https://github.com/tlaplus/Examples/blob/334c3983a2f44ac78fce89d1d20aa79ceb3e6987/specifications/tower_of_hanoi/HanoiSeq.tla) unchanged ("Credits" below), and [HanoiDisks.tla](../../examples/hanoi/HanoiDisks.tla); the front end is `kripke-puzzle` in [examples/](../../examples/README.md)

The [Sudoku](sudoku.md) and [cube](cube.md) tutorials write their specifications. This one starts from one that exists: the Towers of Hanoi in the TLA+ project's collection of examples, written for TLC, checked here unchanged. The puzzle suits a third tutorial for another reason too. With n disks it has exactly 3ⁿ states and its shortest solution is exactly 2ⁿ − 1 moves, so every run can be checked against a formula, at any size, up to runs that are checkpointed and recovered.

## The puzzle and the specification

Three pegs; n disks of different sizes on the first, the largest at the bottom. A move takes the top disk of one peg to another peg, never onto a smaller disk. The puzzle is to bring every disk to the last peg.

[`HanoiSeq.tla`](https://github.com/tlaplus/Examples/blob/334c3983a2f44ac78fce89d1d20aa79ceb3e6987/specifications/tower_of_hanoi/HanoiSeq.tla) is not kripke's: it is the TLA+ project's, from [tlaplus/Examples](https://github.com/tlaplus/Examples/tree/334c3983a2f44ac78fce89d1d20aa79ceb3e6987/specifications/tower_of_hanoi), by Markus Kuppe and Alexander Niederbühl, under the MIT licence. The copy in `examples/hanoi/` is that file with a notice of its origin above it and nothing changed below. It models each peg as a sequence of the disks on it, the top disk first:

```tla
CONSTANTS A, B, C
VARIABLES towers

Init ==
  towers = <<A, B, C>>

CanMove(from, to) ==
  /\ from /= to
  /\ towers[from] /= <<>>
  /\ IF
      towers[to] = <<>>
    THEN
      TRUE
    ELSE
      Head(towers[from]) < Head(towers[to])

Move(from, to) ==
  towers' = [
    towers EXCEPT
      ![from] = Tail(towers[from]),
      ![to] = <<Head(towers[from])>> \o towers[to]
  ]

Next ==
  \E from, to \in 1..Len(towers):
    /\ CanMove(from, to)
    /\ Move(from, to)
```

Its goal is written the way the other tutorials write theirs: an invariant that says the puzzle is never solved, whose violation is the solution.

```tla
NotSolved ==
  ~(
    /\ towers[1] = <<>>
    /\ towers[2] = <<>>
    /\ towers[3] = [i \in 1..Len(towers[3]) |-> i]
  )
```

The same collection has a second specification, `Hanoi.tla`, which packs each peg into one number and tests disks with a bitwise AND that TLC takes from a Java class. Kripke checks it too (it has the operator built in), but the specification lists every number up to 2ⁿ at each step to find the powers of two, and its own repository records that as a shortcoming: 12 disks took 50 s where `HanoiSeq` took 2. This tutorial uses `HanoiSeq`.

## Running it

```bash
cargo build --release
cd examples
cargo build --release
export KRIPKE_BIN=$PWD/../target/release/kripke
```

```bash
target/release/kripke-puzzle hanoi 3
```

```text
Solved in 7 moves, the fewest (2^3 - 1 = 7; 25 states, 0.01 s).

disk 1: A to C
disk 2: A to B
disk 1: C to B
disk 3: A to C
disk 1: B to A
disk 2: B to C
disk 1: A to C
```

The constants `A`, `B` and `C` are sequences, which a `.cfg` file cannot hold, so the front end writes a module that defines them and a configuration that puts the definitions in the constants' place, as in the Sudoku tutorial (`--keep DIR` leaves both):

```tla
---- MODULE HanoiPuzzle ----
EXTENDS HanoiSeq

PegA == <<1, 2, 3>>
PegB == <<>>
PegC == <<>>
====
```

The specification has one action, `Next`, so the counterexample's labels do not say which disk moved, as the cube's did. The front end reads the moves from the states instead: between one state's `towers` and the next's, one disk has changed its peg. It checks each move against the rules as it goes, and the number of moves against 2ⁿ − 1.

## Two formulas as the oracle

Each disk is on one of three pegs, and every such placement can be reached (on a peg, the disks can only lie in order of size), so there are 3ⁿ states. The shortest solution is 2ⁿ − 1 moves, and no state is farther from the start than the solved one. A search with no invariant visits every state:

```bash
target/release/kripke-puzzle hanoi --count 10
```

```text
59,049 states (3 pegs to the power of 10 disks: 59,049); the farthest from the start needs 1,023 moves (0.33 s).
```

Both numbers are checked at every size below. A solving run stops when it reaches the solved state, the last one a breadth-first search finds, so it sees a little less than 3ⁿ.

## A deep, narrow state space

| Disks | States, 3ⁿ | Moves, 2ⁿ − 1 | `HanoiSeq`: time, peak memory | `HanoiDisks`: time, peak memory |
| --- | --- | --- | --- | --- |
| 10 | 59,049 | 1,023 | 0.30 s, 0.25 GB | 0.30 s, 0.08 GB |
| 12 | 531,441 | 4,095 | 1.9 s, 0.53 GB | 2.3 s, 0.12 GB |
| 14 | 4,782,969 | 16,383 | 15 s, 3.1 GB | 19 s, 0.45 GB |
| 15 | 14,348,907 | 32,767 | 41 s, 7.7 GB | 57 s, 0.62 GB |
| 16 | 43,046,721 | 65,535 | 123 s, 25 GB | 167 s, 1.6 GB |
| 17 | 129,140,163 | 131,071 | not tried: about 75 GB | killed and recovered (below): 200 s and 447 s, 5.3 GB |

Measured 2026-11-25 on the 16-core machine of [BASELINE.md](../BASELINE.md), 16 workers, the plain release build, load 5 to 15 from other work. Every run found 2ⁿ − 1 moves.

The pace is about 350,000 states a second, where the cube's search made over a million. The shape of the state space is why. The cube's is shallow and wide: eleven levels, the widest with nearly two million positions. The towers' is deep and narrow: 16 disks are 65,536 levels of at most a few thousand states each. Kripke searches a level at a time, its workers sharing each level's states, and a level of a few hundred states gives sixteen workers little to share: 13 disks took 18 s on one worker and 5 s on sixteen.

## What the level-by-level search buys

TLC's workers do not wait for one another at the end of a level, and on this state space that makes it quick: 14 disks in 11 s on 16 workers, against kripke's 15. It also changes the answer. For 12 disks, three runs of TLC 2026.02.28 on 16 workers gave solutions of 4,210, 4,155 and 4,174 moves, and reported depths of 4,235, 4,210 and 4,226; on one worker it gave the 4,095 moves that are the fewest, in 6 s. A worker that runs ahead finds the solved state by a longer way before the others have found the shortest.

Kripke gives 4,095 moves on any number of workers (1.9 s on 16), the same counts and the same counterexample each time, because it decides which states are new in one worker's order whatever the number of workers (DESIGN.md, "Breadth first, level by level"). For a puzzle the difference is a longer solution. For a protocol it is whether the counterexample in hand is the short one, and whether two runs can be compared at all.

## The same puzzle with the state turned round

`HanoiSeq` on 16 disks took 25 GB. The towers are one variable, a tuple of three sequences, and kripke keeps a waiting state as one index for each variable into a table of that variable's distinct values. With one variable, the table holds every state whole.

`HanoiDisks.tla` records the same thing the other way round: not what each peg holds, but which peg each disk is on. And it cuts the disks into two variables, the smaller half and the larger:

```tla
CONSTANTS N, P

VARIABLES small, large

H == N \div 2

On(d) == IF d <= H THEN small[d] ELSE large[d - H]

Top(d) == \A e \in 1..(d - 1) : On(e) # On(d)

Free(d, q) == \A e \in 1..(d - 1) : On(e) # q

Move(d, q) ==
    /\ q # On(d)
    /\ Free(d, q)
    /\ IF d <= H
       THEN small' = [small EXCEPT ![d] = q] /\ UNCHANGED large
       ELSE large' = [large EXCEPT ![d - H] = q] /\ UNCHANGED small

Next == \E d \in Disks : Top(d) /\ \E q \in Pegs : Move(d, q)
```

With 16 disks each half takes at most 3⁸ = 6,561 values, and a waiting state is two small numbers. The states and the moves are the same; the memory is 1.6 GB instead of 25. It is somewhat slower, since each step asks about every disk rather than three pegs. The cube tutorial made the same cut for the same reason (six faces rather than one cube); here both versions are in the table.

Its constants are numbers, so a `.cfg` file is the whole model, and the number of pegs is one of them:

```bash
target/release/kripke-puzzle hanoi --spec disks 16
target/release/kripke-puzzle hanoi --spec disks --pegs 4 8
```

```text
Solved in 33 moves, the fewest (the Frame-Stewart number = 33; 65,535 states, 0.36 s).
```

With four pegs there is no simple formula. The Frame-Stewart numbers (move the k smallest disks aside using every peg, the rest using one peg fewer, the k back, for the best k) were proved the fewest for four pegs in 2014 and are conjectured for more; the front end computes them and compares. A model checker neither knows nor needs the strategy: it tries everything, and the count agrees.

## A run that is killed and goes on

At 17 disks the search is long enough to checkpoint. The front end does not pass kripke's options for that; a kept model is checked directly:

```bash
kripke -workers 16 -checkpoint 2 -metadir run -config HanoiDisks.cfg HanoiDisks.tla
kripke -workers 16 -checkpoint 2 -recover run -config HanoiDisks.cfg HanoiDisks.tla
```

Run that way on 2026-11-25 (the same machine, 16 workers, a checkpoint every two minutes):

- **The first run** wrote a checkpoint at two minutes, with 19,216,789 distinct states found and the search at level 44,792, and was killed with `kill -9` at 200 s, by then at 34 million states.
- **The second**, with `-recover`, read the checkpoint (`Recovery completed. 19216789 states examined.`), searched on from level 44,792, wrote three more checkpoints, and found the solution 447 s later: 131,071 moves, 2¹⁷ − 1, with 129,096,473 distinct states seen. Its peak memory was 5.3 GB.
- **The 80 seconds** between the checkpoint and the kill were searched twice. The run's directory held 2.5 GB when the solution was found, nearly all of it the trace log (21 bytes a state), from which the 131,072 states of the counterexample were rebuilt. A run that ends removes the log, the runs and the checkpoint, which only `-recover` reads; a run that is stopped or killed keeps them.

The answer is the uninterrupted run's: a checkpoint is taken between two batches of a level, in the order one worker would take the states, so what follows it does not depend on when the run stopped or on how many workers each part used (DESIGN.md, "Checkpoints at batch boundaries"). Stopping a run on purpose (`q` in the view, Ctrl-C there) writes a checkpoint at the stop, so nothing is searched twice; only a kill goes back to the last one written.

Twenty disks are 3.5 billion states, about four hours at this pace, and with a table of seen states that goes to disk on the way. Not run for this tutorial; the specification and the commands are the ones above.

## Credits

- **`HanoiSeq.tla`** is from [tlaplus/Examples](https://github.com/tlaplus/Examples), [`specifications/tower_of_hanoi/HanoiSeq.tla`](https://github.com/tlaplus/Examples/blob/334c3983a2f44ac78fce89d1d20aa79ceb3e6987/specifications/tower_of_hanoi/HanoiSeq.tla) at commit `334c398` (2026-11-09): the example's authors are Markus Kuppe and Alexander Niederbühl, as that repository's README lists them; MIT licence, copyright 2016 the TLA+ project and other contributors. The licence's text is in [LICENSES/tlaplus-examples-MIT.txt](../../LICENSES/tlaplus-examples-MIT.txt), and [REFERENCES.md](../REFERENCES.md), "Adapted code", records the copy. The quotations of it above are from that file.
- **`Hanoi.tla` and `Bits.tla`**, measured above and not copied, are in [the same directory](https://github.com/tlaplus/Examples/tree/334c3983a2f44ac78fce89d1d20aa79ceb3e6987/specifications/tower_of_hanoi).
- **`HanoiDisks.tla`** was written for this tutorial after `HanoiSeq.tla`: the same puzzle and the same goal with another state. No text is taken from it.
- **Everything kripke knows about the puzzle** beyond that (3ⁿ states, 2ⁿ − 1 moves, the Frame-Stewart numbers) is from the literature; the proof for four pegs is Thierry Bousch's, "La quatrième tour de Hanoï" (2014).

## Things to try

- **The bitmask specification.** `Hanoi.tla` and `Bits.tla` from [tlaplus/Examples' `specifications/tower_of_hanoi`](https://github.com/tlaplus/Examples/tree/334c3983a2f44ac78fce89d1d20aa79ceb3e6987/specifications/tower_of_hanoi) run with kripke as they are. Find the definition that makes each step cost 2ⁿ, and rewrite it.
- **Another start.** `HanoiSeq`'s constants are any three sequences. Keep a model and start from disks spread over the pegs; the solution is then shorter than 2ⁿ − 1.
- **Workers.** Run 13 disks with `--workers 1`, `4` and `16`, and the cube's `--count` the same way. The cube gains far more.
- **Five pegs.** `--pegs 5` with 10 disks: 31 moves, from nearly ten million states.
- **Watch it.** `kripke-puzzle hanoi --tui 15` shows thousands of narrow levels going by, where the cube's view shows twelve wide ones. A key closes the view at its result, and the moves follow.
