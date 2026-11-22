# kripke

A TLA+ model checker in Rust, for model checking on one machine. It reads the same `.tla` and `.cfg` files as TLC and takes TLC's command line, and aims to give TLC's answers faster and in less memory on runs of billions of states.

Status: the workspace and the command line only. `kripke` reads TLC's options and refuses to check anything yet. [docs/ROADMAP.md](docs/ROADMAP.md) has the plan, and phase 1 is safety checking on SANY's XML export.

## Building

Rust 1.100.0 or newer.

```bash
cargo build --release
target/release/kripke -help
```

Until kripke has a parser of its own (ROADMAP P1), it reads modules through SANY, TLC's parser, so checking a `.tla` file will need Java and `tla2tools.jar`.

## Command line

TLC's options, with TLC's spelling and meaning:

```bash
kripke -workers 12 -deadlock -checkpoint 30 -metadir runs/x -config X.cfg X.tla
kripke -simulate num=3000000 -depth 80 -deadlock -config X.cfg X.tla
```

An option kripke does not support is refused, not ignored.

## Documents

| File | Holds |
| --- | --- |
| [docs/DESIGN.md](docs/DESIGN.md) | Goals, architecture, decisions, planned improvements over TLC, risks |
| [docs/ROADMAP.md](docs/ROADMAP.md) | The plan: phases, items, corpora, open decisions |
| [docs/REFERENCES.md](docs/REFERENCES.md) | Other model checkers read as references or run as oracles, and the rules for each |
| [docs/BASELINE.md](docs/BASELINE.md) | TLC's measured runs on the 16-core machine, and kripke's beside them |
| [CHANGELOG.md](CHANGELOG.md) | What changed |

## Licence

MIT OR Apache-2.0.
