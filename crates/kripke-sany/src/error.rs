//! Errors reading SANY's export.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// SANY's export could not be produced or read.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SanyError {
    /// A file could not be read, or `java` could not be started.
    #[error("{path}")]
    Io {
        /// The file or program.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// SANY rejected the specification, or failed: its exit status and
    /// what it printed.
    #[error("SANY failed on {spec} (exit {status:?}):\n{output}")]
    Export {
        /// The specification.
        spec: PathBuf,
        /// SANY's exit status, if it exited.
        status: Option<i32>,
        /// What it printed.
        output: String,
    },
    /// The export is not well-formed XML.
    #[error("not well-formed XML")]
    Xml(#[source] roxmltree::Error),
    /// An element the schema requires is missing.
    #[error("XML line {line}: <{parent}> has no <{element}>")]
    Missing {
        /// The missing element.
        element: &'static str,
        /// The element it should be in.
        parent: String,
        /// The parent's line in the XML.
        line: u32,
    },
    /// An element where the schema allows none of its kind.
    #[error("XML line {line}: unexpected <{found}> in {context}")]
    Unexpected {
        /// The element found.
        found: String,
        /// What was being read.
        context: &'static str,
        /// Its line in the XML.
        line: u32,
    },
    /// A reference to a UID the context table does not have, or has as
    /// another kind of entry.
    #[error("XML line {line}: UID {uid} is not a {expected} in the context table")]
    BadReference {
        /// The UID.
        uid: u64,
        /// The kind of entry the reference needs.
        expected: &'static str,
        /// The reference's line in the XML.
        line: u32,
    },
    /// A built-in operator kripke does not know.
    #[error("XML line {line}: unknown built-in operator {name}")]
    UnknownBuiltIn {
        /// SANY's name for it.
        name: String,
        /// Its line in the XML.
        line: u32,
    },
    /// A number, level or kind that does not parse.
    #[error("XML line {line}: invalid {what} {text:?}")]
    Invalid {
        /// What it should be.
        what: &'static str,
        /// The text.
        text: String,
        /// Its line in the XML.
        line: u32,
    },
}
