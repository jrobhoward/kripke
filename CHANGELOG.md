# Changelog

All notable changes are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- The workspace: crates `kripke` (the command), `kripke-ir`, `kripke-sany`,
  `kripke-cfg`, `kripke-value`, `kripke-eval`, `kripke-check` and
  `kripke-oracle`, each documented with its job and empty until its
  ROADMAP item; `scripts/check.sh`, `scripts/check-secrets.sh`, CI, and the
  design, roadmap, references and baseline documents.
- `kripke` reads TLC's command line (`-config`, `-workers N|auto`,
  `-deadlock`, `-checkpoint`, `-metadir`, `-recover`, `-simulate [num=N]`,
  `-depth`, `-fp`, `-seed`, `-noGenerateSpecTE`, `-help`, `-version`),
  refuses options it does not know (exit 2), and does not check anything
  yet (exit 255).
- `kripke-cfg` reads TLC configuration files (ROADMAP C1): every keyword
  of TLC's `ModelConfig`, singular and plural, with TLA+ comments;
  constants as values (integers, strings, booleans, model values, sets),
  operator definitions `F(a, b) = v`, replacements `c <- d`, module-scoped
  `[M]` forms and instance paths `I!c`. Errors give line and column; a
  single-name entry given twice, an escape in a string, a negative or
  out-of-range integer and a stray symbol are refused. All 129
  configuration files of the bulkhead corpus parse.
