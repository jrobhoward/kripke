# Tutorial: a Sudoku solved by model checking

2026-11-25 · The model is [examples/sudoku/Sudoku.tla](../../examples/sudoku/Sudoku.tla); the front end is `kripke-puzzle` in [examples/](../../examples/README.md)

A model checker explores every state a specification can reach and reports a behavior that breaks a property. Asked to show that a Sudoku grid is never full, it answers with a behavior that fills it. This tutorial writes that specification in three versions, measures what each costs, and reads the answer from kripke's JSON result. It assumes a first acquaintance with TLA+ (sets, functions, `EXCEPT`, actions) and none with kripke.

A model checker is not the tool for Sudoku; a dedicated solver is thousands of times faster. The puzzle is small enough to see the whole method in, and its state space shows plainly how the form of a specification decides the size of the search.

## Running it

Build kripke and the front end, each in its own workspace:

```bash
cargo build --release
cd examples
cargo build --release
export KRIPKE_BIN=$PWD/../target/release/kripke
```

```bash
target/release/kripke-puzzle sudoku --unique sudoku/puzzles/easy.txt
```

```text
Solved: 51 empty cells, 52 states, 0.14 s.

5 3 4 | 6 7 8 | 9 1 2
6 7 2 | 1 9 5 | 3 4 8
1 9 8 | 3 4 2 | 5 6 7
------+-------+------
8 5 9 | 7 6 1 | 4 2 3
4 2 6 | 8 5 3 | 7 9 1
7 1 3 | 9 2 4 | 8 5 6
------+-------+------
9 6 1 | 5 3 7 | 2 8 4
2 8 7 | 4 1 9 | 6 3 5
3 4 5 | 2 8 6 | 1 7 9

It is the only solution (52 states, 0.07 s).
```

Add `--tui` to watch kripke's terminal view of the search instead of waiting for the answer; on a puzzle this small it is over at once, and the view stays at its result until a key closes it. The hard puzzle and the other tutorials' searches last long enough to watch.

A puzzle file is 81 cells in rows: a digit, or `.`, `0` or `_` for an empty cell. Spaces, `|`, `-`, `+` and lines that start with `#` are ignored, so a grid may be drawn as above or written as one line of 81 characters.

## The state and the rules

A state is the grid: a tuple of nine rows, each a tuple of nine numbers, 0 for an empty cell. The puzzle is a constant.

```tla
CONSTANTS Given
VARIABLE grid

Digits == 1..9
Cells == Digits \X Digits

Init == grid = Given
```

A digit fits a cell when it is not yet in the cell's row, column or box. `Corner(i)` is the first row (or column) of the box that row (or column) `i` belongs to: 1, 4 or 7.

```tla
Corner(i) == 3 * ((i - 1) \div 3) + 1

Fits(r, c, v) ==
    /\ \A j \in Digits : grid[r][j] # v
    /\ \A i \in Digits : grid[i][c] # v
    /\ \A i \in Corner(r)..(Corner(r) + 2), j \in Corner(c)..(Corner(c) + 2) :
           grid[i][j] # v
```

A step writes one digit that fits into one empty cell:

```tla
Empty == {p \in Cells : grid[p[1]][p[2]] = 0}

Fill(r, c) ==
    \E v \in Digits :
        /\ Fits(r, c, v)
        /\ grid' = [grid EXCEPT ![r][c] = v]
```

## The question, asked backwards

A model checker does not search for a state; it checks that a property holds in every state, and shows a behavior to a state where it does not. So the property is the opposite of what is wanted:

```tla
Unsolved == Empty # {}
```

"The grid is never full." Every step obeys the rules, so a behavior that violates `Unsolved` ends in a full grid that obeys them: the solution. Kripke searches breadth first, so the counterexample is also a shortest one, which matters for puzzles where the number of steps is the question (the cube) and not here, where every solution is as many steps away as there are empty cells.

A grid where no digit fits some cell has no next state. To TLC and kripke that is a deadlock, an error by default; here it is a dead end of the search, so the configuration turns the check off (`CHECK_DEADLOCK FALSE`).

