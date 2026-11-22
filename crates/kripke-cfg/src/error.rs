//! Errors reading a configuration file.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

use crate::config::Pos;

/// A configuration file kripke cannot read.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum CfgError {
    /// The file could not be read.
    #[error("cannot read {path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// A character that starts no token of a configuration file.
    #[error("line {}, column {}: unexpected character {found:?}", pos.line, pos.column)]
    UnexpectedChar {
        /// Where.
        pos: Pos,
        /// The character.
        found: char,
    },
    /// A `(*` comment that is never closed.
    #[error("line {}, column {}: comment not closed", pos.line, pos.column)]
    UnclosedComment {
        /// Where the comment starts.
        pos: Pos,
    },
    /// A string literal that is never closed on its line.
    #[error("line {}, column {}: string not closed", pos.line, pos.column)]
    UnclosedString {
        /// Where the string starts.
        pos: Pos,
    },
    /// A backslash in a string literal; TLC supports no escape sequences in
    /// configuration files.
    #[error("line {}, column {}: escape sequences are not supported in strings", pos.line, pos.column)]
    EscapeInString {
        /// Where the string starts.
        pos: Pos,
    },
    /// An integer literal outside TLC's 32-bit range.
    #[error("line {}, column {}: integer {text} is out of range (TLC's integers are 32-bit)", pos.line, pos.column)]
    IntegerOutOfRange {
        /// Where.
        pos: Pos,
        /// The literal.
        text: String,
    },
    /// A token other than the one the grammar needs there.
    #[error("line {}, column {}: expected {expected}, found {found}", pos.line, pos.column)]
    Expected {
        /// Where.
        pos: Pos,
        /// What the grammar needs.
        expected: &'static str,
        /// What is there.
        found: String,
    },
    /// The file ends where the grammar needs more.
    #[error("unexpected end of file: expected {expected}")]
    UnexpectedEnd {
        /// What the grammar needs.
        expected: &'static str,
    },
    /// A single-name entry given twice.
    #[error("line {}, column {}: {keyword} is given twice", pos.line, pos.column)]
    Twice {
        /// Where the second one is.
        pos: Pos,
        /// The keyword.
        keyword: &'static str,
    },
}
