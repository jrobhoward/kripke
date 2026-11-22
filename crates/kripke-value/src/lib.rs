//! TLA+ values: booleans, integers, strings, model values, sets, functions,
//! records, tuples and sequences, and the lazily enumerated sets (intervals,
//! `SUBSET S`, `[S -> T]`, ...).
//!
//! Equality and ordering follow TLC's, since TLC's ordering decides what
//! `CHOOSE` returns and the order in which sets are enumerated, and so the
//! states a model reaches. Fingerprints are kripke's own (docs/DESIGN.md,
//! "Fingerprints"): wider than TLC's 64 bits, and computed per variable.
//!
//! Empty until ROADMAP V1.

#![forbid(unsafe_code)]
