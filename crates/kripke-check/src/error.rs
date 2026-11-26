//! What a check cannot do: a model it cannot check as configured
//! ([`CheckError`]), and a file of the run's directory it cannot read or
//! write ([`StoreError`]).

use std::io;
use std::path::{Path, PathBuf};

use kripke_eval::EvalError;
use thiserror::Error;

/// Why kripke does not check a temporal property: put into
/// [`CheckError::Unsupported`] where the search is planned.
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

/// Why a `SYMMETRY` set is refused: put into [`CheckError::Config`] with
/// the set's name.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum SymmetryError {
    /// A permutation maps a model value to something else.
    #[error("permutations must be of model values")]
    NotModelValues,
}

/// A model kripke cannot check as configured.
#[derive(Debug, Clone, PartialEq, Error)]
#[non_exhaustive]
pub enum CheckError {
    /// The configuration does not fit the specification.
    #[error("{0}")]
    Config(String),
    /// Something kripke does not check yet.
    #[error("not supported: {0}")]
    Unsupported(String),
    /// An error before the search started (binding constants, finding
    /// the next-state action, the symmetry set).
    #[error("{0}")]
    Eval(EvalError),
    /// A checkpoint that cannot be recovered.
    #[error("cannot recover the checkpoint: {0}")]
    Checkpoint(StoreError),
}

impl From<EvalError> for CheckError {
    fn from(e: EvalError) -> Self {
        match e {
            EvalError::Config(m) => Self::Config(m),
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
