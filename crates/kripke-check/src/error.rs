//! What a check cannot do: a model it cannot check as configured
//! ([`CheckError`]), and a file of the run's directory it cannot read or
//! write ([`StoreError`]).

use std::io;
use std::path::{Path, PathBuf};

use kripke_eval::EvalError;
use kripke_value::ValueError;
use thiserror::Error;

/// Why kripke does not check a temporal property: put into
/// [`Unsupported::Temporal`] where the search is planned.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum TemporalError {
    /// An action predicate inside a temporal formula other than as `<>[]A`
    /// or `[]<>A`, in TLC's words (`EC.TLC_LIVE_WRONG_FORMULA_FORMAT`).
    #[error("Temporal formulas containing actions must be of forms <>[]A or []<>A.")]
    ActionForm,
    /// More cases in the property's normal form than kripke checks.
    #[error("more than {0} cases to check")]
    TooManyCases(usize),
    /// A tableau of more nodes than kripke builds.
    #[error("a tableau of more than {0} nodes")]
    TableauTooLarge(usize),
    /// One of the others, in the property named.
    #[error("PROPERTY {name}: {why}")]
    Property {
        /// The property's name.
        name: String,
        /// Why it is not checked.
        why: Box<TemporalError>,
    },
}

/// Why a `SYMMETRY` set is refused: put into [`ConfigError::Symmetry`]
/// with the set's name.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum SymmetryError {
    /// A permutation maps a model value to something else.
    #[error("permutations must be of model values")]
    NotModelValues,
    /// An element of the set is not a function.
    #[error("not a set of permutations")]
    NotPermutations,
    /// The set's elements cannot be listed.
    #[error("{0}")]
    Elements(ValueError),
}

/// A configuration that does not fit the specification or the options.
#[derive(Debug, Clone, PartialEq, Error)]
#[non_exhaustive]
pub enum ConfigError {
    /// A name in the configuration with no definition in the
    /// specification, in TLC's words.
    #[error(
        "The {kind} {name} specified in the configuration file\nis not defined in the \
         specification."
    )]
    NoDefinition {
        /// TLC's word for what the configuration names there: "invariant",
        /// "view function".
        kind: &'static str,
        /// The name.
        name: String,
    },
    /// A `SYMMETRY` set refused.
    #[error("SYMMETRY {name}: {why}")]
    Symmetry {
        /// The set's name in the configuration.
        name: String,
        /// Why it is refused.
        why: SymmetryError,
    },
    /// More `-reach` goals than a state's bits.
    #[error("-reach: more than {0} goals")]
    TooManyGoals(usize),
    /// A `-reach` goal with no definition.
    #[error("-reach: no definition {0}")]
    NoGoal(String),
    /// The evaluator's own refusal of the configuration, in its words.
    #[error("{0}")]
    Model(kripke_eval::BindError),
    /// A `PROPERTY` of action level (primes, no temporal operator), in
    /// TLC's words, with the place of its formula.
    #[error(
        "The formula {name} at {at} is an action-level formula (i.e., it contains no temporal operators). Only temporal-level (or state-level) formulas are allowed under PROPERTY or PROPERTIES. To check that action {name} holds in *every* step of the behavior, define a temporal property: Let A be the formula at {at}; rewrite A as [][A]_v, where v is a state function (typically the tuple of variables) (compare page 90 of Specifying Systems at https://lamport.azurewebsites.net/tla/book.html)."
    )]
    ActionProperty {
        /// Its name in the configuration.
        name: String,
        /// Its formula's place.
        at: String,
    },
    /// A constant-level invariant or constraint that is false, in TLC's
    /// words.
    #[error("The {what} of {name} is equal to FALSE")]
    ConstantFalse {
        /// "invariant", "constraint" or "action constraint".
        what: &'static str,
        /// Its name in the configuration.
        name: String,
    },
}

