//! Errors of the `kripke` command.

use thiserror::Error;

/// A command line kripke cannot run.
///
/// An option kripke does not know is refused rather than ignored: a run
/// that silently drops `-checkpoint` or `-simulate` would check something
/// other than what was asked.
#[derive(Debug, Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum CliError {
    /// An argument that is not valid UTF-8.
    #[error("argument is not valid UTF-8: {0}")]
    NotUtf8(String),
    /// An option kripke does not know or does not support yet.
    #[error("unknown or unsupported option {0}")]
    UnknownOption(String),
    /// An option given without the value it takes.
    #[error("{0} needs a value")]
    MissingValue(&'static str),
    /// An option's value that is not one it accepts.
    #[error("invalid value for {option}: {value} ({expected})")]
    InvalidValue {
        /// The option, with its dash.
        option: &'static str,
        /// The value as given.
        value: String,
        /// What the option accepts.
        expected: &'static str,
    },
    /// No specification named.
    #[error("no specification given")]
    MissingSpec,
    /// A second positional argument after the specification.
    #[error("unexpected argument {0} (one specification only)")]
    ExtraArgument(String),
    /// An option of a cargo feature this build of kripke left out.
    #[error("{0} needs kripke built with the {1} feature (cargo build --features {1})")]
    NotBuilt(&'static str, &'static str),
    /// Options that cannot be used together.
    #[error("{0} and {1} cannot be used together")]
    Conflict(&'static str, &'static str),
    /// One of TLC's options kripke refuses, and why.
    #[error("{option} is not supported: {why}")]
    Refused {
        /// The option, with its dash.
        option: &'static str,
        /// Why.
        why: &'static str,
    },
}
