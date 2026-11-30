//! Temporal formulas, for liveness (DESIGN.md, "Liveness").
//!
//! A property or the specification's fairness is expanded into a
//! [`Live`] tree: predicates of a state or of a step at the leaves, each
//! with the environment it was written in, and `~`, `/\`, `\/`, `[]` and
//! `<>` above them. Definitions are expanded, quantifiers over constant
//! sets become conjunctions and disjunctions, and the other operators are
//! written in those: `P ~> Q` is `[](~P \/ <>Q)`; `WF_v(A)` is
//! `[]<>(~ENABLED <<A>>_v \/ <<A>>_v)`; `SF_v(A)` is
//! `<>[]~ENABLED <<A>>_v \/ []<><<A>>_v`, as TLC's `Liveness` writes them;
//! `IF c THEN F ELSE G` is `(c /\ F) \/ (~c /\ G)`.

use kripke_ir::{Arg, BuiltIn, Expr, ExprKind, Level, OpRef};
use kripke_value::{Bump, Value};

use crate::error::{EvalError, Fail};
use crate::eval::{Binding, Ctx, Env, Frames, Link, Vars, arg_expr};
use crate::model::Model;

/// A predicate of a state, or of a step, with the environment it was
/// written in.
#[derive(Debug, Clone)]
pub struct Pred<'a> {
    kind: PredKind<'a>,
    links: Vec<Link<'a, 'static>>,
    top: u32,
    /// Of a step (it reads the next state), not of a state.
    pub action: bool,
    /// As TLA+.
    pub text: String,
    /// Where TLC names it from: the `[]` around it (`[][A]_v`), when
    /// there is one.
    named_at: Option<String>,
}

impl Pred<'_> {
    /// Where it is written, as TLC names a part of a property.
    #[must_use]
    pub fn location(&self) -> Option<String> {
        match self.kind {
            PredKind::Expr(e) => self
                .named_at
                .clone()
                .or_else(|| e.loc.as_ref().map(ToString::to_string)),
            PredKind::Angle { .. } | PredKind::Enabled { .. } => None,
        }
    }

    /// Whether evaluating it may read a count of the search through
    /// `TLCGet` ([`Model::reads_counts`]).
    #[must_use]
    pub fn reads_counts(&self, model: &Model) -> bool {
        match self.kind {
            PredKind::Expr(e) => model.reads_counts(e),
            PredKind::Angle { action, vars } | PredKind::Enabled { action, vars } => {
                model.reads_counts(action) || model.reads_counts(vars)
            }
        }
    }

    /// Whether it is `[A]_v`, which under `[]` is a property of each step.
    #[must_use]
    pub fn is_square(&self) -> bool {
        matches!(
            self.kind,
            PredKind::Expr(e) if matches!(e.as_apply(), Some((OpRef::BuiltIn(BuiltIn::SquareAct), _, _)))
        )
    }
}

/// A predicate of the behavior's next-state action ([`Model::of_next`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OfNext {
    /// `<<Next>>_v`.
    Angle,
    /// `ENABLED <<Next>>_v`.
    Enabled,
}

#[derive(Debug, Clone, Copy)]
enum PredKind<'a> {
    /// An expression of state or action level.
    Expr(&'a Expr),
    /// `<<A>>_v`: `A`, and `v` changes.
    Angle { action: &'a Expr, vars: &'a Expr },
    /// `ENABLED <<A>>_v`.
    Enabled { action: &'a Expr, vars: &'a Expr },
}

