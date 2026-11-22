//! TLC model configuration files (`.cfg`).
//!
//! A configuration names the specification (`SPECIFICATION`, or `INIT` and
//! `NEXT`), gives values to constants (`CONSTANTS A = A`, `N = 3`,
//! `Op <- Other`), and lists what to check: `INVARIANT`, `PROPERTY`,
//! `CONSTRAINT`, `ACTION_CONSTRAINT`, `SYMMETRY`, `VIEW`, `ALIAS`,
//! `CHECK_DEADLOCK`. This crate parses the text into those parts; checking
//! that the names exist is the checker's job.
//!
//! Empty until ROADMAP C1.

#![forbid(unsafe_code)]
