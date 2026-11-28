# Fuzz targets

[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) targets, in their own workspace (libfuzzer needs nightly and sanitizer flags). CI runs each one for five minutes every night (`.github/workflows/fuzz.yml`), seeded with the repository's models.

| Target | Input | Checks |
| --- | --- | --- |
| `syntax` | arbitrary text as TLA+ | `kripke-syntax`'s lexer, parser (every module of the text) and SANY's order of declarations, the text's modules extending and instancing each other, never panic or overflow the stack |
| `lower` | arbitrary text as TLA+ | the text's first module lowered to the semantic tree (`kripke_syntax::lower_warned`), its other modules and TLC's standard modules loadable, SANY's semantic and level errors found, never panics or overflows the stack |
| `run_files` | arbitrary bytes, the first picking the reader | what kripke reads back from a run's directory past the files' digests (a queue block, a saved behavior graph, the trace log's entries and the chains of parents through them) never panics, and following parents back ends |
| `cfg` | arbitrary text as a TLC configuration | `kripke_cfg::parse` never panics; a configuration it accepts prints back to text that parses to the same configuration, positions aside |
| `sany_xml` | arbitrary text as SANY's XML export | `kripke_sany::from_xml` never panics |
| `snapshot` | arbitrary bytes as a value written for a checkpoint | `kripke_value::snapshot::read` never panics; what it reads writes back to bytes that read and write to the same bytes |

```sh
cargo install cargo-fuzz
cd fuzz
cargo +nightly fuzz run syntax corpus/syntax ../tests/specs -- -max_total_time=60
cargo +nightly fuzz run lower corpus/lower ../tests/specs -- -max_total_time=60
cargo +nightly fuzz run run_files corpus/run_files -- -max_total_time=60
cargo +nightly fuzz run cfg corpus/cfg ../tests/specs -- -max_total_time=60
cargo +nightly fuzz run sany_xml corpus/sany_xml ../crates/kripke-sany/tests/fixtures -- -max_total_time=60
cargo +nightly fuzz run snapshot corpus/snapshot -- -max_total_time=60
```

The first directory collects the inputs found; the second seeds it. Crashing inputs land in `artifacts/<target>/`; replay one with `cargo +nightly fuzz run <target> artifacts/<target>/<file>`.
