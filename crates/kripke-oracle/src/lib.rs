//! Runs other model checkers on the same models and compares their results
//! with kripke's.
//!
//! TLC is the reference; the other checkers listed in docs/REFERENCES.md
//! give second opinions where TLC's behaviour looks accidental. Each oracle
//! is a command line and a reader for its output, and each run is recorded
//! (verdict, violated name, distinct and generated states, depth, trace
//! length, time) under the checker's version and the hashes of the spec and
//! configuration, so a slow TLC run is made once and compared many times.
//! Oracles run as separate processes; none is linked.
//!
//! Empty until ROADMAP O1.

#![forbid(unsafe_code)]
