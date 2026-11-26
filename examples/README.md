# Examples

Puzzles as TLA+ specifications, solved by model checking: a specification, a small front end that turns a puzzle's text into a model and kripke's counterexample into the answer, and a tutorial for each. For readers new to TLA+ or to kripke; a model checker is not the fastest tool for any of them.

| Example | Specification | Tutorial |
| --- | --- | --- |
| Sudoku | [sudoku/Sudoku.tla](sudoku/Sudoku.tla), puzzles in `sudoku/puzzles/` | [docs/tutorials/sudoku.md](../docs/tutorials/sudoku.md) |
| The 2 × 2 × 2 and 3 × 3 × 3 cubes, in the fewest turns | [cube/Cube2.tla](cube/Cube2.tla), [cube/Cube3.tla](cube/Cube3.tla) (printed by `kripke-puzzle cube --print-spec N`), positions in `cube/puzzles/` | [docs/tutorials/cube.md](../docs/tutorials/cube.md) |
| The Towers of Hanoi, any number of disks, three pegs or more | [hanoi/HanoiSeq.tla](hanoi/HanoiSeq.tla) ([tlaplus/Examples' `HanoiSeq.tla`](https://github.com/tlaplus/Examples/blob/334c3983a2f44ac78fce89d1d20aa79ceb3e6987/specifications/tower_of_hanoi/HanoiSeq.tla) by Markus Kuppe and Alexander Niederbühl, unchanged below a notice, MIT), [hanoi/HanoiDisks.tla](hanoi/HanoiDisks.tla) | [docs/tutorials/hanoi.md](../docs/tutorials/hanoi.md) |

Searched for before writing (2026-11-25): tlaplus/Examples has the Towers of Hanoi, used here as it is, and other puzzles (N-Queens, sliding blocks, Die Hard, missionaries and cannibals); no TLA+ Sudoku or cube turned up, so those two specifications are this repository's own.

## Credits

`hanoi/HanoiSeq.tla` is not this repository's work. It is copied from [tlaplus/Examples](https://github.com/tlaplus/Examples) ([`specifications/tower_of_hanoi/HanoiSeq.tla`](https://github.com/tlaplus/Examples/blob/334c3983a2f44ac78fce89d1d20aa79ceb3e6987/specifications/tower_of_hanoi/HanoiSeq.tla), commit `334c398`, 2026-11-09), MIT licence, copyright 2016 the TLA+ project and other contributors; the file's first lines say so, [LICENSES/tlaplus-examples-MIT.txt](../LICENSES/tlaplus-examples-MIT.txt) has the licence's text, and [docs/REFERENCES.md](../docs/REFERENCES.md) records it under "Adapted code". `kripke-puzzle hanoi --keep DIR` writes the same file, notice included. The other specifications here were written for kripke.

## Building and running

This directory is a cargo workspace of its own, with its own lock file: nothing here is part of the checker, and `kripke` is run as a process.

```bash
cargo build --release                    # in the repository's root: kripke
cd examples
cargo build --release                    # kripke-puzzle
export KRIPKE_BIN=$PWD/../target/release/kripke
target/release/kripke-puzzle sudoku --unique sudoku/puzzles/easy.txt
target/release/kripke-puzzle cube cube/puzzles/scramble.txt
target/release/kripke-puzzle hanoi 10
target/release/kripke-puzzle --help
```

`--kripke PATH` or `KRIPKE_BIN` names the `kripke` binary; without either, `kripke` is looked for on `PATH`. `--tui` runs each search in kripke's terminal view (`kripke -tui`): the pace, the queue, the levels and the memory as it goes, then the result; a key (`q`, Enter or Esc) closes the view and the answer follows. Without `--keep`, the run's directory (the model, kripke's `kripke.out` the view names) is kept under `~/.cache/kripke-puzzle/` (`XDG_CACHE_HOME` if set), and its path printed with the answer. It needs a terminal; into a pipe, kripke's plain output is printed instead. `--keep DIR` leaves the generated model in `DIR`, where kripke or TLC checks it directly. A SIGTERM, SIGINT or SIGHUP that reaches `kripke-puzzle` is passed on to the `kripke` it started (with `--tui`, SIGTERM only: the terminal's signals reach kripke already), and `kripke-puzzle` ends once kripke has.

## Tests

```bash
cargo test
```

The unit tests need nothing. `tests/tui.rs` runs `--tui` on a pseudo-terminal made by `script`, util-linux's or the BSDs' and macOS's, and skips without either. Two tests that search all 3,674,160 positions of the 2 × 2 × 2 cube are ignored by default (`cargo test -- --ignored`, with a release build of kripke); the weekly workflow (`.github/workflows/weekly.yml`) runs them. `tests/signals.rs` stops a search with SIGTERM and checks that its kripke is gone. The end-to-end tests (`kripke-puzzle/tests/`) run the binary `KRIPKE_BIN` names, or the main workspace's `target/release/kripke` or `target/debug/kripke`, and skip, saying so, when there is none. `scripts/check.sh examples` runs fmt, clippy and the tests here. The main workspace's conventions (CLAUDE.md) apply.
