//! Expressions.

use crate::builtin::BuiltIn;
use crate::ids::{DeclId, DefId, ParamId, StrId};
use crate::loc::{Level, Loc};

/// What an operator application applies, or what an operator argument
/// names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpRef {
    /// A built-in operator.
    BuiltIn(BuiltIn),
    /// A definition (of a module, or of a `LET`).
    Def(DefId),
    /// A `CONSTANT` or `VARIABLE`.
    Decl(DeclId),
    /// A formal parameter or bound variable.
    Param(ParamId),
}

/// An operand of an application: an expression, or an operator passed to
/// a higher-order operator (`SelectSeq(s, Test)`).
#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    /// An expression.
    Expr(Expr),
    /// An operator.
    Op {
        /// The operator.
        op: OpRef,
        /// Where it is written.
        loc: Option<Loc>,
    },
}

/// The bound variables of a quantifier, set constructor, function or
/// `CHOOSE`: `x, y \in S`, `<<x, y>> \in S`, or (unbounded) `x`.
#[derive(Debug, Clone, PartialEq)]
pub struct Bound {
    /// The variables.
    pub params: Vec<ParamId>,
    /// Whether they are written as a tuple `<<x, y>> \in S`.
    pub tuple: bool,
    /// The set they range over; `None` for an unbounded symbol.
    pub domain: Option<Expr>,
}

/// One substitution of an instance: `c <- e`.
#[derive(Debug, Clone, PartialEq)]
pub struct Subst {
    /// The instantiated module's constant or variable.
    pub target: DeclId,
    /// What replaces it.
    pub with: Arg,
}

/// The kinds of expression.
#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// An integer literal.
    Num(i64),
    /// A decimal literal `mantissa * 10^exponent`; TLC cannot evaluate
    /// reals, and neither does kripke.
    Decimal {
        /// The mantissa, as SANY writes it.
        mantissa: String,
        /// The exponent, as SANY writes it.
        exponent: String,
    },
    /// A string literal; its text is [`crate::Spec::string`].
    Str(StrId),
    /// An operator applied to operands, with bound variables for the
    /// built-ins that bind them.
    Apply {
        /// The operator.
        op: OpRef,
        /// Its operands, in order.
        args: Vec<Arg>,
        /// Its bound variables, for quantifiers, `CHOOSE`, set
        /// constructors and functions; empty otherwise.
        bounds: Vec<Bound>,
    },
    /// `LET defs IN body`.
    Let {
        /// The definitions, in order.
        defs: Vec<DefId>,
        /// The body.
        body: Box<Expr>,
    },
    /// `name(params) :: body`; a label changes no value.
    Label {
        /// The label.
        name: String,
        /// Its parameters.
        params: Vec<ParamId>,
        /// The labelled expression.
        body: Box<Expr>,
    },
    /// `@` in an `EXCEPT` update: `base` at `path`.
    At {
        /// The function being updated.
        base: Box<Expr>,
        /// The update's path (a `$Seq`).
        path: Box<Expr>,
    },
    /// An expression of an instantiated module under its substitutions.
    SubstIn {
        /// The substitutions.
        substs: Vec<Subst>,
        /// The expression.
        body: Box<Expr>,
    },
}

/// An expression with its level and location.
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    /// What it is.
    pub kind: ExprKind,
    /// Its level, when the front end gives one.
    pub level: Option<Level>,
    /// Where it is written, when the front end gives it.
    pub loc: Option<Loc>,
}

impl Expr {
    /// An expression without level or location.
    #[must_use]
    pub fn bare(kind: ExprKind) -> Self {
        Self {
            kind,
            level: None,
            loc: None,
        }
    }

    /// The operator and operands, if this is an application.
    #[must_use]
    pub fn as_apply(&self) -> Option<(OpRef, &[Arg], &[Bound])> {
        match &self.kind {
            ExprKind::Apply { op, args, bounds } => Some((*op, args, bounds)),
            _ => None,
        }
    }
}
