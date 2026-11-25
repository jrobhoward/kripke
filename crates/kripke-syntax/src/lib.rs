//! kripke's own TLA+ front end (ROADMAP P1), so that kripke can check a
//! specification without Java: for now the lexer; the parser, name
//! resolution and level checking follow, compared with SANY's semantic
//! tree.
//!
//! ```
//! use kripke_syntax::{Tok, lex};
//! let tokens = lex("---- MODULE M ----\nx == 1 \\/ 2\n====\n")?;
//! assert!(tokens.iter().any(|t| t.kind == Tok::Op("\\/")));
//! # Ok::<(), kripke_syntax::LexError>(())
//! ```

#![forbid(unsafe_code)]

mod lexer;

pub use lexer::{LexError, Tok, Token, lex};
