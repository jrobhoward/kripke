//! Evaluates `kripke-ir` expressions to `kripke-value` values.
//!
//! Given constants from a model configuration, it enumerates the initial
//! states, the successors of a state under the next-state action, and
//! decides state predicates (invariants, constraints) and action predicates
//! (`[][A]_v` properties, action constraints). An evaluation error is a
//! value returned to the checker with its location, never a panic.
//!
//! Empty until ROADMAP E1.

#![forbid(unsafe_code)]
