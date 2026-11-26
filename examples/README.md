# Examples

Puzzles as TLA+ specifications, solved by model checking: a specification, a small front end that turns a puzzle's text into a model and kripke's counterexample into the answer, and a tutorial for each. For readers new to TLA+ or to kripke; a model checker is not the fastest tool for any of them.

| Example | Specification | Tutorial |
| --- | --- | --- |
| Sudoku | [sudoku/Sudoku.tla](sudoku/Sudoku.tla), puzzles in `sudoku/puzzles/` | [docs/tutorials/sudoku.md](../docs/tutorials/sudoku.md) |
| The 2 × 2 × 2 and 3 × 3 × 3 cubes, in the fewest turns | [cube/Cube2.tla](cube/Cube2.tla), [cube/Cube3.tla](cube/Cube3.tla) (printed by `kripke-puzzle cube --print-spec N`), positions in `cube/puzzles/` | [docs/tutorials/cube.md](../docs/tutorials/cube.md) |

## Building and running

This directory is a cargo workspace of its own, with its own lock file: nothing here is part of the checker, and `kripke` is run as a process.

```bash
cargo build --release                    # in the repository's root: kripke
cd examples
cargo build --release                    # kripke-puzzle
export KRIPKE_BIN=$PWD/../target/release/kripke
target/release/kripke-puzzle sudoku --unique sudoku/puzzles/easy.txt
target/release/kripke-puzzle cube cube/puzzles/scramble.txt
target/release/kripke-puzzle --help
```

`--kripke PATH` or `KRIPKE_BIN` names the `kripke` binary; without either, `kripke` is looked for on `PATH`. `--keep DIR` leaves the generated model in `DIR`, where kripke or TLC checks it directly.

## Tests

```bash
cargo test
```

The unit tests need nothing. Two tests that search all 3,674,160 positions of the 2 × 2 × 2 cube are ignored by default (`cargo test -- --ignored`, with a release build of kripke). The end-to-end tests (`kripke-puzzle/tests/`) run the binary `KRIPKE_BIN` names, or the main workspace's `target/release/kripke` or `target/debug/kripke`, and skip, saying so, when there is none. `scripts/check.sh examples` runs fmt, clippy and the tests here. The main workspace's conventions (CLAUDE.md) apply.
