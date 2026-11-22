//! Errors of the oracle harness.
//!
//! A wrapped cause is the error's `source`, not part of its message, so
//! that a report printing the chain (`{:#}` with anyhow) shows it once.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Something the harness could not do.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum OracleError {
    /// A file or directory could not be read or written.
    #[error("{path}")]
    Io {
        /// The file or directory.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// A corpus manifest that is not valid TOML of the expected shape.
    #[error("corpus manifest {path}: {message}")]
    Manifest {
        /// The manifest.
        path: PathBuf,
        /// What is wrong.
        message: String,
    },
    /// The environment variable naming a corpus's root is not set, and no
    /// root was given.
    #[error("corpus {corpus}: set {env} to its root directory, or pass --root")]
    RootUnset {
        /// The corpus.
        corpus: String,
        /// The variable.
        env: String,
    },
    /// Two configurations of a corpus resolve to the same model name.
    #[error("corpus {corpus}: model {model} appears twice")]
    DuplicateModel {
        /// The corpus.
        corpus: String,
        /// The model.
        model: String,
    },
    /// A recorded result that cannot be read back.
    #[error("record {path}")]
    Record {
        /// The record.
        path: PathBuf,
        /// Why.
        #[source]
        source: serde_json::Error,
    },
    /// An oracle's program could not be started.
    #[error("cannot start {program}")]
    Spawn {
        /// The program.
        program: String,
        /// Why.
        #[source]
        source: io::Error,
    },
}

impl OracleError {
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Self {
        let path = path.into();
        move |source| Self::Io { path, source }
    }
}
