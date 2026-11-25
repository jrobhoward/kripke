//! Errors of evaluation.

use std::fmt;

use kripke_ir::Loc;
use kripke_value::ValueError;
use thiserror::Error;

/// Where an error happened, if known, for messages.
fn at(loc: &Option<Loc>) -> String {
    loc.as_ref().map_or_else(String::new, |l| format!(" ({l})"))
}

/// An error TLC would report while binding the configuration or
/// evaluating the specification. It is a result, never a panic.
#[derive(Debug, Clone, PartialEq, Error)]
#[non_exhaustive]
pub enum EvalError {
    /// The configuration does not fit the specification.
    #[error("configuration: {0}")]
    Config(String),
    /// A construct or operator kripke does not evaluate yet.
    #[error("not supported: {what}{}", at(loc))]
    Unsupported {
        /// What it is.
        what: String,
        /// Where.
        loc: Option<Loc>,
    },
    /// An evaluation error TLC reports: a value of the wrong kind, an
    /// argument outside a function's domain, `CHOOSE` with no element,
    /// overflow, a false `Assert`.
    #[error("{message}{}", at(loc))]
    Eval {
        /// What went wrong.
        message: String,
        /// Where.
        loc: Option<Loc>,
    },
    /// A variable read before it has a value: an unprimed one in the
    /// initial predicate, or a primed one in the next-state action.
    #[error("{}{} is used before it has a value{}", variable, if *primed { "'" } else { "" }, at(loc))]
    Unassigned {
        /// The variable.
        variable: String,
        /// Whether it is primed.
        primed: bool,
        /// Where.
        loc: Option<Loc>,
    },
    /// A false `Assert`, with its second argument as TLC prints it.
    #[error("The first argument of Assert evaluated to FALSE; the second argument was:\n{shown}")]
    AssertFailed {
        /// The second argument, printed.
        shown: String,
    },
    /// A state the initial predicate or the next-state action does not
    /// give every variable a value in.
    #[error("{which} state is not completely specified: {variable} has no value")]
    NotSpecified {
        /// "Initial" or "Successor".
        which: &'static str,
        /// The first variable without a value.
        variable: String,
    },
}

/// The message of [`EvalError::found`].
const FOUND: &str = "internal: ENABLED found a successor";

/// An error inside evaluation, boxed, so that an evaluation's result is
/// the size of a value (24 bytes), not of an error (64): each call keeps
/// one on its stack.
pub(crate) type Fail = Box<EvalError>;

impl EvalError {
    /// An evaluation error at `loc`.
    #[cold]
    #[inline(never)]
    pub(crate) fn eval(message: impl fmt::Display, loc: Option<&Loc>) -> Fail {
        Box::new(Self::Eval {
            message: message.to_string(),
            loc: loc.cloned(),
        })
    }

    /// An unsupported construct at `loc`.
    #[cold]
    #[inline(never)]
    pub(crate) fn unsupported(what: impl fmt::Display, loc: Option<&Loc>) -> Fail {
        Box::new(Self::Unsupported {
            what: what.to_string(),
            loc: loc.cloned(),
        })
    }

    /// What stops a walk for `ENABLED` at its first successor; never
    /// leaves [`crate::Model::enabled`].
    #[cold]
    #[inline(never)]
    pub(crate) fn found() -> Fail {
        Box::new(Self::Eval {
            message: FOUND.to_owned(),
            loc: None,
        })
    }

    /// Whether `e` is [`EvalError::found`]'s.
    pub(crate) fn is_found(e: &Self) -> bool {
        matches!(e, Self::Eval { message, loc: None } if message == FOUND)
    }

    /// A value error at `loc`.
    #[cold]
    #[inline(never)]
    pub(crate) fn value(error: &ValueError, loc: Option<&Loc>) -> Fail {
        Self::eval(error, loc)
    }
}
