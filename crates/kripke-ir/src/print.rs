//! Prints expressions and definitions back as TLA+, for debugging, test
//! expectations and comparing front ends.
//!
//! The text is TLA+ that means the same as the tree, not the text it came
//! from: every compound operand of an operator is parenthesized, and an
//! `EXCEPT` path's record field prints as `["f"]` (SANY does not tell it
//! from `.f`).

use std::fmt::{self, Display, Formatter};

use crate::builtin::BuiltIn;
use crate::expr::{Arg, Bound, Expr, ExprKind, OpRef};
use crate::ids::DefId;
use crate::spec::Spec;

/// An expression to print, with the specification its names come from.
#[derive(Debug, Clone, Copy)]
pub struct Printed<'a> {
    spec: &'a Spec,
    expr: &'a Expr,
}

/// A definition to print: `Op(a, b) == body`.
#[derive(Debug, Clone, Copy)]
pub struct PrintedDef<'a> {
    spec: &'a Spec,
    def: DefId,
}

impl Spec {
    /// `expr` as TLA+.
    #[must_use]
    pub fn show<'a>(&'a self, expr: &'a Expr) -> Printed<'a> {
        Printed { spec: self, expr }
    }

    /// A definition as TLA+.
    #[must_use]
    pub fn show_def(&self, def: DefId) -> PrintedDef<'_> {
        PrintedDef { spec: self, def }
    }

    fn op_name(&self, op: OpRef) -> &str {
        match op {
            OpRef::BuiltIn(b) => b.sany_name(),
            OpRef::Def(d) => &self.def(d).name,
            OpRef::Decl(d) => &self.decl(d).name,
            OpRef::Param(p) => &self.param(p).name,
        }
    }
}

impl Display for Printed<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Printer { spec: self.spec, f }.expr(self.expr)
    }
}

impl Display for PrintedDef<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Printer { spec: self.spec, f }.def(self.def)
    }
}

/// The text of an infix built-in, if it is one.
fn infix(b: BuiltIn) -> Option<&'static str> {
    Some(match b {
        BuiltIn::In => "\\in",
        BuiltIn::NotIn => "\\notin",
        BuiltIn::SetMinus => "\\",
        BuiltIn::Cup => "\\union",
        BuiltIn::Cap => "\\intersect",
        BuiltIn::SubsetEq => "\\subseteq",
        BuiltIn::Implies => "=>",
        BuiltIn::Equiv => "<=>",
        BuiltIn::Eq => "=",
        BuiltIn::Neq => "/=",
        BuiltIn::And | BuiltIn::ConjList => "/\\",
        BuiltIn::Or | BuiltIn::DisjList => "\\/",
        BuiltIn::LeadsTo => "~>",
        BuiltIn::Cdot => "\\cdot",
        BuiltIn::PlusArrow => "-+->",
        BuiltIn::CartesianProd => "\\X",
        _ => return None,
    })
}

/// The text of a prefix built-in, if it is one.
fn prefix(b: BuiltIn) -> Option<&'static str> {
    Some(match b {
        BuiltIn::Not => "~",
        BuiltIn::Union => "UNION ",
        BuiltIn::Subset => "SUBSET ",
        BuiltIn::Domain => "DOMAIN ",
        BuiltIn::Enabled => "ENABLED ",
        BuiltIn::Unchanged => "UNCHANGED ",
        BuiltIn::Always => "[]",
        BuiltIn::Eventually => "<>",
        _ => return None,
    })
}

/// Whether an operator's name is a symbol (`+`, `\leq`, `..`), written
/// infix, prefix or postfix rather than as `Name(args)`.
fn symbolic(name: &str) -> bool {
    !name.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether an expression prints as one unit that needs no parentheses as
/// an operand.
fn atomic(spec: &Spec, expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Num(n) => *n >= 0,
        ExprKind::Str(_) | ExprKind::At { .. } | ExprKind::Decimal { .. } => true,
        ExprKind::Apply {
            op: OpRef::BuiltIn(b),
            args,
            ..
        } => match b {
            BuiltIn::Prime => args
                .first()
                .is_some_and(|a| matches!(a, Arg::Expr(e) if atomic(spec, e))),
            b => infix(*b).is_none() && prefix(*b).is_none() && !binds_loosely(*b),
        },
        ExprKind::Apply { op, args, .. } => args.is_empty() || !symbolic(spec.op_name(*op)),
        ExprKind::Let { .. } | ExprKind::Label { .. } | ExprKind::SubstIn { .. } => false,
    }
}

