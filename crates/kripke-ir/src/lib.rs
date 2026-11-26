//! The semantic tree kripke checks.
//!
//! A [`Spec`] is what SANY's semantic analysis produces: every name
//! resolved to its declaration, definition or parameter, every operator
//! application with its operands, levels computed, and each node's place
//! in the source. Two front ends produce it: `kripke-syntax`, kripke's own
//! parser, and `kripke-sany`, from SANY's XML export (DESIGN.md, "The
//! semantic tree is the front end's boundary"). Everything after the front
//! end reads only this crate, so the parser took the XML import's place
//! without touching evaluation or search, and the two front ends are
//! compared through [`Spec::show`].
//!
//! Definitions, declarations and parameters live in tables of the
//! [`Spec`], addressed by typed ids ([`DefId`], [`DeclId`], [`ParamId`],
//! [`ModuleId`]); expressions refer to them by id, so a recursive
//! definition is a tree, not a cycle.

#![forbid(unsafe_code)]

mod builtin;
mod expr;
mod ids;
mod loc;
mod print;
mod spec;

pub use builtin::BuiltIn;
pub use expr::{Arg, Bound, Expr, ExprKind, OpRef, Subst};
pub use ids::{DeclId, DefId, ModuleId, ParamId, StrId};
pub use loc::{Level, Loc};
pub use print::{Printed, PrintedDef};
pub use spec::{Assume, Decl, DeclKind, Instance, Module, OpDef, Param, STANDARD_MODULES, Spec};
