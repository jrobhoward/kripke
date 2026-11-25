//! kripke's own TLA+ front end (ROADMAP P1), so that kripke can check a
//! specification without Java: the lexer and the parser to a syntax tree;
//! name resolution and level checking follow, compared with SANY's
//! semantic tree.
//!
//! ```
//! use kripke_syntax::{Expr, Unit, parse};
//! let module = parse("---- MODULE M ----\nx == 1 + 2 * 3\n====\n")?;
//! let Unit::Definition(d) = &module.units[0] else { unreachable!() };
//! assert!(matches!(&d.body, Expr::Infix("+", _, _)));
//! # Ok::<(), kripke_syntax::ParseError>(())
//! ```

#![forbid(unsafe_code)]

pub mod ast;
mod context;
mod error;
mod lexer;
mod parser;

pub use ast::{Bound, Definition, Expr, Instance, Module, PathStep, Unit};
pub use context::{Declarations, declarations};
pub use error::{LexError, ParseError};
pub use lexer::{Tok, Token, lex};
pub use parser::{canonical, parse, parse_all};
