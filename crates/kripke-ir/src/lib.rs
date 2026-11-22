//! The semantic tree kripke checks.
//!
//! A module here is what SANY's semantic analysis produces: every name
//! resolved to its declaration or definition, every operator application
//! with its operands, levels (constant, state, action, temporal) computed,
//! and each node's location in the source. Two front ends produce it:
//! `kripke-sany`, from SANY's XML export, and later kripke's own parser
//! (ROADMAP P1). Everything after the front end reads only this crate, so
//! the parser can replace the XML import without touching evaluation or
//! search, and the two front ends can be compared node for node.
//!
//! Empty until ROADMAP F1.

#![forbid(unsafe_code)]
