# Tutorial: a cube solved in the fewest turns

2026-11-25 · The models are [examples/cube/Cube2.tla](../../examples/cube/Cube2.tla) and [Cube3.tla](../../examples/cube/Cube3.tla); the front end is `kripke-puzzle` in [examples/](../../examples/README.md)

A scrambled cube is a state, a turn of a face is a step, and a model checker asked to show that the cube is never solved answers with turns that solve it. Because kripke searches breadth first, they are the fewest turns that do. This tutorial models the 2 × 2 × 2 cube, checks the model against numbers known from the literature, solves positions with it, and then takes the 3 × 3 × 3 as far as it goes, which is not far: the point of that part is to see a state space outgrow a machine.

[The Sudoku tutorial](sudoku.md) comes first; it explains how a search becomes an invariant and how the answer is read from kripke's JSON result.

## Running it

```bash
cargo build --release
cd examples
cargo build --release
export KRIPKE_BIN=$PWD/../target/release/kripke
```

```bash
target/release/kripke-puzzle cube cube/puzzles/scramble.txt
```

```text
Solved in 8 turns, the fewest (903823 states, 0.79 s).

R' F' U R F2 R F U2
```

A position is given in one of two ways. A scramble is the turns made from a solved cube, in the usual notation: a face's letter (`U`, `D`, `F`, `B`, `L`, `R`) for a quarter turn clockwise as seen from outside that face, the letter and `2` for a half turn, the letter and `'` for a quarter turn the other way. A cube as it lies is its six faces, each a letter, a colon and its stickers row by row, any letter or digit a color:

```text
U: YR GR
D: WW YB
F: WY OO
B: YG WB
L: OR OG
R: BG BR
```

Each face is read as seen from outside, the cube unfolded in the usual way: Up with Front below it, Down with Front above it, the other four upright.

## The state

A state is the six faces, a variable each, each a tuple of stickers:

```tla
VARIABLES up, down, front, back, left, right

Init ==
    /\ up = Start.up
    /\ down = Start.down
    ...
```

One variable holding all 24 stickers would do as well for TLA+. Six suit the checker: kripke keeps a waiting state as one small number for each variable, an index into a table of the values that variable has taken, and a face of four stickers takes few distinct values where a whole cube takes millions. How a state is cut into variables changes no result and a good deal of memory.

## A turn is an action

Each turn is an action of its own, named for what it does, so that a counterexample reads as a list of turns:

```tla
UpClockwise ==
    /\ up' = <<up[3], up[1], up[4], up[2]>>
    /\ front' = <<right[1], right[2], front[3], front[4]>>
    /\ back' = <<left[1], left[2], back[3], back[4]>>
    /\ left' = <<front[1], front[2], left[3], left[4]>>
    /\ right' = <<back[1], back[2], right[3], right[4]>>
    /\ UNCHANGED down
```

The Up face's own stickers go round, and the top row of each face beside it comes from the face to its right. There are nine such actions for the 2 × 2 × 2 cube and eighteen for the 3 × 3 × 3, and writing them by hand is where a cube model goes wrong: one index off gives a puzzle that is not a cube and looks like one. So they are not written by hand. The front end knows where each sticker is in space and which way it faces, turns a layer by rotating those, and prints each action from where the stickers land (`kripke-puzzle cube --print-spec 2`); the files in `examples/cube/` are that output, and a test fails if they differ from it. The same code turns the cube inside the front end, to apply a scramble and to check a solution before printing it.

## Only three faces turn

The 2 × 2 × 2 specification has Up, Right and Front, and no Down, Left or Back. A cube without centers has nothing to say which way up it is: turning the Down face clockwise leaves the same cube as turning the Up face clockwise and then turning the whole cube. Three faces that meet at a corner reach every position, and the corner opposite (down, back, left), which none of them moves, holds the cube still. With all six faces the model would hold each position in 24 orientations, and the search would be 24 times the size for the same answers.

"Solved" is then each face of one color, whichever color and wherever it ends:

```tla
Uniform(face) == \A i \in DOMAIN face : face[i] = face[1]

Solved ==
    /\ Uniform(up)
    /\ Uniform(down)
    ...

Unsolved == ~Solved
```

A scramble may still use any face (`L D B'`), and a cube may be given any way up: the front end makes the turns, and the model solves what results with its three.

## Checking the model against known numbers

A model of a puzzle needs an oracle, and TLC is not one here: TLC would agree with a wrong specification. The cube has better ones. With one corner held, the 2 × 2 × 2 cube has 7! × 3⁶ = 3,674,160 positions; the farthest from solved needs 11 turns, or 14 when a half turn counts as two. A search from the solved cube with no invariant visits every position:

```bash
target/release/kripke-puzzle cube --count
target/release/kripke-puzzle cube --count --quarter
```

```text
3674160 positions; the farthest from solved needs 11 turns (9.07 s).
3674160 positions; the farthest from solved needs 14 quarter turns (6.49 s).
```

All three numbers are the known ones. A model with a turn written wrong gives another count (often a much larger one, as stickers reach places no cube allows), so the count is a strong check on all nine actions at once. The front end's own turns are tested apart, against facts about a real cube: a clockwise turn of Right carries Front's stickers up, four quarter turns of any face change nothing, and `R U R' U'` six times returns to solved.

`--quarter` uses a second next-state action with the half turns left out. The same states are reachable; the levels of the search differ, and so does what "fewest" means:

```tla
NextQuarter ==
    \/ UpClockwise
    \/ UpCounter
    \/ RightClockwise
    ...
```

## Solving

