//! Evaluates `kripke-ir` expressions to `kripke-value` values.
//!
//! A [`Model`] is a specification bound to its configuration: constants
//! given values, definitions overridden, strings interned. It enumerates
//! the initial states and the successors of a state as TLC does
//! ([`Model::init_states`], [`Model::next_states`]), and decides state
//! predicates (invariants, constraints) and action predicates (`[][A]_v`
//! properties, action constraints). The standard modules' operators are
//! evaluated natively, as TLC evaluates them in Java. An evaluation error
//! is a value returned with its location, never a panic.

#![forbid(unsafe_code)]

mod action;
mod community;
mod error;
mod eval;
mod fold;
mod json;
mod model;
pub mod output;
mod split;
mod stdlib;
mod temporal;
mod tlc;
mod vclock;

pub use error::{BindError, EvalError, JAVA_EXCEPTION, Raised, partial_state};
pub use eval::set_thread_stack;
pub use model::{Behavior, Model, State, config_texts};
pub use split::Action;
pub use temporal::{Live, OfNext, Pred};
pub use tlc::{
    Counts, Run, Stats, exit_requested, level, set_counts, set_level, set_run, set_stats, stats,
    take_exit, take_middles,
};
