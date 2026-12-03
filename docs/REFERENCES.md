# Kripke: References and Oracles

2026-11-22, revised 2026-12-02 · Companion to [DESIGN.md](DESIGN.md)

Other model checkers serve kripke in two ways. A **reference** is read: its source and notes show how TLC behaves at an edge case, or how a faster checker gets its speed. An **oracle** is run: it checks the same model and configuration, and its result is compared with kripke's. TLC is the semantic reference for both; the others give second opinions, most useful where TLC's behavior looks accidental (tlx's `docs/compat.md` lists such cases).

## Rules

- **License decides reading.** Only projects under licenses on `deny.toml`'s allow-list (MIT, Apache-2.0, BSD and the like) are read. A project under a copyleft license (GPL, LGPL, AGPL, MPL) may be run as an oracle, since running a program imposes nothing on kripke, but its source is not opened, and no design is taken from it beyond what its README says.
- **Adapted code keeps its notice.** Code adapted from a permissive project (more than an idea or an algorithm from a paper) carries a comment at the top of the file naming the project, its URL, its license and its copyright line, gets a row under "Adapted code" below, and its license text goes in `LICENSES/` before the first such change lands. Ideas and algorithms need no notice, but a design decision taken from a project names it in DESIGN.md.
- **Oracles run as separate processes.** None is linked or vendored. `kripke-oracle` records each oracle's version with every result.
- **Disagreement is investigated, not voted on.** When kripke and TLC disagree, the cause is found and recorded (a kripke bug, a TLC quirk kripke follows, or one it chooses not to follow, in DESIGN.md's "Differences from TLC"). A second oracle agreeing with kripke is evidence, not a verdict.
- **Versions are pinned.** Each oracle's version is recorded in the table below when its results are first used, and a change of version re-runs its recorded results.

## Projects

Surveyed 2026-11-22, except everystate, which was found on 2026-12-02, after kripke's development had started. Sizes are approximate, from each repository's file sizes.

| Project | License | Language | Reference | Oracle | What to read |
| --- | --- | --- | --- | --- | --- |
| [TLC](https://github.com/tlaplus/tlaplus) (tla2tools.jar) | MIT | Java | yes | yes, the reference | `tlc2/value/impl` (values, ordering, fingerprints), `tlc2/tool/impl` (enumeration, action splitting), `tlc2/tool/liveness`, `tlc2/tool/fp` (fingerprint sets), `tla2sany/semantic` (levels, the semantic tree), `tla2sany/xml` (the XML export) |
| [tla-mc](https://github.com/ddalton/tla-mc) | MIT | Rust, about 14k lines | yes | yes | `docs/DESIGN.md`: exact `SYMMETRY` and `VIEW`, the disk-backed seen set (sorted runs, sparse index, Bloom filters), checkpoints at level boundaries, liveness on disk, per-variable fingerprints, where the time went |
| [tla-rs](https://github.com/bbcvc/tla-rs) (crate `tla-tools`) | MIT | Rust, about 50k lines | yes | yes | `EVALUATION.md`: TLC's ordering of strings and values, variable order, successor enumeration order, 32-bit integer overflow, liveness exploration order; its emulation of SANY's errors and XML export |
| [tlx](https://github.com/tlaplus-x/tlx) | MIT | Rust, C generated at run time | yes | yes | `docs/compat.md` (documented TLC quirks, D-1 to D-30), `docs/tlc-semantics.md`, `docs/scale.md` |
| [manyan](https://github.com/soasme/manyan) | MIT | C11 | yes | yes | `docs/optimizations.md`, `docs/standards/tla2.md` (every choice the language leaves open, decided against TLC) |
| [everystate](https://github.com/mattzcarey/everystate) | MIT | Rust, about 39k lines | yes | yes | `docs/TLC_NOTES.md` (TLC's behavior, from its Java source), `ARCHITECTURE.md` (the search on value ids, the step cache), `CONFORMANCE.md` (its known differences from TLC) |
| [tlaplus/Examples](https://github.com/tlaplus/Examples) | MIT | TLA+ | yes | its manifests' recorded results (ROADMAP X1) | the specifications as a corpus; `specifications/tower_of_hanoi/HanoiSeq.tla` is copied into `examples/hanoi/` for a tutorial ("Adapted code") |
| [CommunityModules](https://github.com/tlaplus/CommunityModules) | MIT | TLA+, Java | yes | through TLC, on its class path | the modules, and what TLC's Java overrides of them do (`tlc2.overrides`, read from the jar's classes with `javap`, 2026-11-26: `VectorClocks.causalOrder`, whose source is adapted into `vclock.rs`, "Adapted code"); probes against TLC decide |
| [tree-sitter-tlaplus](https://github.com/tlaplus-community/tree-sitter-tlaplus) | MIT | grammar | yes, for the parser (P1) | no | the grammar, its corpus of syntax tests |
| [Apalache](https://github.com/apalache-mc/apalache) | Apache-2.0 | Scala | later, if ever | later, if ever | symbolic checking; outside kripke's goals for now |
| [tlaplusplus](https://github.com/zoratu/tlaplusplus) | GPL-3.0 | Rust | no | only if needed | not read (license). tla-mc's comparison (its README, 2026-10) found it reporting violations that do not exist |

[spacejam/tla-rust](https://github.com/spacejam/tla-rust) is a 2017 tutorial on TLA+ for Rust systems, not a checker. joweeba/tla2 and alabsystems/ty were too large to assess (150 to 250 MB of Rust) and are not used.

## Oracle versions in use

`kripke-oracle` files every record under the SHA-256 of the oracle's jar or binary, so a new build gets new records; this table says which builds the recorded results come from.

| Oracle | Version | First used | Notes |
| --- | --- | --- | --- |
| TLC | 2026.02.28.011556 (rev b9e4b69), `tla2tools.jar` SHA-256 `054f7d7e67fd23c6ec96031ad1a09f9b5c761a278c3cf50ff5f086b8049c8125` | 2026-11-22 | Temurin OpenJDK 21; the build BASELINE.md's first runs used |
| manyan | 0.16.1, commit 9d7a3fbbe476a3db725e897fb6df407e0284f8ca, built from source with GCC 13.3 (`-O2 -g`, profile-guided as its `make` does, trained on its conformance suite) | 2026-11-22 | its own parser; no Java. Run through `kripke-oracle` (`--oracle manyan`, `--manyan` or `KRIPKE_MANYAN` naming the binary; since 2026-11-25), and by hand before (BASELINE.md, "Manyan"). Under a long build directory GCC looked for the training profile under other names than it wrote; the profile was copied to them by hand |
| everystate | 0.4.6, commit 5f62624a403d73e122f5e013db33ab237f85dbf1, built from source with rustc 1.100.0 (`cargo build --release --features sqlite`) | 2026-12-02 | its own parser; no Java. Run by hand (BASELINE.md, "Everystate"); `kripke-oracle` does not run it yet |

## Adapted code

| Kripke file | Source | License | Copyright |
| --- | --- | --- | --- |
| `crates/kripke-syntax/src/order/mod.rs` | tla-rs `crates/tla-tools-resolve/src/order/mod.rs` (a port of tla-ts `tlc/order.ts`) | MIT, LICENSES/tla-rs-MIT.txt | 2026 chenglong |
| `crates/kripke-syntax/src/order/lexer.rs` | tla-rs `crates/tla-tools-resolve/src/order/lexer.rs` (a port of tla-ts `lexer.ts`) | MIT, LICENSES/tla-rs-MIT.txt | 2026 chenglong |
| `crates/kripke-syntax/src/order/strings.rs` | tla-rs `crates/tla-tools-resolve/src/order/strings.rs` (lists from `tla2tools.jar`, by way of tla-ts) | MIT, LICENSES/tla-rs-MIT.txt | 2026 chenglong |
| `crates/kripke-value/src/pprint.rs` | TLC's `tlc2.pprint` (`Parse.java`, `Format.java`, `PrettyPrint.java`): the printer of long values, read and rewritten in Rust | MIT, LICENSES/tlaplus-MIT.txt | HP, Microsoft and the TLA+ contributors |
| `examples/hanoi/HanoiSeq.tla` | [tlaplus/Examples `specifications/tower_of_hanoi/HanoiSeq.tla`](https://github.com/tlaplus/Examples/blob/334c3983a2f44ac78fce89d1d20aa79ceb3e6987/specifications/tower_of_hanoi/HanoiSeq.tla) at 334c3983a2f44ac78fce89d1d20aa79ceb3e6987 (2026-11-09), by Markus Kuppe and Alexander Niederbühl, unchanged below a notice; `examples/hanoi/HanoiDisks.tla` is written for kripke's tutorial after it, with none of its text | MIT, LICENSES/tlaplus-examples-MIT.txt | 2016 The TLA+ project and other contributors |
| `crates/kripke-eval/src/vclock.rs` | CommunityModules' `tlc2.overrides.VectorClocks.causalOrder` (master, 2026-11-27), rewritten in Rust; TLC's `tlc2.util.FP64` (its table of polynomials, read from `tla2tools.jar` 2026.02.28 with `javap`, and its fingerprint of a byte, an integer and a string) | MIT, LICENSES/CommunityModules-MIT.txt and LICENSES/tlaplus-MIT.txt | 2023 Microsoft Research, 2023 Oracle and/or its affiliates; HP, Microsoft and the TLA+ contributors |
| `crates/kripke-syntax/standard-modules/*.tla` | TLC's standard modules, copied from `tla2tools.jar` 2026.02.28 by `scripts/standard-modules.sh` | MIT, LICENSES/tlaplus-MIT.txt | HP, Microsoft and the TLA+ contributors |