/// Built-ins written with a keyword whose body extends as far as it can.
fn binds_loosely(b: BuiltIn) -> bool {
    matches!(
        b,
        BuiltIn::BoundedChoose
            | BuiltIn::UnboundedChoose
            | BuiltIn::BoundedExists
            | BuiltIn::BoundedForall
            | BuiltIn::UnboundedExists
            | BuiltIn::UnboundedForall
            | BuiltIn::TemporalExists
            | BuiltIn::TemporalForall
            | BuiltIn::IfThenElse
            | BuiltIn::Case
    )
}

struct Printer<'s, 'f, 'w> {
    spec: &'s Spec,
    f: &'f mut Formatter<'w>,
}

impl Printer<'_, '_, '_> {
    fn def(&mut self, id: DefId) -> fmt::Result {
        let def = self.spec.def(id);
        write!(self.f, "{}", def.name)?;
        self.params(&def.params)?;
        write!(self.f, " == ")?;
        self.expr(&def.body)
    }

    fn params(&mut self, params: &[crate::ids::ParamId]) -> fmt::Result {
        if params.is_empty() {
            return Ok(());
        }
        let names: Vec<&str> = params
            .iter()
            .map(|&p| self.spec.param(p).name.as_str())
            .collect();
        write!(self.f, "({})", names.join(", "))
    }

    fn expr(&mut self, expr: &Expr) -> fmt::Result {
        match &expr.kind {
            ExprKind::Num(n) => write!(self.f, "{n}"),
            ExprKind::Decimal { mantissa, exponent } => write!(self.f, "{mantissa}e{exponent}"),
            ExprKind::Str(s) => write!(self.f, "{:?}", self.spec.string(*s)),
            ExprKind::At { .. } => write!(self.f, "@"),
            ExprKind::Label { name, params, body } => {
                write!(self.f, "{name}")?;
                self.params(params)?;
                write!(self.f, " :: ")?;
                self.expr(body)
            }
            ExprKind::Let { defs, body } => {
                write!(self.f, "LET ")?;
                for (i, &d) in defs.iter().enumerate() {
                    if i > 0 {
                        write!(self.f, " ")?;
                    }
                    self.def(d)?;
                }
                write!(self.f, " IN ")?;
                self.expr(body)
            }
            ExprKind::SubstIn { body, .. } => self.expr(body),
            ExprKind::Apply {
                op: OpRef::BuiltIn(b),
                args,
                bounds,
            } => self.builtin(*b, args, bounds),
            ExprKind::Apply { op, args, .. } => {
                let name = self.spec.op_name(*op);
                match args.as_slice() {
                    [] => write!(self.f, "{name}"),
                    [a, b] if symbolic(name) => {
                        self.operand(a)?;
                        write!(self.f, " {name} ")?;
                        self.operand(b)
                    }
                    [a] if name == "-." => {
                        write!(self.f, "-")?;
                        self.operand(a)
                    }
                    [a] if symbolic(name) => {
                        self.operand(a)?;
                        write!(self.f, "{name}")
                    }
                    _ => {
                        write!(self.f, "{name}(")?;
                        self.list(args, ", ")?;
                        write!(self.f, ")")
                    }
                }
            }
        }
    }

    fn arg(&mut self, arg: &Arg) -> fmt::Result {
        match arg {
            Arg::Expr(e) => self.expr(e),
            // A `LAMBDA`, which the front ends make a definition of that
            // name: written out, its parameters and its body.
            Arg::Op {
                op: OpRef::Def(d), ..
            } if self.spec.def(*d).name == "LAMBDA" => {
                let def = self.spec.def(*d);
                let names: Vec<&str> = def
                    .params
                    .iter()
                    .map(|&p| self.spec.param(p).name.as_str())
                    .collect();
                write!(self.f, "LAMBDA {} : (", names.join(", "))?;
                self.expr(&def.body)?;
                write!(self.f, ")")
            }
            Arg::Op { op, .. } => write!(self.f, "{}", self.spec.op_name(*op)),
        }
    }

    /// An operand of an operator: parenthesized unless atomic.
    fn operand(&mut self, arg: &Arg) -> fmt::Result {
        match arg {
            Arg::Expr(e) if !atomic(self.spec, e) => {
                write!(self.f, "(")?;
                self.expr(e)?;
                write!(self.f, ")")
            }
            arg => self.arg(arg),
        }
    }

    fn list(&mut self, args: &[Arg], sep: &str) -> fmt::Result {
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                write!(self.f, "{sep}")?;
            }
            self.arg(a)?;
        }
        Ok(())
    }

    fn bounds(&mut self, bounds: &[Bound]) -> fmt::Result {
        for (i, b) in bounds.iter().enumerate() {
            if i > 0 {
                write!(self.f, ", ")?;
            }
            let names: Vec<&str> = b
                .params
                .iter()
                .map(|&p| self.spec.param(p).name.as_str())
                .collect();
            if b.tuple {
                write!(self.f, "<<{}>>", names.join(", "))?;
            } else {
                write!(self.f, "{}", names.join(", "))?;
            }
            if let Some(domain) = &b.domain {
                write!(self.f, " \\in ")?;
                self.expr(domain)?;
            }
        }
        Ok(())
    }

    /// The two operands of a `$Pair`.
    fn pair<'a>(&self, arg: &'a Arg) -> Option<(&'a Arg, &'a Arg)> {
        match arg {
            Arg::Expr(e) => match e.as_apply() {
                Some((OpRef::BuiltIn(BuiltIn::Pair), [a, b], _)) => Some((a, b)),
                _ => None,
            },
            Arg::Op { .. } => None,
        }
    }

    fn field(&mut self, arg: &Arg) -> fmt::Result {
        match arg {
            Arg::Expr(Expr {
                kind: ExprKind::Str(s),
                ..
            }) => write!(self.f, "{}", self.spec.string(*s)),
            other => self.arg(other),
        }
    }

    fn builtin(&mut self, b: BuiltIn, args: &[Arg], bounds: &[Bound]) -> fmt::Result {
        if let Some(op) = infix(b) {
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    write!(self.f, " {op} ")?;
                }
                self.operand(a)?;
            }
            return Ok(());
        }
        if let (Some(op), [a]) = (prefix(b), args) {
            write!(self.f, "{op}")?;
            return self.operand(a);
        }
        match (b, args) {
            (BuiltIn::False, []) => write!(self.f, "FALSE"),
            (BuiltIn::True, []) => write!(self.f, "TRUE"),
            (BuiltIn::Boolean, []) => write!(self.f, "BOOLEAN"),
            (BuiltIn::String, []) => write!(self.f, "STRING"),
            (BuiltIn::Prime, [a]) => {
                self.operand(a)?;
                write!(self.f, "'")
            }
            (BuiltIn::WeakFair | BuiltIn::StrongFair, [sub, action]) => {
                write!(
                    self.f,
                    "{}_",
                    if b == BuiltIn::WeakFair { "WF" } else { "SF" }
                )?;
                self.operand(sub)?;
                write!(self.f, "(")?;
                self.arg(action)?;
                write!(self.f, ")")
            }
            (BuiltIn::SquareAct, [action, sub]) => {
                write!(self.f, "[")?;
                self.arg(action)?;
                write!(self.f, "]_")?;
                self.operand(sub)
            }
            (BuiltIn::AngleAct, [action, sub]) => {
                write!(self.f, "<<")?;
                self.arg(action)?;
                write!(self.f, ">>_")?;
                self.operand(sub)
            }
            (
                BuiltIn::BoundedExists
                | BuiltIn::UnboundedExists
                | BuiltIn::BoundedForall
                | BuiltIn::UnboundedForall
                | BuiltIn::TemporalExists
                | BuiltIn::TemporalForall
                | BuiltIn::BoundedChoose
                | BuiltIn::UnboundedChoose,
                [body],
            ) => {
                let keyword = match b {
                    BuiltIn::BoundedExists | BuiltIn::UnboundedExists => "\\E",
                    BuiltIn::BoundedForall | BuiltIn::UnboundedForall => "\\A",
                    BuiltIn::TemporalExists => "\\EE",
                    BuiltIn::TemporalForall => "\\AA",
                    _ => "CHOOSE",
                };
                write!(self.f, "{keyword} ")?;
                self.bounds(bounds)?;
                write!(self.f, " : ")?;
                self.arg(body)
            }
            (BuiltIn::SetOfAll, [element]) => {
                write!(self.f, "{{")?;
                self.arg(element)?;
                write!(self.f, " : ")?;
                self.bounds(bounds)?;
                write!(self.f, "}}")
            }
            (BuiltIn::SubsetOf, [predicate]) => {
                write!(self.f, "{{")?;
                self.bounds(bounds)?;
                write!(self.f, " : ")?;
                self.arg(predicate)?;
                write!(self.f, "}}")
            }
            (BuiltIn::SetEnumerate, _) => {
                write!(self.f, "{{")?;
                self.list(args, ", ")?;
                write!(self.f, "}}")
            }
            (BuiltIn::Tuple, _) => {
                write!(self.f, "<<")?;
                self.list(args, ", ")?;
                write!(self.f, ">>")
            }
            (BuiltIn::SetOfRcds | BuiltIn::RcdConstructor, _) => {
                let sep = if b == BuiltIn::SetOfRcds {
                    " : "
                } else {
                    " |-> "
                };
                write!(self.f, "[")?;
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        write!(self.f, ", ")?;
                    }
                    match self.pair(a) {
                        Some((name, value)) => {
                            self.field(name)?;
                            write!(self.f, "{sep}")?;
                            self.arg(value)?;
                        }
                        None => self.arg(a)?,
                    }
                }
                write!(self.f, "]")
            }
            (BuiltIn::RcdSelect, [record, name]) => {
                self.operand(record)?;
                write!(self.f, ".")?;
                self.field(name)
            }
            (BuiltIn::SetOfFcns, [from, to]) => {
                write!(self.f, "[")?;
                self.arg(from)?;
                write!(self.f, " -> ")?;
                self.arg(to)?;
                write!(self.f, "]")
            }
            (
                BuiltIn::FcnConstructor | BuiltIn::NonRecursiveFcnSpec | BuiltIn::RecursiveFcnSpec,
                [body],
            ) => {
                write!(self.f, "[")?;
                // A recursive function's own name comes first, unbound.
                let named: Vec<Bound> = bounds
                    .iter()
                    .filter(|b| b.domain.is_some())
                    .cloned()
                    .collect();
                self.bounds(&named)?;
                write!(self.f, " |-> ")?;
                self.arg(body)?;
                write!(self.f, "]")
            }
            (BuiltIn::FcnApply, [function, argument]) => {
                self.operand(function)?;
                write!(self.f, "[")?;
                self.arg(argument)?;
                write!(self.f, "]")
            }
            (BuiltIn::IfThenElse, [c, t, e]) => {
                write!(self.f, "IF ")?;
                self.arg(c)?;
                write!(self.f, " THEN ")?;
                self.arg(t)?;
                write!(self.f, " ELSE ")?;
                self.arg(e)
            }
            (BuiltIn::Except, [function, updates @ ..]) => {
                write!(self.f, "[")?;
                self.arg(function)?;
                write!(self.f, " EXCEPT ")?;
                for (i, u) in updates.iter().enumerate() {
                    if i > 0 {
                        write!(self.f, ", ")?;
                    }
                    write!(self.f, "!")?;
                    match self.pair(u) {
                        Some((Arg::Expr(path), value)) => {
                            if let Some((OpRef::BuiltIn(BuiltIn::Seq), steps, _)) = path.as_apply()
                            {
                                for step in steps {
                                    write!(self.f, "[")?;
                                    self.arg(step)?;
                                    write!(self.f, "]")?;
                                }
                            }
                            write!(self.f, " = ")?;
                            self.arg(value)?;
                        }
                        _ => self.arg(u)?,
                    }
                }
                write!(self.f, "]")
            }
            (BuiltIn::Case, _) => {
                write!(self.f, "CASE ")?;
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        write!(self.f, " [] ")?;
                    }
                    match self.pair(a) {
                        Some((
                            Arg::Expr(Expr {
                                kind: ExprKind::Str(s),
                                ..
                            }),
                            value,
                        )) if self.spec.string(*s) == "$Other" => {
                            write!(self.f, "OTHER -> ")?;
                            self.arg(value)?;
                        }
                        Some((guard, value)) => {
                            self.arg(guard)?;
                            write!(self.f, " -> ")?;
                            self.arg(value)?;
                        }
                        None => self.arg(a)?,
                    }
                }
                Ok(())
            }
            // `Init!1`: the subexpression it names, which is what it means.
            (BuiltIn::Nop, [_]) => {
                write!(self.f, "(")?;
                self.list(args, ", ")?;
                write!(self.f, ")")
            }
            _ => {
                write!(self.f, "{}(", b.sany_name())?;
                self.list(args, ", ")?;
                write!(self.f, ")")
            }
        }
    }
}