## Version 1: fill any cell

The plainest next-state action lets a step fill any empty cell:

```tla
NextAny == \E p \in Empty : Fill(p[1], p[2])
```

It is correct and far too large. The same digits can be written in any order, and every order is a different path through different partial grids: with 51 empty cells, the states at depth 4 are already the ways to pick four cells and fill them. On the easy puzzle, kripke had found 5.86 million distinct states after a minute and was still at depth 4, with 5.7 million of them waiting on the queue.

```bash
target/release/kripke-puzzle sudoku --order any sudoku/puzzles/easy.txt     # does not finish
```

## Version 2: fill the first empty cell

The order of filling does not change which full grids are reachable, so one order is enough. Fix it: a step fills the first empty cell, by rows.

```tla
First ==
    CHOOSE p \in Empty :
        \A q \in Empty : p[1] < q[1] \/ (p[1] = q[1] /\ p[2] <= q[2])

Next == Empty # {} /\ Fill(First[1], First[2])
```

Now a state is a grid filled up to some cell, and the state space is a tree: each grid has one parent. This is the search a backtracking solver makes, taken level by level. The easy puzzle is 4,632 states.

```bash
target/release/kripke-puzzle sudoku --order first sudoku/puzzles/easy.txt   # 4,632 states, 0.12 s
```

The hard puzzle (17 givens, the fewest a puzzle with one solution can have) leaves the first row almost empty, and the tree in row order is wide near its root: this version did not finish it in five minutes.

## Version 3: fill the tightest cell

A person does not fill cells in row order; a person looks for the cell where only one digit fits. Choose an empty cell with the fewest candidates:

```tla
Candidates(p) == {v \in Digits : Fits(p[1], p[2], v)}

Counts == [p \in Empty |-> Cardinality(Candidates(p))]

Least(n) == CHOOSE p \in DOMAIN n : \A q \in DOMAIN n : n[p] <= n[q]

Tightest == Least(Counts)

NextTightest == Empty # {} /\ \E p \in {Tightest} : Fill(p[1], p[2])
```

A cell with one candidate is filled without branching, and a cell with none ends its branch at once. The easy puzzle never needs a guess: 52 states, the puzzle and one for each cell filled. The hard one is 6,520 states.

```bash
target/release/kripke-puzzle sudoku sudoku/puzzles/hard.txt                 # 6,520 states, 0.82 s
```

| Puzzle | `NextAny` | `Next` (first cell) | `NextTightest` |
| --- | --- | --- | --- |
| `easy.txt`, 51 empty cells | not finished: 5.86 million states after a minute, at depth 4 | 4,632 states, 0.12 s | 52 states, 0.14 s |
| `hard.txt`, 64 empty cells | not tried | not finished in 5 minutes | 6,520 states, 0.82 s |

Measured 2026-11-25 on the 16-core machine of [BASELINE.md](../BASELINE.md), 16 workers, the plain release build, load about 7 from other work. TLC 2026.02.28 gives the same counts: 4,632 states at depth 52 for the easy puzzle by first cell, 6,520 at depth 65 for the hard one by tightest cell (9 s on 16 workers).

## What a definition costs

Two details of version 3 are there for speed, and each is worth trying the other way.

`Least` takes the function as an argument. Written with a `LET` inside the `CHOOSE`, it reads the same:

```tla
Tightest ==
    LET n == [p \in Empty |-> Cardinality(Candidates(p))]
    IN  CHOOSE p \in Empty : \A q \in Empty : n[p] <= n[q]
```

and takes 13 s on the hard puzzle instead of 0.82 (TLC: 16 s instead of 9), for the same 6,520 states. The function is computed again for each `p` the `CHOOSE` tries. As an operator's argument it is computed once and looked up.

`NextTightest` binds the cell with `\E p \in {Tightest}` rather than writing `Fill(Tightest[1], Tightest[2])`. An operator's arguments are passed by name, so `Fill` would choose the cell again where it uses its row and again where it uses its column. Binding it through a one-element set halved the time before the first change was made.