/// A temporal formula over predicates.
#[derive(Debug, Clone)]
pub enum Live<'a> {
    /// A predicate: of the first state, or under `[]` and `<>` of each.
    Pred(Pred<'a>),
    /// `~F`.
    Not(Box<Live<'a>>),
    /// `F /\ G /\ ...`.
    And(Vec<Live<'a>>),
    /// `F \/ G \/ ...`.
    Or(Vec<Live<'a>>),
    /// `[]F`.
    Always(Box<Live<'a>>),
    /// `<>F`.
    Eventually(Box<Live<'a>>),
}

impl Live<'_> {
    /// `TRUE` (a conjunction of none) or `FALSE` (a disjunction of none).
    fn truth(b: bool) -> Self {
        if b {
            Self::And(Vec::new())
        } else {
            Self::Or(Vec::new())
        }
    }

    /// Whether this is `TRUE` or `FALSE`.
    fn as_truth(&self) -> Option<bool> {
        match self {
            Self::And(parts) if parts.is_empty() => Some(true),
            Self::Or(parts) if parts.is_empty() => Some(false),
            _ => None,
        }
    }

    /// The conjunction of `parts`, `TRUE` and `FALSE` among them folded.
    fn all(parts: Vec<Self>) -> Self {
        Self::fold(parts, true)
    }

    /// The disjunction of `parts`, `TRUE` and `FALSE` among them folded.
    fn any(parts: Vec<Self>) -> Self {
        Self::fold(parts, false)
    }

    /// `parts` joined by `/\` (`unit` `TRUE`) or `\/` (`unit` `FALSE`).
    fn fold(parts: Vec<Self>, unit: bool) -> Self {
        let mut kept = Vec::with_capacity(parts.len());
        for p in parts {
            match p.as_truth() {
                Some(b) if b == unit => {}
                Some(_) => return Self::truth(!unit),
                None => kept.push(p),
            }
        }
        if kept.len() == 1 {
            kept.pop().unwrap_or_else(|| Self::truth(unit))
        } else if unit {
            Self::And(kept)
        } else {
            Self::Or(kept)
        }
    }

    /// `~x`, a truth value folded.
    fn not(x: Self) -> Self {
        match x.as_truth() {
            Some(b) => Self::truth(!b),
            None => Self::Not(Box::new(x)),
        }
    }
}

impl Model {
    /// `e`, a property or fairness, as a [`Live`] formula.
    ///
    /// # Errors
    ///
    /// The errors of evaluating a quantifier's domain, and
    /// [`EvalError::Unsupported`] for a temporal operator kripke does not
    /// check (`\EE`, `\AA`, a temporal formula as an operator's argument).
    pub fn temporal<'a>(&'a self, e: &'a Expr) -> Result<Live<'a>, EvalError> {
        let arena = Bump::new();
        let frames = Frames::new(&arena);
        self.live(e, Env::new(&frames, 0)).map_err(|e| *e)
    }

    fn pred<'a>(&self, kind: PredKind<'a>, action: bool, env: Env<'_, 'a, '_>) -> Live<'a> {
        let text = match kind {
            PredKind::Expr(e) => self.spec.show(e).to_string(),
            PredKind::Angle { action, vars } => {
                format!("<<{}>>_{}", self.spec.show(action), self.spec.show(vars))
            }
            PredKind::Enabled { action, vars } => format!(
                "ENABLED <<{}>>_{}",
                self.spec.show(action),
                self.spec.show(vars)
            ),
        };
        Live::Pred(Pred {
            kind,
            links: self.kept_links(env),
            top: env.top,
            action,
            text,
            named_at: None,
        })
    }

    /// The highest level of what `e` reads through `env`'s bindings: a
    /// parameter bound to an expression passed by name has that
    /// expression's level, in its own environment, one bound to an
    /// operator the operator's definition's, and a `LET` definition bound
    /// in `env` its body's. A depth past which it does not look counts as
    /// temporal, for `e` to be taken apart rather than evaluated now.
    fn bound_level(&self, e: &Expr, env: Env<'_, '_, '_>, depth: u32) -> Level {
        if depth > 64 {
            return Level::Temporal;
        }
        let of = |x: &Expr| self.bound_level(x, env, depth + 1);
        let args = |args: &[Arg]| {
            args.iter()
                .map(|a| match a {
                    Arg::Expr(x) => of(x),
                    Arg::Op { op, .. } => self.op_level(*op, env),
                })
                .max()
                .unwrap_or(Level::Constant)
        };
        let mut level = e.level.unwrap_or(Level::Temporal);
        match &e.kind {
            ExprKind::Num(_) | ExprKind::Decimal { .. } | ExprKind::Str(_) => {}
            ExprKind::Apply {
                op,
                args: a,
                bounds,
            } => {
                level = level.max(args(a)).max(self.op_level(*op, env));
                if let OpRef::Param(p) = op
                    && let Some(Binding::Thunk(body, captured)) = env.lookup_binding(*p)
                {
                    let inner = body.level.unwrap_or(Level::Temporal);
                    level =
                        level
                            .max(inner)
                            .max(self.bound_level(body, env.at(captured), depth + 1));
                }
                if let OpRef::Def(d) = op
                    && let Some(Binding::Thunk(body, captured)) = env.lookup_let(*d)
                {
                    level = level.max(self.bound_level(body, env.at(captured), depth + 1));
                }
                for b in bounds {
                    if let Some(domain) = &b.domain {
                        level = level.max(of(domain));
                    }
                }
            }
            ExprKind::Let { defs, body } => {
                for &d in defs {
                    level = level.max(of(&self.spec.def(d).body));
                }
                level = level.max(of(body));
            }
            ExprKind::Label { body, .. } => level = level.max(of(body)),
            ExprKind::At { base, path } => level = level.max(of(base)).max(of(path)),
            ExprKind::SubstIn { substs, body } => {
                for s in substs {
                    if let Arg::Expr(x) = &s.with {
                        level = level.max(of(x));
                    }
                }
                level = level.max(of(body));
            }
        }
        level
    }

    /// The level of an operator passed as an argument, through `env`: a
    /// definition's level, constant for the others.
    fn op_level(&self, op: OpRef, env: Env<'_, '_, '_>) -> Level {
        let def = match op {
            OpRef::Param(p) => match env.lookup_binding(p) {
                Some(Binding::Op(OpRef::Def(d))) => Some(d),
                _ => None,
            },
            _ => None,
        };
        def.and_then(|d| self.spec.def(d).body.level)
            .unwrap_or(Level::Constant)
    }

    #[allow(clippy::too_many_lines)]
    fn live<'a>(&'a self, e: &'a Expr, env: Env<'_, 'a, '_>) -> Result<Live<'a>, Fail> {
        let loc = e.loc.as_ref();
        // A constant operand (`oi # oj` in `\A oi, oj \in S : oi # oj =>
        // WF_v(A(oi, oj))`) is evaluated as the formula is expanded, as
        // TLC evaluates it, so it multiplies no cases.
        // Its level as TLC's `getLevelBound` takes it, through what its
        // parameters stand for: `a >= 0` in `A(a) == [](a >= 0)` applied to
        // a variable is a state predicate.
        if e.level == Some(Level::Constant) {
            match self.bound_level(e, env, 0) {
                Level::Constant => {
                    return Ok(Live::truth(self.eval_bool(e, env, Ctx::CONSTANT)?));
                }
                Level::Temporal => {}
                level => return Ok(self.pred(PredKind::Expr(e), level == Level::Action, env)),
            }
        }
        if e.level != Some(Level::Temporal) {
            return Ok(self.pred(PredKind::Expr(e), e.level == Some(Level::Action), env));
        }
        let each = |args: &'a [Arg]| -> Result<Vec<Live<'a>>, Fail> {
            args.iter().map(|a| self.live(arg_expr(a)?, env)).collect()
        };
        let one = |args: &'a [Arg], i: usize| -> Result<Live<'a>, Fail> {
            let a = args
                .get(i)
                .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
            self.live(arg_expr(a)?, env)
        };
        match &e.kind {
            ExprKind::Label { body, .. } => self.live(body, env),
            ExprKind::Let { defs, body } => self.live(body, self.bind_lets(defs, env)),
            ExprKind::SubstIn { substs, body } => self.live(body, Self::substitute(substs, env)),
            ExprKind::Apply { op, args, bounds } => match op {
                OpRef::BuiltIn(b) => Ok(match b {
                    BuiltIn::And | BuiltIn::ConjList => Live::all(each(args)?),
                    BuiltIn::Or | BuiltIn::DisjList => Live::any(each(args)?),
                    BuiltIn::Not => Live::not(one(args, 0)?),
                    BuiltIn::Implies => Live::any(vec![Live::not(one(args, 0)?), one(args, 1)?]),
                    BuiltIn::Equiv => {
                        let (p, q) = (one(args, 0)?, one(args, 1)?);
                        Live::any(vec![
                            Live::all(vec![p.clone(), q.clone()]),
                            Live::all(vec![Live::not(p), Live::not(q)]),
                        ])
                    }
                    // Its condition is of the first state.
                    BuiltIn::IfThenElse => {
                        let c = one(args, 0)?;
                        Live::any(vec![
                            Live::all(vec![c.clone(), one(args, 1)?]),
                            Live::all(vec![Live::not(c), one(args, 2)?]),
                        ])
                    }
                    BuiltIn::Always => Live::Always(Box::new(match one(args, 0)? {
                        Live::Pred(mut p) => {
                            p.named_at = loc.map(ToString::to_string);
                            Live::Pred(p)
                        }
                        other => other,
                    })),
                    BuiltIn::Eventually => Live::Eventually(Box::new(one(args, 0)?)),
                    BuiltIn::LeadsTo => Live::Always(Box::new(Live::Or(vec![
                        Live::Not(Box::new(one(args, 0)?)),
                        Live::Eventually(Box::new(one(args, 1)?)),
                    ]))),
                    BuiltIn::WeakFair | BuiltIn::StrongFair => {
                        let (Some(Arg::Expr(vars)), Some(Arg::Expr(action))) =
                            (args.first(), args.get(1))
                        else {
                            return Err(EvalError::eval("internal: malformed fairness", loc));
                        };
                        let enabled = self.pred(PredKind::Enabled { action, vars }, false, env);
                        let angle = self.pred(PredKind::Angle { action, vars }, true, env);
                        let not_enabled = Live::Not(Box::new(enabled));
                        if *b == BuiltIn::WeakFair {
                            Live::Always(Box::new(Live::Eventually(Box::new(Live::Or(vec![
                                not_enabled,
                                angle,
                            ])))))
                        } else {
                            Live::Or(vec![
                                Live::Eventually(Box::new(Live::Always(Box::new(not_enabled)))),
                                Live::Always(Box::new(Live::Eventually(Box::new(angle)))),
                            ])
                        }
                    }
                    BuiltIn::BoundedForall | BuiltIn::BoundedExists => {
                        let body = arg_expr(
                            args.first()
                                .ok_or_else(|| EvalError::eval("internal: missing body", loc))?,
                        )?;
                        let parts = self
                            .bindings(bounds, env, Ctx::CONSTANT)?
                            .into_iter()
                            .map(|inner| self.live(body, inner))
                            .collect::<Result<Vec<_>, _>>()?;
                        if *b == BuiltIn::BoundedForall {
                            Live::all(parts)
                        } else {
                            Live::any(parts)
                        }
                    }
                    other => {
                        return Err(EvalError::unsupported(
                            format!("{} in a temporal formula", other.sany_name()),
                            loc,
                        ));
                    }
                }),
                OpRef::Def(d) if self.plain_def(*d) => {
                    let def = self.spec.def(*d);
                    let inner = self.bind_args(&def.params, args, env, Ctx::CONSTANT, loc)?;
                    self.live(&def.body, inner)
                }
                OpRef::Param(p) => match env.lookup_binding(*p) {
                    Some(Binding::Thunk(body, captured)) => self.live(body, env.at(captured)),
                    _ => Err(EvalError::unsupported(
                        "a temporal formula passed as an argument",
                        loc,
                    )),
                },
                _ => Err(EvalError::unsupported("this temporal formula", loc)),
            },
            _ => Err(EvalError::unsupported("this temporal formula", loc)),
        }
    }

    /// Whether `p` is `<<Next>>_v` or `ENABLED <<Next>>_v` of `next`, the
    /// behavior's next-state action, written where nothing is bound
    /// (`WF_vars(Next)` in the specification). A step the search found is
    /// a step of `Next`, so on it `<<Next>>_v` is whether `v` changes, and
    /// `ENABLED <<Next>>_v` is whether one of the state's successors
    /// changes `v`: [`Model::pred_changes`] instead of evaluating `Next`
    /// again.
    #[must_use]
    pub fn of_next(&self, p: &Pred<'_>, next: &Expr) -> Option<OfNext> {
        let (action, of) = match p.kind {
            PredKind::Angle { action, .. } => (action, OfNext::Angle),
            PredKind::Enabled { action, .. } => (action, OfNext::Enabled),
            PredKind::Expr(_) => return None,
        };
        let def = |e: &Expr| match &e.kind {
            ExprKind::Apply {
                op: OpRef::Def(d),
                args,
                bounds,
            } if args.is_empty() && bounds.is_empty() => Some(*d),
            _ => None,
        };
        let same = std::ptr::eq(action, next) || def(action).is_some_and(|d| def(next) == Some(d));
        (same && p.links.is_empty()).then_some(of)
    }

    /// Whether the `v` of `p`, `<<A>>_v` or `ENABLED <<A>>_v`, differs
    /// between `s` and `t`; for another predicate, whether it holds of
    /// the step.
    ///
    /// # Errors
    ///
    /// The errors of evaluating `v`.
    pub fn pred_changes<'a, 'v>(
        &'a self,
        p: &'a Pred<'a>,
        s: &[Value<'v>],
        t: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<bool, EvalError>
    where
        'a: 'v,
    {
        let (PredKind::Angle { vars, .. } | PredKind::Enabled { vars, .. }) = p.kind else {
            return self.pred_holds(p, s, Some(t), arena);
        };
        let frames = Frames::new(arena);
        frames.reset(&p.links);
        let env = Env::new(&frames, p.top);
        let ctx = Ctx {
            cur: Vars::Full(s),
            next: Vars::Full(t),
            primed: false,
        };
        self.changes(vars, env, ctx).map_err(|e| *e)
    }

    /// Whether `p` holds of state `s`, or, for an action predicate, of the
    /// step from `s` to `t`; what evaluating it makes is made in `arena`.
    ///
    /// # Errors
    ///
    /// The errors of evaluation, including an action predicate without
    /// `t`.
    pub fn pred_holds<'a, 'v>(
        &'a self,
        p: &'a Pred<'a>,
        s: &[Value<'v>],
        t: Option<&[Value<'v>]>,
        arena: &'v Bump,
    ) -> Result<bool, EvalError>
    where
        'a: 'v,
    {
        let frames = Frames::new(arena);
        frames.reset(&p.links);
        let env = Env::new(&frames, p.top);
        let ctx = Ctx {
            cur: Vars::Full(s),
            next: t.map_or(Vars::Absent, Vars::Full),
            primed: false,
        };
        let held = match p.kind {
            PredKind::Expr(e) => self.eval_bool(e, env, ctx),
            PredKind::Angle { action, vars } => self
                .eval_bool(action, env, ctx)
                .and_then(|holds| Ok(holds && self.changes(vars, env, ctx)?)),
            PredKind::Enabled { action, vars } => self.enabled_changing(action, vars, env, s),
        };
        held.map_err(|e| *e)
    }
}

#[cfg(test)]
#[path = "temporal_tests.rs"]
mod temporal_tests;
