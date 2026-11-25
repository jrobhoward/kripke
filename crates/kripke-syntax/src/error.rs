//! What the front end refuses.

use thiserror::Error;

/// Text that is not TLA+.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum LexError {
    /// No `---- MODULE` line.
    #[error("no module: no line of dashes followed by MODULE")]
    NoModule,
    /// A string not closed on its line.
    #[error("line {line}, column {col}: a string not closed")]
    String {
        /// Where it starts.
        line: u32,
        /// Where it starts.
        col: u32,
    },
    /// A comment `(*` not closed.
    #[error("line {line}, column {col}: a comment not closed")]
    Comment {
        /// Where it starts.
        line: u32,
        /// Where it starts.
        col: u32,
    },
    /// A character or a `\` word that is no token.
    #[error("line {line}, column {col}: unexpected {text}")]
    Unexpected {
        /// What was found.
        text: String,
        /// Where.
        line: u32,
        /// Where.
        col: u32,
    },
}

/// A module that is not TLA+: its tokens, or their order.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum ParseError {
    /// Its text is not TLA+ tokens.
    #[error(transparent)]
    Lex(#[from] LexError),
    /// Its tokens are not in an order TLA+ allows.
    #[error("line {line}, column {col}: {message}")]
    Syntax {
        /// What was wrong.
        message: String,
        /// Where.
        line: u32,
        /// Where.
        col: u32,
    },
}

/// A module the lowering to `kripke-ir` cannot take.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum LowerError {
    /// A module named by `EXTENDS` that the loader does not have.
    #[error("cannot find module {0}")]
    Module(String),
    /// A name that nothing defines or declares where it is used, and
    /// where, as SANY places it.
    #[error("unknown name {name}{}", at.as_ref().map(|l| format!(" ({l})")).unwrap_or_default())]
    Undefined {
        /// The name.
        name: String,
        /// The innermost expression that uses it.
        at: Option<kripke_ir::Loc>,
    },
    /// What the lowering does not do yet.
    #[error("not lowered yet: {0}")]
    Unsupported(String),
}
