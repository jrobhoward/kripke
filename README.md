# kripke

A TLA+ model checker in Rust, for model checking on one machine. It reads the same `.tla` and `.cfg` files as TLC and takes TLC's command line, and aims to give TLC's answers faster and in less memory on runs of billions of states.

Status: model checking on one machine, on any number of workers with one worker's results. `kripke` checks invariants, `[][A]_v` properties, constraints, deadlock, `SYMMETRY`, `ASSUME`, `POSTCONDITION`, and temporal properties under the specification's fairness; `-simulate` checks random traces, temporal properties on each. It reads modules with its own front end (SANY on request) and prints TLC's messages, counts and counterexamples with TLC's exit statuses. On 36 of the user's bulkhead configurations it gives TLC's results exactly, strings ordered as TLC orders them; on tlaplus/Examples, 161 of the 191 exhaustive models give the results their manifests record within 3 minutes on 8 workers (2026-11-25), and the rest take TLC 3 minutes or more. Checkpoints (`-checkpoint`, `-metadir`) and `-recover` resume a run with its uninterrupted results. [docs/ROADMAP.md](docs/ROADMAP.md) has what is left.

## Building

Rust 1.100.0 or newer.

```bash
cargo build --release
target/release/kripke -help
```

For long runs, `scripts/pgo.sh` builds a binary from profiles of kripke's own runs on tlaplus/Examples and bulkhead, 10 to 12% faster on bulkhead's models (BASELINE.md, "Profile-guided optimization"); it needs both checkouts and `rustup component add llvm-tools` (`scripts/pgo.sh --help`).

Linux on x86-64 and aarch64, macOS and Windows are built by CI. FreeBSD and Linux on a Raspberry Pi are supported too, checked by hand: `scripts/remote-check.sh TARGET` copies the tree to an ssh destination, builds it, runs the tests and a search of a million states there (`scripts/remote-check.sh --help`).

Kripke reads modules with its own front end, which gives the semantic tree SANY, TLC's parser, gives on every module of tlaplus/Examples and bulkhead; it refuses by name what it does not read yet: subexpression names with arguments or selectors other than a number, `:` or a label (`A(x)!1`, `Op!<<`). With `KRIPKE_SANY_JAR` naming `tla2tools.jar` it reads them through SANY instead, which needs Java (`KRIPKE_JAVA` names another `java`); `-xml FILE` reads a SANY export. `KRIPKE_TLA_LIBRARY` names directories of further modules, separated as in `PATH`, as TLC's `TLA-Library` does: the TLAPS library, or CommunityModules' `.tla` files unpacked.

## Command line

TLC's options, with TLC's spelling and meaning:

```bash
kripke -workers 12 -deadlock -checkpoint 30 -metadir runs/x -config X.cfg X.tla
kripke -simulate num=3000000 -depth 80 -deadlock -config X.cfg X.tla
```

An option kripke does not support is refused, not ignored. Options of kripke's own: `-result FILE` writes the run's result as JSON, `-xml FILE` reads a SANY export, `-reach P,~Q` reports the shortest behavior to each of several state predicates in one search, and `-tui` shows the search in a terminal view, then its result, with the full output in `kripke.out` in the run's directory (the `tui` cargo feature, on by default). `-simulate num=N` runs N traces in all rather than N on each worker (DESIGN.md, "Differences from TLC").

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
