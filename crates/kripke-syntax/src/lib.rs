//! kripke's own TLA+ front end (ROADMAP P1), so that kripke can check a
//! specification without Java: the lexer and the parser to a syntax tree;
//! name resolution and level checking follow, compared with SANY's
//! semantic tree.
//!
//! ```
//! use kripke_syntax::{ExprKind, Unit, parse};
//! let module = parse("---- MODULE M ----\nx == 1 + 2 * 3\n====\n")?;
//! let Unit::Definition(d) = &module.units[0] else { unreachable!() };
//! assert!(matches!(&d.body.kind, ExprKind::Infix("+", _, _)));
//! assert_eq!((d.body.span.col, d.body.span.end_col), (6, 14));
//! # Ok::<(), kripke_syntax::ParseError>(())
//! ```

#![forbid(unsafe_code)]

pub mod ast;
mod context;
mod error;
mod levels;
mod lexer;
mod lower;
mod parser;

pub use ast::{Bound, Definition, Expr, ExprKind, Instance, Module, PathStep, Span, Unit};
pub use context::{Declarations, declarations};
pub use error::{LexError, LowerError, ParseError};
pub use lexer::{Tok, Token, lex};
pub use lower::lower;
pub use parser::{canonical, parse, parse_all};
