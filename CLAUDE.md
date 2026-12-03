# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

Kripke is a TLA+ model checker in Rust for model checking on one machine. It reads the same `.tla` and `.cfg` files as TLC, takes TLC's command line, and aims to give TLC's answers (verdict, violated name, distinct states, depth, shortest counterexample) faster and in less memory on runs of billions of states. Its test suites are `tests/specs` and tlaplus/Examples; BASELINE.md's first measurements are on the models of the project it was written for, which are not in this repository.

Read these before changing anything structural:

- `docs/DESIGN.md`: goals, architecture, decisions, the planned improvements over TLC, differences from TLC, risks.
- `docs/ROADMAP.md`: open work only, in sections by priority, with each item's crates and exit criteria. Keep a change inside its item; record anything outside it in the roadmap instead of widening the change.
- `docs/REFERENCES.md`: which other checkers may be read and which only run, and how adapted code is credited.
- `docs/SUPPORT.md`: what kripke checks and what it refuses, for a user; a change to either changes it.
- `docs/BASELINE.md`: TLC's measured runs; kripke's go beside them.

## Local machines

Machine details beyond what BASELINE.md says (host names, logins) go in `CLAUDE.local.md`, which is gitignored. Never copy host names, logins or addresses into tracked files or commit messages. A TLC run may be in progress on the 16-core machine for days; check with `ps` before benchmarking, and run builds and tests at low priority (`nice`) while one is.

## Commands

