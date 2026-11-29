//! kripke's own TLA+ front end, so that kripke can check a specification
//! without Java: the lexer, the parser to a syntax tree, SANY's order of
//! declarations and definitions, the lowering to `kripke-ir`'s semantic
//! tree with names resolved, and SANY's levels, compared with SANY's export
//! (DESIGN.md, "The semantic tree is the front end's boundary").
//!
//! ```
//! use kripke_syntax::{ExprKind, Unit, parse};
//! let module = parse("---- MODULE M ----\nx == 1 + 2 * 3\n====\n")?;
//! let Unit::Definition(d) = &module.units[0] else { unreachable!() };
//! assert!(matches!(&d.body.kind, ExprKind::Infix("+", _, _, _)));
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
mod order;
mod parser;

pub use ast::{Bound, Definition, Expr, ExprKind, Instance, Module, PathStep, Span, Unit};
pub use context::{Declarations, declarations};
pub use error::{LexError, LowerError, OrderError, ParseError, SemanticError, sany_report};
pub use lexer::{Tok, Token, lex};
pub use lower::{lower, lower_warned};
pub use order::{standard_module, tlc_string_order};
pub use parser::{Limits, canonical, parse, parse_all, parse_all_with, parse_with};