/// Something kripke does not check yet, or options it does not combine.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum Unsupported {
    /// A configuration section kripke reads but does not act on
    /// (`_PERIODIC`, `_RL_REWARD`, `_POSSIBLE`).
    #[error("{0} in the configuration")]
    Section(&'static str),
    /// A temporal property kripke does not check.
    #[error("{0}")]
    Temporal(TemporalError),
    /// `-reach` with an option it does not combine with (`recover`,
    /// `simulate`).
    #[error("-reach with -{0}")]
    ReachWith(&'static str),
    /// `-difftrace` with `ALIAS`, after which TLC prints only a trace's
    /// first state.
    #[error("-difftrace with ALIAS (TLC 2026.02.28 prints only the trace's first state)")]
    DiffTraceWithAlias,
}

/// A model kripke cannot check as configured.
#[derive(Debug, Clone, PartialEq, Error)]
#[non_exhaustive]
pub enum CheckError {
    /// The configuration does not fit the specification.
    #[error("{0}")]
    Config(ConfigError),
    /// Something kripke does not check yet.
    #[error("not supported: {0}")]
    Unsupported(Unsupported),
    /// The workers' threads could not be started.
    #[error("cannot start {workers} workers: {why}")]
    Workers {
        /// The workers asked for.
        workers: usize,
        /// The system's reason.
        why: String,
    },
    /// A temporal property with an action other than as `<>[]A` or
    /// `[]<>A`, which TLC refuses in these words (its status 255).
    #[error("{}", TemporalError::ActionForm)]
    ActionForm,
    /// A worker panicked, which is a bug in kripke.
    #[error("internal: a {0} worker panicked")]
    WorkerPanicked(&'static str),
    /// An invariant with primes or temporal operators, which TLC refuses
    /// before the search (its status 76), in its words: for primes, with
    /// its note on a bug of its level checking.
    #[error("{}", not_state_predicate(name, *primed))]
    NotStatePredicate {
        /// The invariant's name.
        name: String,
        /// Whether of action level (primes) rather than temporal.
        primed: bool,
    },
    /// Initial states without a next-state action, in TLC's words.
    #[error("No next state actions defined to generate successor states from.")]
    NoNext,
    /// An error before the search started (binding constants, finding
    /// the next-state action, the symmetry set).
    #[error("{0}")]
    Eval(EvalError),
    /// A checkpoint that cannot be recovered.
    #[error("cannot recover the checkpoint: {0}")]
    Checkpoint(StoreError),
    /// `-dump`'s file could not be made or finished.
    #[error("cannot write the dump: {0}")]
    Dump(StoreError),
}

/// TLC's refusal of an invariant that is not a state predicate.
fn not_state_predicate(name: &str, primed: bool) -> String {
    let mut out = format!(
        "The invariant {name} is not a state predicate (one with no primes or temporal operators)."
    );
    if primed {
        out.push_str(
            "\nNote that a bug can cause TLC to incorrectly report this error.\n\
             If you believe your TLA+ or PlusCal specification to be correct,\n\
             please check if this bug described in LevelNode.java starting at line 590ff affects you.",
        );
    }
    out
}

impl From<ConfigError> for CheckError {
    fn from(e: ConfigError) -> Self {
        Self::Config(e)
    }
}

impl From<Unsupported> for CheckError {
    fn from(e: Unsupported) -> Self {
        Self::Unsupported(e)
    }
}

impl From<EvalError> for CheckError {
    fn from(e: EvalError) -> Self {
        match e {
            EvalError::Config(m) => Self::Config(ConfigError::Model(m)),
            other => Self::Eval(other),
        }
    }
}

/// What went wrong with the run's directory: the set of seen states'
/// runs, the trace log, a checkpoint. The kinds tell a disk that is full
/// or cannot be written ([`StoreError::Io`], with the system's kind of
/// error) from a file that is not what was written
/// ([`StoreError::Damaged`]) and from a checkpoint of another run
/// ([`StoreError::Mismatch`]), which their messages alone did not.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum StoreError {
    /// A file or directory that could not be made, read, written or
    /// synced.
    #[error("{}: {message}", path.display())]
    Io {
        /// The file or directory.
        path: PathBuf,
        /// The system's kind of error: [`io::ErrorKind::StorageFull`],
        /// [`io::ErrorKind::PermissionDenied`] and the rest.
        kind: io::ErrorKind,
        /// The system's message.
        message: String,
    },
    /// A file whose contents are not what kripke wrote: cut short, a
    /// digest that does not match, a block that does not decode.
    #[error("{}: {what}", path.display())]
    Damaged {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        what: String,
    },
    /// No checkpoint where one was asked for.
    #[error("no checkpoint in {}", .0.display())]
    NoCheckpoint(PathBuf),
    /// A checkpoint this run cannot go on from: of another format or
    /// version of kripke, or of other inputs.
    #[error("{0}")]
    Mismatch(String),
    /// More distinct states than a place in the trace log can number.
    #[error("more than {limit} distinct states, the trace log's limit")]
    LogFull {
        /// The most states the log holds.
        limit: u64,
    },
    /// More distinct values of one variable than its table can number.
    #[error(
        "the variable {variable} has taken more than {limit} distinct values, the limit of \
         the queue's table of a variable's values"
    )]
    TableFull {
        /// The variable.
        variable: String,
        /// The most values a table holds.
        limit: u64,
    },
    /// A trace log that outgrew memory with no directory to go to.
    #[error("the trace log has no directory")]
    NoDirectory,
}

impl StoreError {
    /// The system's error `e` on `path`.
    pub(crate) fn io(path: &Path, e: &io::Error) -> Self {
        Self::Io {
            path: path.to_owned(),
            kind: e.kind(),
            message: e.to_string(),
        }
    }

    /// `path` is not what was written: `what` is wrong with it.
    pub(crate) fn damaged(path: &Path, what: impl Into<String>) -> Self {
        Self::Damaged {
            path: path.to_owned(),
            what: what.into(),
        }
    }

    /// The system's kind of error, when it was the system's: a full disk
    /// is `Some(io::ErrorKind::StorageFull)`.
    #[must_use]
    pub fn kind(&self) -> Option<io::ErrorKind> {
        match self {
            Self::Io { kind, .. } => Some(*kind),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod error_tests;