```bash
# Every check below as one command, one line of result per check; logs in
# target/check/. `--quick` runs fmt, clippy, conventions and the tests; named
# checks run alone (`--list`). CI calls the same script.
scripts/check.sh
scripts/check.sh --quick
scripts/check.sh clippy conventions

cargo build --workspace --all-targets
cargo test --workspace --all-features
cargo test --workspace -- some____test____name     # single test

# Corpus tests read a checkout of tlaplus/Examples when this names it, and
# skip (saying so) otherwise; KRIPKE_CORPUS_OTHER names further directories
# of specifications, separated as in PATH, read the same way.
KRIPKE_CORPUS_EXAMPLES=~/git/tla/examples cargo test --workspace

# Lint (must be clean before any change is considered done). CI runs the
# latest stable clippy; `rustup update stable` first so a lagging local
# toolchain doesn't pass code CI rejects.
cargo clippy --workspace --all-targets --all-features -- -Dwarnings
cargo fmt --all -- --check

# Rustdoc, broken intra-doc links as errors. Set on this command only, never
# in a shared `env:` block (see "Never set RUSTFLAGS" below).
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

# Secrets and personal data: tracked files, plus (--push) the lines added by
# commits not yet pushed. Run before every push.
scripts/check-secrets.sh --push

# Coverage (cargo-llvm-cov): each file's share of lines run, in
# target/check/coverage.txt; not among the default checks, and no threshold.
scripts/check.sh coverage

# Supply chain: run before adding or updating any dependency.
cargo deny check licenses bans sources advisories

# MSRV: rust-version 1.100.0, the stable rustc when it was last raised.
cargo +1.100.0 check --workspace --all-targets

# The oracle harness: run a corpus with TLC (records are reused; a new
# jar, option, worker count or input file gets a new record), then compare
# kripke with it. Records and logs: ~/.cache/kripke/oracle (or
# KRIPKE_ORACLE_CACHE). --nice 19 while another long run is going.
# A corpus is a TOML manifest (corpus/specs.toml for tests/specs; one for
# other specifications can live anywhere: kripke-oracle's manifest module
# gives the form).
export KRIPKE_CORPUS_SPECS=$PWD/tests/specs KRIPKE_TLC_JAR=~/tla/tla2tools.jar
cargo run -p kripke-oracle -- models --corpus corpus/specs.toml
cargo run -p kripke-oracle -- run --corpus corpus/specs.toml --workers 1 --timeout 600 --filter Live
cargo run -p kripke-oracle -- compare --corpus corpus/specs.toml --kripke target/release/kripke --run-missing
# manyan as a second oracle (KRIPKE_MANYAN names its binary):
cargo run -p kripke-oracle -- compare --corpus corpus/specs.toml --reference tlc --candidate manyan --run-missing --filter Live
# tlaplus/Examples: kripke against the results its manifests record.
export KRIPKE_CORPUS_EXAMPLES=~/git/tla/examples
cargo run -p kripke-oracle -- compare --corpus corpus/examples.toml --reference manifest --run-missing
# The quick models only (TLC's runtime at most 10 s, --max-runtime), each
# difference against corpus/examples-quick.txt; the nightly CI job's command.
KRIPKE_TLA_LIBRARY=~/tla/lib/community:~/tla/lib/tlaps scripts/examples-quick.sh
# kripke at one worker against eight on the same quick models: the whole
# output of each, a counterexample's states included (corpus/workers-differ.txt).
KRIPKE_TLA_LIBRARY=~/tla/lib/community:~/tla/lib/tlaps scripts/workers-compare.sh
# TLC itself on the models of tests/specs (corpus/specs.toml), and kripke
# compared with it; the nightly TLC job's command, there with TLC's newest
# build, whose known differences are corpus/specs-tlc.txt.
KRIPKE_TLC_JAR=~/tla/tla2tools.jar KRIPKE_TLC_CLASS_PATH=~/tla/lib/dl/CommunityModules-deps.jar scripts/specs-tlc.sh
# TLC's own test models (tlaplus/tlaplus's test-model directory, at the
# commit the jar was built from), each difference against corpus/tlc-tests.txt.
KRIPKE_CORPUS_TLC_TESTS=~/git/tla/tlaplus/tlatools/org.lamport.tlatools/test-model KRIPKE_TLC_JAR=~/tla/tla2tools.jar scripts/tlc-tests.sh
# tlaplus/Examples' passing models made to fail partway (TLCGet("level") < d)
# or checked for deadlock where their configuration turns it off, or with
# smaller constants, or without fairness, counterexamples compared step by
# step, each difference against corpus/variants.txt (same environment as
# examples-quick.sh).
KRIPKE_TLC_JAR=~/tla/tla2tools.jar KRIPKE_TLA_LIBRARY=~/tla/lib/community:~/tla/lib/tlaps scripts/variants.sh
# Models made at random from their seeds (expressions, specifications with
# and without liveness, over model values with SYMMETRY, of two instances of
# a module), compared with TLC, each difference against corpus/random.txt;
# KRIPKE_TLC_COMMUNITY_JAR adds the CommunityModules' operators.
KRIPKE_TLC_JAR=~/tla/tla2tools.jar scripts/random.sh
# CommunityModules' own tests (a tlaplus/CommunityModules checkout), each
# difference against corpus/community-tests.txt.
KRIPKE_CORPUS_COMMUNITY=~/git/tla/ext/CommunityModules KRIPKE_TLC_JAR=~/tla/tla2tools.jar KRIPKE_TLC_CLASS_PATH=~/tla/lib/dl/CommunityModules-deps.jar KRIPKE_TLA_LIBRARY=~/tla/lib/community scripts/community-tests.sh
# TLC on them as their CI runs it: CommunityModules on the class path, the
# TLAPS modules on SANY's library path (KRIPKE_TLC_CLASS_PATH, KRIPKE_TLC_LIBRARY).
cargo run -p kripke-oracle -- run --corpus corpus/examples.toml --oracle tlc --tlc-class-path ~/tla/lib/dl/CommunityModules-deps.jar --tlc-library ~/tla/lib/tlaps

# SANY's XML export of a module, the input of kripke-sany (Java needed);
# the fixtures of kripke-sany's tests, after changing tests/specs/.
java -cp ~/tla/tla2tools.jar tla2sany.xml.XMLExporter -o -t Spec.tla > Spec.xml
KRIPKE_TLC_JAR=~/tla/tla2tools.jar scripts/sany-fixtures.sh
```

Release builds (`lto = "fat"`, one codegen unit) take longer; use them for timing only. BASELINE timings of kripke use the binary `scripts/pgo.sh` builds (`target/pgo/use/release/kripke`).

## Repository layout

