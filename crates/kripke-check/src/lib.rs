//! The state-space search.
//!
//! Breadth-first search over the reachable states, level by level across
//! worker threads, so counts and the first counterexample found are the
//! same for any number of workers and every safety counterexample is a
//! shortest one. Around it: the set of states seen (fingerprints, in memory
//! and then on disk), the queue of states to expand, the trace records a
//! counterexample is rebuilt from, checkpoints at level boundaries,
//! random simulation, and later liveness checking.
//!
//! Empty until ROADMAP K1.

#![forbid(unsafe_code)]