Neither changes the states found. A model checker's time is the number of states times the cost of a state; version 2 to version 3 cut the first, these cut the second.

## Is the solution the only one?

A proper Sudoku has one solution. `Unsolved` stops at the first; to ask for another, name the one found and ask the checker to show that no other full grid is reachable:

```tla
CONSTANT Found

NoOther == Empty # {} \/ grid = Found
```

A violation of `NoOther` is a second solution; a search that ends without one has visited every reachable grid, so the solution is the only one. `--unique` runs both checks. `two.txt` is a solved grid with four cells cleared that can be filled two ways:

```bash
target/release/kripke-puzzle sudoku --unique sudoku/puzzles/two.txt
```

```text
Solved: 4 empty cells, 8 states, 0.01 s.
...
A second solution (9 states, 0.01 s):
```

and `none.txt` has no solution: the search ends with `Unsolved` never violated, and the front end exits with status 1.

## The puzzle as a module

`Given` is a tuple of tuples, and a `.cfg` file holds only numbers, strings, model values and sets of them. The usual way around is a second module that extends the specification and defines the value, with the configuration replacing the constant by that definition. `--keep DIR` leaves the generated files in `DIR`:

```tla
---- MODULE SudokuPuzzle ----
EXTENDS Sudoku

PuzzleGiven == <<
    <<5, 3, 0, 0, 7, 0, 0, 0, 0>>,
    ...
>>

PuzzleFound == ...
====
```

```text
CONSTANTS
    Given <- PuzzleGiven
    Found <- PuzzleFound
INIT Init
NEXT NextTightest
INVARIANT Unsolved
CHECK_DEADLOCK FALSE
```

Nothing in them is kripke's own. TLC checks the same directory:

```bash
kripke -workers auto -config SudokuPuzzle.cfg SudokuPuzzle.tla
java -cp tla2tools.jar tlc2.TLC -workers auto -config SudokuPuzzle.cfg SudokuPuzzle.tla
```

## Reading the answer

Kripke prints the counterexample as TLC does, each state's `grid` as TLA+ text. A program reads the JSON result instead (`-result FILE`; README, "The JSON result"): the verdict, and a `trace` whose last state has each variable as JSON. A tuple is an array, so `grid` arrives as an array of nine arrays of nine numbers:

```json
{
  "verdict": "invariant_violated",
  "name": "Unsolved",
  "distinct": 52,
  "trace": [
    { "number": 52,
      "action": "NextTightest",
      "variables": [
        { "name": "grid",
          "tla": "<< <<5, 3, 4, 6, 7, 8, 9, 1, 2>>, ... >>",
          "json": [[5, 3, 4, 6, 7, 8, 9, 1, 2], [6, 7, 2, 1, 9, 5, 3, 4, 8]] } ] }
  ]
}
```

(Shortened: the trace has all 52 states and the grid all nine rows.) The front end takes the last state's `grid`, checks once more that it is full and breaks no rule, and draws it. A verdict of `pass` means the search ended without a full grid: no solution.

The whole front end is a few hundred lines ([examples/kripke-puzzle/src](../../examples/kripke-puzzle/src)): `sudoku.rs` reads the puzzle and writes the module and the configuration, `checker.rs` runs `kripke` as a process and reads the result, `main.rs` asks the one or two questions.

## Things to try

- **`TypeOK`** is in the specification and not in the configuration. Add `INVARIANT TypeOK` to a kept model and check it.
- **A diagonal Sudoku** adds the two diagonals to `Fits`. Change the specification in a kept directory and run kripke there.
- **Count the solutions** of `two.txt` rather than find two: without an invariant the search visits every reachable grid; the full ones are the solutions. `-reach` reports the shortest behavior to a predicate, and the terminal view (`-tui`) shows the levels as they fill.
- **Version 1 on a small puzzle.** `two.txt` has four empty cells: 34 states by any cell against 8 by first cell. Clear more cells and watch the first number grow.