- `crates/kripke`: the `kripke` binary. `src/cli.rs` reads TLC's command line (options keep TLC's spelling and meaning; an unknown one is refused); `src/run.rs` loads the specification (`kripke-syntax`, or SANY when `KRIPKE_SANY_JAR` names the jar, or `-xml`; modules also from `KRIPKE_TLA_LIBRARY`'s directories), binds the configuration, checks, prints TLC's messages, writes `-result` JSON and exits with TLC's status (`src/additions.rs`: what `-inv` and `-postCondition` add to the specification; with `-tui`, the output to `kripke.out` in the run's directory and a summary on stdout); `src/transcript.rs` makes TLC's messages from the search's events; `src/json.rs` the counterexamples of the `-result` JSON; `src/error.rs` the command's errors; `src/fault.rs` what a panic is followed by (whose fault, where to report it); `src/tui/` (the `tui` feature, on by default) is `-tui`'s view: `history` (levels from the search's end-of-level events, pace from progress reports), `system` (memory, swap, CPU and load through sysinfo, peak memory from `/proc` on Linux, the run directory's size, its filesystem's free space through rustix's `statvfs` on Unix and sysinfo on Windows), `app` (the view's state), `view` (drawing), `style` (named colors, none under `NO_COLOR`), `signals` (SIGTERM, SIGINT and SIGHUP while the view is open), `input` (the terminal watched for input and for a hangup before crossterm reads it), `format`. `tests/cli.rs` runs the binary on `tests/specs` through `-xml`, and compares that with its own front end; `tests/expressions.rs` (expressions as assumptions, each checked against TLC) and `tests/steps.rs` (expressions that read a state) run it on models they write; the directories beside them (`assigned`, `expressions`, `lambda`, `loopkept`, `narrowed`, `nested`, `printed`, `enabled`, `recursion`, `reentered`, `refused`, `subsets`, `trace`, `unparsed`) hold models read by kripke's own front end; `tests/tui.rs` runs `-tui` on a pseudo-terminal made by `script`, util-linux's or the BSDs' and macOS's (skipped without either).
- `crates/kripke-ir`: the semantic tree. `spec` (a `Spec`'s tables of modules, definitions, declarations, parameters and string literals, by typed ids; `STANDARD_MODULES`), `expr` (expressions: applications of built-ins, definitions, declarations or parameters, with bound variables), `builtin` (SANY's built-in operators), `ids` (typed indices into a `Spec`'s tables), `loc` (levels and source locations), `print` (`Spec::show`: expressions as TLA+, for tests and debugging). Everything after the front end reads only this crate.
- `crates/kripke-sany`: SANY's XML export into `kripke-ir`. `export` (`Sany`: runs `tla2sany.xml.XMLExporter`), `convert` (`from_xml`: the context table by UID, modules in dependency order, definitions on demand), `xml` (element helpers with XML line numbers for errors). Its tests read fixtures in `tests/fixtures/`, SANY's export of `tests/specs/*.tla` (`scripts/sany-fixtures.sh` regenerates them; commit them with the model).
- `tests/specs/`: small TLA+ models with their `.cfg`, one area of the language each, and stand-ins for the CommunityModules modules some of them extend.
- `crates/kripke-syntax` (ROADMAP P1): kripke's own TLA+ front end, the command's unless `KRIPKE_SANY_JAR` or `-xml` asks for SANY. `lexer` (SANY's tokens with lines and columns, every module of a file), `parser` (the syntax tree of `ast`: precedence by TLA+'s ranges, `/\` and `\/` lists by column, proofs skipped; `Limits`, how deep and how high an expression it reads, which the caller gives for its stack), `context` (SANY's order of a module's constants, variables and definitions, by simulating its `Hashtable`), `lower` (the syntax tree into `kripke-ir`, in the form kripke-sany gives; what it does not do yet is refused by name), `levels` (SANY's level of every expression and definition). `tests/sany.rs` compares it with SANY's export, of the fixtures and, with `KRIPKE_TLC_JAR`, of every module of the test suites; `tests/semantic.rs` has SANY's semantic errors, in its words and at its places; `tests/round_trip.rs` prints every definition of `tests/specs` with `Spec::show` and reads it back. `order` (`tlc_string_order`: TLC's intern order from the `.tla` sources, a lexer for SANY's tokens, and TLC's startup strings; adapted from tla-rs, see docs/REFERENCES.md), with TLC's standard modules in `standard-modules/` (`scripts/standard-modules.sh` copies them from a jar; refresh them, and the SANY fixtures, together when the jar changes).
- `crates/kripke-cfg`: TLC configuration files, following TLC's `tlc2.tool.impl.ModelConfig`: `lexer` (TLA+ comments and tokens), `parser` (the sections and constant entries), `config` (the parsed form). Where TLC accepts any token, it asks for an identifier.
- `crates/kripke-value`: values with TLC's equality and ordering. `symbol` (`Symbols`: interned strings, compared by position, which is TLC's intern order as the front end fills the table), `value` (`Value<'v>`, `Copy`, its sets, tuples, records and functions references into an arena, and its normalizing constructors; `Value::copied` into a longer-lived arena; DESIGN.md, "Values in arenas"), `arena` (`Arena`: a `Bump` or a `Herd`'s member), `order` (`tlc_cmp`, `tlc_eq`, `try_sort`; comparisons across kinds are errors, as in TLC), `set` (elements, cardinality and membership of every set representation), `encode` (the canonical bytes fingerprints hash), `snapshot` (values written and read back exactly, for checkpoints), `display` (TLC's printed form), `pprint` (TLC's printer of long values, adapted from `tlc2.pprint`), `permute` (model values renamed: what a `SYMMETRY` permutation does to a state), `test_support` (values for tests, built only for them). Never use the standard library's sorts on values: an erring comparison is not a total order, and they may panic; use `try_sort`.
- `crates/kripke-eval`: a `Model` is a `Spec` bound to its `.cfg`. `model` (constants, overrides, interned strings, `Behavior`: Init, Next and fairness out of `SPECIFICATION`), `eval` (expressions to values: environments as indices into one vector of frames per evaluation, values and frames made in the arena the caller passes, thunks for arguments, the context of current and next states; errors boxed inside, `EvalError` at the crate's edge), `action` (initial states and successors, walked as TLC walks them; DESIGN.md, "Successors as TLC enumerates them"), `stdlib` (the standard modules' operators), `community` (the CommunityModules operators TLC implements in Java, evaluated as those overrides evaluate them), `vclock` (VectorClocks' `CausalOrder`), `json` (the Json module's readers), `fold` (constant subexpressions evaluated once, as TLC's `processConstants`), `split` (the next-state action split into TLC's actions), `temporal` (temporal formulas expanded into predicates), `tlc` (`TLCGet` and `TLCSet`: the level, registers, the run's settings and counts), `output` (where `Print` and the checker's notes go). Its `tests/common` is a small BFS used to compare counts with TLC; `tests/specs.rs` runs it on `tests/specs`.
- `crates/kripke-check`: the search. `search` (`check`: BFS in TLC's `doNext` order, level by level in batches, phases in parallel and in order as DESIGN.md's "Breadth first, level by level" says, results one worker's for any number of workers, the trace log of fingerprints and parents, counterexamples rebuilt by running actions again, `ASSUME`, refusals), `queue` (the queue of states to expand: collapse rows of indices into each variable's table of values, in blocks a batch each, those past `-queuemem` written to `queue-N.bin` in the run's directory, compressed with zstd; DESIGN.md, "States in the queue are small"), `fpstore` (the set of seen fingerprints: a `HashSet`, then a table sized by `-fpmem` of 55 kept bits and an 8-bit distance from home, written when three quarters full as sorted runs of (b + 55)-bit keys with a block index and a Bloom filter; looked up on the workers in phase 1, inserted in phase 2, read while written: shards behind locks while small, then atomic slots), `tracelog` (fingerprints and 40-bit parent places in the order states are found, in memory up to a cap and then appended to `log.bin` in the run's directory; read back for counterexamples and recovery), `checkpoint` (checkpoints at batch boundaries and their recovery: the trace log synced, the states to expand, a manifest with digests of the inputs replaced in one rename; DESIGN.md, "Checkpoints at batch boundaries"), `fingerprint` (XXH3-128 of each variable's encoding, then of those hashes; a successor reuses its parent's hash of an unchanged variable, the parent's hashes kept with its values in the queue's tables; the least over `SYMMETRY`'s permutations), `eliasfano` (the coding of a run's blocks), `search/`'s modules: `plan` (the configuration resolved against the model), `expand` (phase 1 on the workers), `in_order` (phases 2 and 3), `trace` (counterexamples rebuilt, `VIEW`, `ALIAS`) and `simulate` (`-simulate`: random traces), `liveness` (the normal form of fairness and properties; `liveness/`'s `graph`, the behavior graph and TLC's early check, `components`, the product, strongly connected components and lassos, and `saved`, the graph in a checkpoint) and `tableau` (TLC's tableau; DESIGN.md, "Liveness"), `dump` (`-dump`: the states found, or the state graph in GraphViz's dot language), `report` (TLC's messages and exit statuses), `fuzzing` (entry points for `fuzz/`'s `run_files` target, built only under cargo-fuzz), `error` (`CheckError`, and `StoreError` for the run directory's files: the system's error with its kind, a damaged file, a checkpoint of another run).
- `crates/kripke-oracle`: runs TLC and other checkers on the same inputs, caches and compares their results. `manifest` (corpus TOML files: groups of configurations sharing a spec and options, or `format = "tlaplus-examples"`), `examples` (tlaplus/Examples' per-specification `manifest.json`: its exhaustive models and the results TLC recorded), `oracle` (each checker's command line; all print TLC's messages), `tlc_output` (TLC's plain output into an `Outcome`), `outcome` (what a run found: its verdict and the numbers TLC reports), `glob` (name patterns with `*`, for choosing configurations), `hash` (SHA-256 digests of the inputs), `cache` (records keyed by oracle build, options, workers and input hashes), `run` (one model under a time limit, in a scratch `-metadir`, nothing written into the corpus), `compare` (which fields must match, and when counts are racy), `trace` (a counterexample read back from a run's output, compared step by step), `variants` (passing models made to fail partway, checked for deadlock, with smaller constants, or without fairness), `random` (models made at random from their seeds), and the `kripke-oracle` binary.
- `corpus/`: corpus manifests for `kripke-oracle` (`examples.toml`, and `specs.toml` for `tests/specs`, with `specs-tlc.txt`, its differences from TLC's newest build), `examples-quick.txt`, the quick examples whose result is not their manifest's, each with its cause, `workers-differ.txt`, those whose output depends on the number of workers, `tlc-tests.txt`, TLC's test models on which kripke differs, each under its cause, `community-tests.txt`, CommunityModules' tests on which it differs, `variants.txt`, the variants on which it differs, and `random.txt`, the models made at random on which it differs.
- `docs/`: design and plan. `scripts/`: `check.sh` and `check-secrets.sh` (each `--help`), `pgo.sh` (the profile-guided build, ROADMAP E4), `examples-quick.sh` (the quick models of tlaplus/Examples against their manifests), `specs-tlc.sh` (TLC run on `tests/specs`, kripke compared with it), `workers-compare.sh` (kripke at one worker against several on the quick examples), `tlc-tests.sh` (kripke against TLC on TLC's own test models), `community-tests.sh` (and on CommunityModules' tests), `variants.sh` (and on passing models made to fail partway, checked for deadlock, with smaller constants, or without fairness), `random.sh` (and on models made at random), `sany-fixtures.sh` and `standard-modules.sh` (SANY's exports of `tests/specs` and TLC's standard modules, from a jar), `remote-check.sh` (build and test over ssh on FreeBSD and the Pi, ROADMAP B2; the targets come from local notes, never from tracked files).
- `spikes/`: throwaway programs answering design questions, a separate workspace with its own lock file (`cd spikes && cargo build --release`), excluded from the conventions and the Definition of Done; each with a README of what it measured, how to rerun it and what it changed. `s1-fpstore` (the fingerprint store in memory and on disk), `s2-states` (encodings of queued states). Spike code is never copied into `crates/` as is.
- `examples/`: puzzles as specifications with tutorials (`docs/tutorials/`), a separate workspace with its own lock file: `kripke-puzzle` (a puzzle's text into a model, `kripke` run as a process, its `-result` JSON into the answer) and each puzzle's specification (`sudoku/`, `cube/`, `hanoi/`, whose `HanoiSeq.tla` is tlaplus/Examples' under REFERENCES.md's rules for adapted code; the cube's are printed by `kripke-puzzle cube --print-spec N` from its geometry, and a test keeps the files and the generator the same). The conventions apply; `scripts/check.sh examples` checks it. Nothing in `crates/` depends on it.
- `fuzz/`: cargo-fuzz targets, a separate workspace with its own lock file (`syntax`, `lower`, `cfg`, `sany_xml`, `snapshot`, `run_files`; its README says how to run them); `.github/workflows/fuzz.yml` runs each nightly.

A crate depends on another only once it uses it (cargo warns on unused dependencies); DESIGN.md's crate table is the planned graph.

## References and oracles

- **TLC is the semantic reference.** Where the language leaves a choice open, kripke does what TLC does, unless DESIGN.md's "Differences from TLC" records otherwise and why.
- **Read only permissively licensed checkers** (REFERENCES.md's table). Never open the source of a copyleft one (tlaplusplus is GPL-3.0); it may only be run as an oracle.
- **Adapted code carries a notice**: a comment at the top of the file with the project, URL, license and copyright line, a row in REFERENCES.md's "Adapted code", and the license text in `LICENSES/`. An idea or algorithm needs no notice; a design decision taken from a project names it in DESIGN.md.
- **Oracles run as processes**, never linked or vendored. Installing or running a third-party checker on this machine needs the maintainer's approval each time it is new.
- **A disagreement with TLC is explained, not voted away**: find the cause, then fix kripke or record the difference.
- **Refuse rather than check less.** An unsupported option, operator, configuration entry or temporal formula is an error naming it.

## Licensing is a design constraint

The project is MIT OR Apache-2.0 with no copyleft anywhere in the dependency graph. `deny.toml`'s license allow-list is permissive-only and excludes copyleft by omission; adding an MPL/LGPL/GPL dependency fails `cargo deny` by design. The fix is a change that edits the allow-list and says why, never a silent `exceptions` entry. Crates found to be incompatible go in `[bans] deny` by name.

## Conventions

**Workspace lints:** lints live in the root `Cargo.toml` under `[workspace.lints]`, and every crate opts in with `[lints] workspace = true`. A crate-local `[lints]` table is not added; a lint that one crate needs to relax is relaxed with a scoped `#[allow]` and a comment.

**Shared dependency versions** live in `[workspace.dependencies]`; crates use `dep = { workspace = true }`.

**Test file layout:** tests live in separate `*_tests.rs` files, registered at the bottom of the source file with:
```rust
#[cfg(test)]
#[path = "cli_tests.rs"]
mod cli_tests;
```
Integration tests live in each crate's `tests/`. TLA+ models used as tests live in `tests/specs/` at the root, one feature each; those only `crates/kripke/tests/` reads, with kripke's own front end, live in a directory there.

**Test naming:** `subject____condition____result`, with exactly four underscores between segments (`parse____unknown_option____is_refused`). Because consecutive underscores trip `non_snake_case`, every `*_tests.rs` file starts with:
```rust
#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]
```

**Test body:** Arrange, Act, Assert, separated by blank lines, without `// Arrange` comments. `rstest` for parameterized tests; `proptest` when a pure function has a round-trip, ordering or arithmetic invariant worth checking across many inputs (value ordering, state encoding, the fingerprint store against a `HashSet`). Prefer extracting a pure function over faking a filesystem or a process.

**No `.unwrap()` / `.expect()` in production code**: use `?`. `clippy.toml` allows them in tests only. No `panic!` in production code either: an evaluation error in a spec is a result reported with its location, never a panic. Workspace lints also warn on `cognitive_complexity`, `must_use_candidate`, `return_self_not_must_use`, `missing_errors_doc` (and deny `undocumented_unsafe_blocks`): a new public method that returns `Self` or a `Result` carries `#[must_use]` or an `# Errors` section.

**Errors:** `thiserror`, in each crate's `error.rs`. Public error enums are `#[non_exhaustive]`. `anyhow` only in binaries, spikes and tools. An error ignored on a cleanup path (`let _ =`) is logged when it leaves something behind (a spilled file, a half-written checkpoint).

**Unsafe:** `unsafe_op_in_unsafe_fn` is `forbid`, and `undocumented_unsafe_blocks` is `deny`: every `unsafe` block carries a `// SAFETY:` comment saying why it is sound. Every crate has `#![forbid(unsafe_code)]` in its `lib.rs` and `main.rs`. Lifting it (the fingerprint store's atomics or memory maps are the likely first case) is a change to argue for in DESIGN.md, confined to one module, with a spike or a measurement showing the safe version is not enough.

**Determinism:** results (verdicts, counts, depth, counterexamples) do not depend on the number of workers, thread timing or hash-map iteration order. Iteration over a `HashMap` never decides an output; use ordered collections or sort.

**Public docs:** every public item needs a doc comment (`missing_docs` is on). Rustdoc must not link to a repository-relative path like `docs/DESIGN.md`; use the absolute GitHub URL there and keep relative links in the Markdown files. `README.md` and `crates/README.md` are the exceptions: crates.io shows the first on the `kripke` crate's page and the second on the other crates', and resolves a relative link from the crate's directory, so their links are absolute (`https://github.com/jrobhoward/kripke/blob/HEAD/...`, an image's `raw/HEAD/...`).

**Prefer `use` imports over fully-qualified paths** in function bodies, except where two crates export the same name.

**`Cargo.lock` is committed**, for the main workspace and the spikes workspace, so a dependency change shows up in the diff.

**Never set `RUSTFLAGS=-Dwarnings` in CI** (or any shared `env:` block). It applies to dependency compilation too, so a new stable rustc that adds one warning anywhere in the graph reds every job. Pass `-Dwarnings` to `cargo clippy` explicitly instead.

## Definition of Done

Before considering any change to the main workspace complete:

- `scripts/check.sh` passes. It runs, each with a line of result: the tests, clippy with `-Dwarnings`, a build of every target, rustdoc with warnings as errors, `cargo fmt --check`, `cargo deny`, the MSRV check, `scripts/check-secrets.sh`, the test conventions (above), the `examples/` workspace's checks, and a CHANGELOG change for any change to `crates/` (a commit line `Changelog: none` when nothing a user would notice changed). Its tools: the MSRV toolchain and `cargo-deny`.
- `Cargo.lock` is committed.
- A secret-scan false positive is marked on its line with `secret-scan: allow`, never by loosening the script.
- No `.unwrap()` / `.expect()` / `panic!` in production code.
- New public items have doc comments.
- `CHANGELOG.md` has an entry for anything a user would notice.
- A checking feature has been compared with TLC through `kripke-oracle` on its item's corpus, and the comparison is stated in the change (which corpus, how many models, any difference and its cause).
- A performance claim has a BASELINE.md row with machine and date, against TLC on the same machine.

## Docs are part of "done"

Each file has one job; keep changes in the right one rather than restating across them. A change that leaves a narrative doc (README, DESIGN prose) wrong may add a line to ROADMAP.md's "Doc debt" instead of rewriting it then.

| File | Holds | Scope |
|---|---|---|
| `README.md` | What kripke does, how to build and run it, its status | Link out rather than expand |
| `crates/README.md` | What crates.io shows for the crates other than `kripke`: install that one | A few lines; those crates have no keywords, so that a search finds `kripke` |
| `docs/DESIGN.md` | Goals, architecture, decisions, improvements over TLC, differences from TLC, risks | Update when a decision changes; not a development log |
| `docs/ROADMAP.md` | The single plan: open work in sections by priority, test suites, open decisions, doc debt | Remove items as they land (CHANGELOG records them); add new work here, never in a second plan file |
| `docs/REFERENCES.md` | Other checkers as references and oracles, the rules, oracle versions in use, adapted code | Update when an oracle is added or its version changes, and with every adaptation |
| `docs/SUPPORT.md` | What is supported, refused and different from TLC, for a person choosing a checker | Tables and short lists; the reasons stay in DESIGN.md |
| `docs/BASELINE.md` | Measured runs, TLC's and kripke's, with machine and date | Rows are added, never edited |
| `docs/tutorials/*.md` | One example each, built step by step, with its measurements | Imperatives for the steps; otherwise the style below |
| `spikes/*/README.md` | What one spike measured, how to rerun it, what it changed | Written once; corrected, not extended |
| `CHANGELOG.md` | What changed: `Unreleased`, then a section per tagged version | Keep a Changelog format; one line per change |
| `CONTRIBUTING.md`, `SECURITY.md` | What a report or a change needs; what a specification can do, what counts as a vulnerability and where it is reported | Short; point at CLAUDE.md and DESIGN.md rather than repeat them |
| `CLAUDE.md` | Conventions and constraints a contributor needs before editing | Rules, not narrative |

## Writing style for `README.md`, `docs/**/*.md` and rustdoc

- **US English spelling**: color, behavior, license, labeled, center (decided 2026-11-26). Identifiers already spelled otherwise (`COLOURS`, `labelled()`) are code, renamed only in a change of their own.
- **No second person, no first person.** Not "your spec", "you can", "we chose". Describe kripke and what it does: "the checker refuses the option", "the search stops at the first violation". Imperatives are fine in instructions.
- **Bold is for bullet lead-ins only**: the first word or phrase of a list item. No bold mid-sentence, none in table cells, none opening a paragraph.
- **No decorative icons.** Write "yes" and "no" in tables.
- **Do not sell.** Avoid "the whole point", "load-bearing", "genuinely", "crucially", "deliberately", "notably", "blazing". State the fact and stop.
- **Plain words, short sentences.** Prefer "use" over "utilize", "about" over "approximately".
- **Understate the caveats.** "Not measured on a model with liveness" beats "a critical unverified gap".
- **Measured numbers carry their machine and date**, and what has not been measured is said plainly.
