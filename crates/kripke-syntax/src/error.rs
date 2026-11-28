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
    /// Every semantic error found, in order of place, as SANY reports
    /// them: an unknown name, an operator given the wrong number of
    /// arguments.
    #[error("{}", sany_report(.0))]
    Semantic(Vec<SemanticError>),
}

/// One semantic error, in SANY's words, where SANY places it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticError {
    /// Where.
    pub at: Option<kripke_ir::Loc>,
    /// What, as SANY words it (`Unknown operator: `y'.`).
    pub message: String,
    /// One of SANY's warnings rather than an error: reported with the
    /// errors, under `*** Warnings`, and alone it fails nothing.
    pub warning: bool,
}

/// SANY's report of semantic errors and warnings, as TLC prints it:
/// before `Parsing or semantic analysis failed.` when there are errors,
/// before the run when there are only warnings.
#[must_use]
pub fn sany_report(found: &[SemanticError]) -> String {
    let mut out = "Semantic errors:\n\n".to_owned();
    for (warning, title) in [(false, "Errors"), (true, "Warnings")] {
        let these: Vec<&SemanticError> = found.iter().filter(|e| e.warning == warning).collect();
        if these.is_empty() {
            continue;
        }
        out.push_str(&format!("*** {title}: {}\n\n", these.len()));
        for e in these {
            let at = e.at.as_ref().map(ToString::to_string).unwrap_or_default();
            out.push_str(&format!("{at}\n\n{}\n\n\n", e.message));
        }
    }
    out.push('\n');
    out
}

/// Why TLC's string order is not computed: where SANY would fail to read a
/// module, in SANY's words.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum OrderError {
    /// A comment `(*` not closed, from its line and column.
    #[error("Unterminated comment at line {0}, column {1}")]
    UnterminatedComment(usize, usize),
    /// A string not closed on its line.
    #[error("Unterminated string at line {0}, column {1}")]
    UnterminatedString(usize, usize),
    /// A `\` in a string that is no escape.
    #[error("Invalid escape in string at line {0}, column {1}")]
    InvalidEscape(usize, usize),
    /// A character that starts no token.
    #[error("Unexpected character {0:?} at line {1}, column {2}")]
    UnexpectedCharacter(char, usize, usize),
    /// No `---- MODULE` line.
    #[error("Expected a module header such as ---- MODULE Name ----")]
    NoHeader,
    /// A module that is neither beside the specification, in the library,
    /// among the standard modules nor inside the file.
    #[error("Cannot find source file for module {module} imported in module {importer}.")]
    NotFound {
        /// The module looked for.
        module: String,
        /// The module that names it.
        importer: String,
    },
}