To solve a position, the model starts there and claims `Unsolved` is an invariant. The counterexample's actions are the solution. Kripke's JSON result names each step's action (README, "The JSON result"), and the front end turns `RightCounter` back into `R'`:

```json
{ "verdict": "invariant_violated",
  "name": "Unsolved",
  "trace_length": 9,
  "trace": [
    { "number": 1, "action": "Initial predicate" },
    { "number": 2, "action": "RightCounter" },
    { "number": 3, "action": "FrontCounter" } ] }
```

Breadth-first search finds every position one turn away, then every position two away, and so on, and stops at the first solved one: no shorter solution exists, because every shorter sequence of turns has been tried. The count of states in the answer is how many positions were seen before that.

| Position | Fewest turns | States seen | Time |
| --- | --- | --- | --- |
| `scramble.txt` (nine turns made) | 8 | 903,823 | 0.79 s |
| `far.txt` | 11 | 3,672,421 | 7.78 s |
| `twisted.txt` | none | 3,674,160 | 8.97 s |

Measured 2026-11-25 on the 16-core machine of [BASELINE.md](../BASELINE.md), 16 workers, the plain release build, load 2 to 5 from other work.

`scramble.txt` was made with nine turns and is solved in eight: a scramble's length is only an upper bound. `twisted.txt` is a solved cube with one corner twisted in place, which no turns undo; the search ends having seen all 3,674,160 positions that can be reached from it, none solved, and the front end says the cube is not a position of a cube.

## Finding a hardest position

`far.txt` came from the model itself. `TLCGet("level")` is the depth of the state being checked, so an invariant that the depth stays under 12 is violated by the first position eleven turns from the start:

```tla
---- MODULE CubePuzzle ----
EXTENDS Cube2, TLC, Naturals

NotFar == TLCGet("level") < 12
...
```

```text
INVARIANT NotFar
```

Started from the solved cube (`--keep DIR` on an empty scramble leaves a model to edit), the counterexample is eleven turns to such a position, and since the search is breadth first, no fewer turns reach it. 2,644 positions are that far.

## The 3 × 3 × 3 cube, and where it stops

`Cube3.tla` is the same model printed for size 3: nine stickers a face, all six faces turning (the centers say which way up the cube is), eighteen actions.

```bash
target/release/kripke-puzzle cube --size 3 cube/puzzles/three.txt
```

```text
Solved in 6 turns, the fewest (5478398 states, 9.44 s).

B' D2 L' F U' R'
```

It works, and it shows what the 2 × 2 × 2 hides. The 3 × 3 × 3 cube has 43,252,003,274,489,856,000 positions, and each turn further from solved multiplies the positions by about 13:

| Turns from solved | Positions at that distance | Scramble solved: states seen, time, peak memory |
| --- | --- | --- |
| 2 | 243 | 64, 0.02 s |
| 4 | 43,239 | 38,744, 0.25 s, 0.3 GB |
| 5 | 574,908 | 202,001, 1.7 s, 0.7 GB |
| 6 | 7,618,438 | 5,478,398, 9.4 s, 2.9 GB |
| 7 | 100,803,036 | 103,791,228, 85 s, 8.7 GB |
| 8 | 1,332,343,288 | 415,991,370, 345 s, 16.1 GB |
| 20 (the farthest) | about 490 million | out of reach |

The middle column is from the literature; the right one was measured as above on 2026-11-27, each scramble the one before with a turn added (`R U F' L D2 B R2` at seven, `D'` after it at eight). At seven turns the search held 96 million states on its queue when it stopped, and at eight it had found all 100,803,036 positions seven turns away, the literature's count, before the solution turned up among those at eight. The queue does not have to fit in memory: past a gigabyte a level, kripke writes its waiting states to the run's directory and reads them back as their turn comes, as it does the set of seen states and the trace (at eight turns, 335 million of them went to disk). So the limit is time and disk: some hours at nine turns at this pace, weeks at eleven. Before the queue went to disk (2026-11-27), seven turns took 22.6 GB and eight did not fit in the machine's 62 GB.

So a model checker solves a 3 × 3 × 3 cube only when it is nearly solved. A random cube is 17 or 18 turns away, and no machine holds the positions within nine. Programs that solve any cube in the fewest turns do not search this space breadth first; they use what is known about the cube (tables of how far each part of it is from solved) to search a narrow part of it. A model checker knows nothing of the kind, and that is its use: the same search, unchanged, checks a protocol nobody has tables for. The 2 × 2 × 2 cube is the size at which the general method is also a complete solver.

## Things to try

- **A cube in hand.** Hold a 2 × 2 × 2 cube with any face up, write its six faces as above, and solve it. The solution uses Up, Right and Front only; keep the cube as it was held.
- **A wrong model.** Keep a model (`--keep DIR`), change one index in one action of `Cube2.tla`, and count the positions (remove the `INVARIANT` line and run `kripke` there). The count is then almost never 3,674,160.
- **All six faces.** Add `DownClockwise` and the rest to the 2 × 2 × 2 model (`--print-spec 3` shows the pattern) and count again: 24 times as many states, the same distances.
- **Watch it.** `kripke-puzzle cube --tui --size 3 FILE` on a scramble of seven turns shows each level thirteen times the one before, and the memory with it; `--tui --count` shows the 2 × 2 × 2 cube's twelve levels rise and fall.
- **TLC.** The kept directory is plain TLA+, and TLC 2026.02.28 counts the same 3,674,160 positions: at depth 12 (the solved cube and eleven turns) on one worker, in 62 s, and at depth 13 on twelve workers, in 10 s. With several workers TLC's depth depends on timing; kripke's is one worker's at any number (DESIGN.md, "Differences from TLC").
