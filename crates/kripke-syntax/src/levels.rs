//! SANY's levels (constant, state, action, temporal) for a lowered
//! specification: each expression's and each definition's, as SANY's
//! `levelCheck` computes them (`tla2sany.semantic.OpApplNode`, MIT).
//!
//! An application's level is its operator's level, raised to that of
//! each operand the operator weighs and of each bound's set. A built-in's
//! level and weights are SANY's table (`BuiltInOperators`); a definition's
//! level is its body's, and it weighs a parameter when the body's level
//! depends on it, that is when the parameter is among the body's level
//! parameters. Formal parameters and bound variables are constants.
//! `SubstIn` raises its body's level to that of each substitute whose
//! target the body depends on.
//!
//! A definition's parameter may be no higher than every argument it is
//! part of allows (SANY's level constraints): an argument of a built-in
//! with a maximum level, or of a definition whose own parameter is
//! limited, when the argument's level depends on the parameter. A `LET`
//! definition's limits on the parameters around it hold for those.
//!
//! [`errors`] then gives SANY's level errors of built-in operators and of
//! definitions, which the lowering reports with its other semantic errors.

use std::collections::{BTreeMap, BTreeSet};

use kripke_ir::{Arg, BuiltIn, DeclKind, DefId, Expr, ExprKind, Level, OpRef, Spec};

/// What a level depends on: a parameter or a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Param(usize),
    Decl(usize),
}

type Params = BTreeSet<Key>;

/// A built-in's own level and whether it weighs operand `i`.
fn builtin(b: BuiltIn, i: usize) -> (Level, bool) {
    match b {
        BuiltIn::Prime | BuiltIn::Unchanged => (Level::Action, false),
        BuiltIn::Cdot | BuiltIn::SquareAct | BuiltIn::AngleAct => (Level::Action, false),
        BuiltIn::Enabled => (Level::State, false),
        BuiltIn::Always
        | BuiltIn::Eventually
        | BuiltIn::LeadsTo
        | BuiltIn::PlusArrow
        | BuiltIn::WeakFair
        | BuiltIn::StrongFair
        | BuiltIn::TemporalExists
        | BuiltIn::TemporalForall => (Level::Temporal, false),
        _ => {
            let _ = i;
            (Level::Constant, true)
        }
    }
}

#[derive(Debug, Clone)]
struct Info {
    level: Level,
    params: Params,
    weights: Vec<bool>,
    /// The most each parameter may be.
    max: Vec<Level>,
    /// Limits on parameters around it, for a `LET` definition.
    outer: BTreeMap<Key, Level>,
}

/// The most each definition's parameters may be, by [`DefId`].
pub(crate) type Maxima = Vec<Vec<Level>>;

struct Levels {
    infos: Vec<Option<Info>>,
    busy: Vec<bool>,
    /// The limits found so far on parameters, in the definition being
    /// read.
    limits: BTreeMap<Key, Level>,
    /// For each `EXCEPT` change being read, innermost last, the level of
    /// the changes before it, which its `@` stands for too.
    at: Vec<Level>,
}

/// Sets the level of every expression and definition of `spec`, and gives
/// the most each definition's parameters may be.
pub(crate) fn assign(spec: &mut Spec) -> Maxima {
    let mut l = Levels {
        infos: vec![None; spec.defs.len()],
        busy: vec![false; spec.defs.len()],
        limits: BTreeMap::new(),
        at: Vec::new(),
    };
    for i in 0..spec.defs.len() {
        l.def(spec, DefId::new(i));
    }
    for m in 0..spec.modules.len() {
        for a in 0..spec.modules[m].assumes.len() {
            let mut body = std::mem::replace(
                &mut spec.modules[m].assumes[a].body,
                Expr::bare(ExprKind::Num(0)),
            );
            l.expr(spec, &mut body);
            spec.modules[m].assumes[a].body = body;
        }
    }
    l.infos
        .into_iter()
        .map(|info| info.map(|i| i.max).unwrap_or_default())
        .collect()
}

impl Levels {
    /// A definition's level, level parameters and weights, its body's
    /// levels set the first time.
    fn def(&mut self, spec: &mut Spec, id: DefId) -> Info {
        let i = id.index();
        if let Some(info) = &self.infos[i] {
            return info.clone();
        }
        let arity = spec.defs[i].params.len();
        if self.busy[i] {
            // A recursive reference: constant, and weighing every
            // parameter, until the body is done.
            return Info {
                level: Level::Constant,
                params: Params::new(),
                weights: vec![true; arity],
                max: vec![Level::Temporal; arity],
                outer: BTreeMap::new(),
            };
        }
        self.busy[i] = true;
        let around = std::mem::take(&mut self.limits);
        let mut body = std::mem::replace(&mut spec.defs[i].body, Expr::bare(ExprKind::Num(0)));
        let (level, mut params) = self.expr(spec, &mut body);
        spec.defs[i].body = body;
        let mut outer = std::mem::replace(&mut self.limits, around);
        let own: Vec<Key> = spec.defs[i]
            .params
            .iter()
            .map(|p| Key::Param(p.index()))
            .collect();
        let weights = own.iter().map(|k| params.contains(k)).collect();
        let max = own
            .iter()
            .map(|k| outer.remove(k).unwrap_or(Level::Temporal))
            .collect();
        for k in &own {
            params.remove(k);
        }
        spec.defs[i].level = Some(level);
        let info = Info {
            level,
            params,
            weights,
            max,
            outer,
        };
        self.busy[i] = false;
        self.infos[i] = Some(info.clone());
        info
    }

    /// Limits `key`, a parameter, to `level`.
    fn limit(&mut self, key: Key, level: Level) {
        if let Key::Param(_) = key {
            let at = self.limits.entry(key).or_insert(Level::Temporal);
            *at = (*at).min(level);
        }
    }

    /// An operator's level, level parameters, and whether it weighs
    /// operand `i`.
    fn operator(&mut self, spec: &mut Spec, op: OpRef) -> (Level, Params, Option<Vec<bool>>) {
        match op {
            OpRef::BuiltIn(_) => (Level::Constant, Params::new(), None),
            OpRef::Def(id) => {
                let info = self.def(spec, id);
                for (&k, &l) in &info.outer {
                    self.limit(k, l);
                }
                (info.level, info.params, Some(info.weights))
            }
            OpRef::Decl(d) => {
                let level = match spec.decls[d.index()].kind {
                    DeclKind::Constant => Level::Constant,
                    DeclKind::Variable => Level::State,
                };
                (level, Params::from([Key::Decl(d.index())]), None)
            }
            OpRef::Param(p) => (Level::Constant, Params::from([Key::Param(p.index())]), None),
        }
    }

    fn arg(&mut self, spec: &mut Spec, a: &mut Arg) -> (Level, Params) {
        match a {
            Arg::Expr(e) => self.expr(spec, e),
            Arg::Op { op, .. } => {
                let (level, params, _) = self.operator(spec, *op);
                (level, params)
            }
        }
    }

    /// An expression's level and level parameters, its own and its
    /// subexpressions' levels set.
    fn expr(&mut self, spec: &mut Spec, e: &mut Expr) -> (Level, Params) {
        // `CASE`'s `OTHER` guard, a string written nowhere: SANY gives it
        // no level.
        if matches!(e.kind, ExprKind::Str(_)) && e.loc.is_none() {
            return (Level::Constant, Params::new());
        }
        let (level, params) = match &mut e.kind {
            ExprKind::Num(_) | ExprKind::Decimal { .. } | ExprKind::Str(_) => {
                (Level::Constant, Params::new())
            }
            ExprKind::Apply { op, args, bounds } => {
                let op = *op;
                let (mut level, mut params, weights) = self.operator(spec, op);
                let maxima = match op {
                    OpRef::BuiltIn(b) => max_levels(b).map(<[Level]>::to_vec),
                    OpRef::Def(id) => self.infos[id.index()].as_ref().map(|i| i.max.clone()),
                    _ => None,
                };
                // `[f EXCEPT ![1] = a, ![2] = @]`: the second `@` is of
                // `f` after the first change.
                let except = op == OpRef::BuiltIn(BuiltIn::Except);
                let mut before = Level::Constant;
                for (i, a) in args.iter_mut().enumerate() {
                    if except && i > 0 {
                        self.at.push(before);
                    }
                    let (l, p) = self.arg(spec, a);
                    if except && i > 0 {
                        self.at.pop();
                        before = before.max(l);
                    }
                    if let Some(limit) = maxima.as_deref().and_then(|m| limit_of(m, i)) {
                        for &k in &p {
                            self.limit(k, limit);
                        }
                    }
                    let weighs = match (op, &weights) {
                        (OpRef::BuiltIn(b), _) => {
                            let (own, w) = builtin(b, i);
                            level = level.max(own);
                            w
                        }
                        (_, Some(w)) => w.get(i).copied().unwrap_or(true),
                        (_, None) => true,
                    };
                    if weighs {
                        level = level.max(l);
                        params.extend(p);
                    }
                }
                if let OpRef::BuiltIn(b) = op {
                    level = level.max(builtin(b, usize::MAX).0);
                }
                let mut bound = Vec::new();
                for b in bounds.iter_mut() {
                    if let Some(d) = &mut b.domain {
                        let (l, p) = self.expr(spec, d);
                        level = level.max(l);
                        params.extend(p);
                    }
                    bound.extend(b.params.iter().map(|p| Key::Param(p.index())));
                }
                for k in bound {
                    params.remove(&k);
                }
                (level, params)
            }
            ExprKind::Let { defs, body } => {
                for &d in defs.iter() {
                    let info = self.def(spec, d);
                    for (&k, &l) in &info.outer {
                        self.limit(k, l);
                    }
                }
                self.expr(spec, body)
            }
            ExprKind::Label { body, .. } => self.expr(spec, body),
            ExprKind::At { base, path } => {
                let (a, mut p) = self.expr(spec, base);
                let (b, q) = self.expr(spec, path);
                p.extend(q);
                let before = self.at.last().copied().unwrap_or(Level::Constant);
                (a.max(b).max(before), p)
            }
            ExprKind::SubstIn { substs, body } => {
                let (mut level, inner) = self.expr(spec, body);
                let mut params = inner.clone();
                for s in substs.iter_mut() {
                    let (l, p) = self.arg(spec, &mut s.with);
                    let target = Key::Decl(s.target.index());
                    if inner.contains(&target) {
                        level = level.max(l);
                        params.remove(&target);
                        params.extend(p);
                    }
                }
                (level, params)
            }
        };
        e.level = Some(level);
        (level, params)
    }
}

/// The most `max`, a built-in's or a definition's limits, allows argument
/// `i`: one limit for every argument, or one each.
fn limit_of(max: &[Level], i: usize) -> Option<Level> {
    if max.len() == 1 {
        max.first().copied()
    } else {
        max.get(i).copied()
    }
}

/// The most a built-in allows each argument (SANY's `ArgMaxLevels`, read
/// from `BuiltInOperators.Properties` of SANY 2026.02.28, and as SANY
/// applies it): one level for
/// every argument of those of any number of arguments; `None` where it
/// allows any.
fn max_levels(b: BuiltIn) -> Option<&'static [Level]> {
    use Level::{Action as A, Constant as C, State as S};
    Some(match b {
        // `UNCHANGED`'s 1 is in SANY's table, but SANY accepts `UNCHANGED
        // x'` (probed).
        BuiltIn::Prime => &[S],
        BuiltIn::Enabled
        | BuiltIn::Subset
        | BuiltIn::Union
        | BuiltIn::Domain
        | BuiltIn::SubsetOf
        | BuiltIn::UnboundedChoose
        | BuiltIn::BoundedChoose
        | BuiltIn::CartesianProd
        | BuiltIn::Except
        | BuiltIn::Seq
        | BuiltIn::SetEnumerate
        | BuiltIn::SetOfAll
        | BuiltIn::SetOfFcns
        | BuiltIn::SetOfRcds
        | BuiltIn::Tuple => &[A],
        BuiltIn::Eq
        | BuiltIn::Neq
        | BuiltIn::In
        | BuiltIn::NotIn
        | BuiltIn::SubsetEq
        | BuiltIn::SetMinus
        | BuiltIn::Cap
        | BuiltIn::Cup
        | BuiltIn::FcnApply
        | BuiltIn::Cdot => &[A, A],
        BuiltIn::SquareAct | BuiltIn::AngleAct => &[A, S],
        BuiltIn::WeakFair | BuiltIn::StrongFair => &[S, A],
        BuiltIn::RcdSelect => &[A, C],
        _ => return None,
    })
}

/// SANY's level errors among the specification's definitions and
/// assumptions, in its words and places, each module's in order of place:
/// an argument above what its built-in operator allows (`x''`, `(x' = x) =
/// []P`), and a `/\`, `\/`, `=>` or `<=>`, or a conjunction or disjunction
/// list, with both a temporal formula and an action among its arguments
/// (`x' = x /\ []P`), and an action under `[]` or `<>` not written as
/// `[A]_v` or `<<A>>_v`; and an argument above what a definition's body
/// allows its parameter (`F(x')` with `F(a) == a'`), by `maxima`
/// ([`assign`]'s).
pub(crate) fn errors(spec: &Spec, maxima: &Maxima) -> Vec<crate::error::SemanticError> {
    let mut found = Vec::new();
    let mut walk = Walk {
        spec,
        maxima,
        found: &mut found,
    };
    for def in &spec.defs {
        walk.mixed_in(&def.body);
    }
    for module in &spec.modules {
        for assume in &module.assumes {
            walk.mixed_in(&assume.body);
        }
    }
    let module = |e: &crate::error::SemanticError| {
        e.at.as_ref()
            .and_then(|l| spec.modules.iter().position(|m| *m.name == *l.module))
    };
    found.sort_by_key(|e| {
        (
            module(e),
            e.at.as_ref().map(|l| (l.begin_line, l.begin_column)),
        )
    });
    found
}

/// The walk of [`errors`].
struct Walk<'a> {
    spec: &'a Spec,
    maxima: &'a Maxima,
    found: &'a mut Vec<crate::error::SemanticError>,
}

impl Walk<'_> {
    fn mixed_in(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Num(_) | ExprKind::Decimal { .. } | ExprKind::Str(_) => {}
            ExprKind::Apply { op, args, bounds } => {
                match op {
                    OpRef::BuiltIn(b) => builtin_levels(e, *b, args, self.found),
                    OpRef::Def(id) => self.def_levels(e, *id, args),
                    _ => {}
                }
                for a in args {
                    if let Arg::Expr(x) = a {
                        self.mixed_in(x);
                    }
                }
                for b in bounds {
                    if let Some(domain) = &b.domain {
                        self.mixed_in(domain);
                    }
                }
            }
            ExprKind::Let { body, .. } | ExprKind::Label { body, .. } => self.mixed_in(body),
            ExprKind::At { base, path } => {
                self.mixed_in(base);
                self.mixed_in(path);
            }
            ExprKind::SubstIn { substs, body } => {
                for s in substs {
                    if let Arg::Expr(x) = &s.with {
                        self.mixed_in(x);
                    }
                }
                self.mixed_in(body);
            }
        }
    }

    /// An argument of definition `id` above what its body allows the
    /// parameter, in SANY's words.
    fn def_levels(&mut self, e: &Expr, id: DefId, args: &[Arg]) {
        let Some(max) = self.maxima.get(id.index()) else {
            return;
        };
        for (i, a) in args.iter().enumerate() {
            if let (Arg::Expr(x), Some(&limit)) = (a, max.get(i))
                && x.level.is_some_and(|l| l > limit)
            {
                self.found.push(crate::error::SemanticError {
                    at: e.loc.clone(),
                    warning: false,
                    message: format!(
                        "Level error in applying operator {}:\nThe level of argument {} exceeds the maximum level allowed by the operator.",
                        self.spec.def(id).name,
                        i + 1
                    ),
                });
            }
        }
    }
}

/// SANY's level checks of one application of a built-in operator `b`.
fn builtin_levels(
    e: &Expr,
    b: BuiltIn,
    args: &[Arg],
    found: &mut Vec<crate::error::SemanticError>,
) {
    above_max(e, b, args, found);
    action_form(e, b, args, found);
    mixed_connective(e, b, args, found);
}

/// An argument above the level its operator allows (`x''`).
fn above_max(e: &Expr, b: BuiltIn, args: &[Arg], found: &mut Vec<crate::error::SemanticError>) {
    if let Some(max) = max_levels(b) {
        for (i, a) in args.iter().enumerate() {
            let limit = if max.len() == 1 {
                max.first()
            } else {
                max.get(i)
            };
            if let (Arg::Expr(x), Some(&limit)) = (a, limit)
                && x.level.is_some_and(|l| l > limit)
            {
                found.push(crate::error::SemanticError {
                    at: e.loc.clone(),
                    warning: false,
                    message: format!(
                        "Level error in applying operator {}:\nThe level of argument {} exceeds the maximum level allowed by the operator.",
                        b.sany_name(),
                        i + 1
                    ),
                });
            }
        }
    }
}

/// An action under `[]` or `<>` only as `[A]_v` or `<<A>>_v`, as written
/// (through a `LET`, not a definition's name).
fn action_form(e: &Expr, b: BuiltIn, args: &[Arg], found: &mut Vec<crate::error::SemanticError>) {
    if matches!(b, BuiltIn::Always | BuiltIn::Eventually)
        && let [Arg::Expr(x)] = args
        && x.level == Some(Level::Action)
    {
        let (form, message) = if b == BuiltIn::Always {
            (
                BuiltIn::SquareAct,
                "[] followed by action not of form [A]_v.",
            )
        } else {
            (
                BuiltIn::AngleAct,
                "<> followed by action not of form <<A>>_v.",
            )
        };
        let mut inner = x;
        while let ExprKind::Let { body, .. } | ExprKind::Label { body, .. } = &inner.kind {
            inner = body;
        }
        if !matches!(inner.kind, ExprKind::Apply { op: OpRef::BuiltIn(f), .. } if f == form) {
            found.push(crate::error::SemanticError {
                at: e.loc.clone(),
                message: message.to_owned(),
                warning: false,
            });
        }
    }
}

/// A temporal formula and an action under one connective (`x' = x /\ []P`).
fn mixed_connective(
    e: &Expr,
    b: BuiltIn,
    args: &[Arg],
    found: &mut Vec<crate::error::SemanticError>,
) {
    let name = match b {
        BuiltIn::And => Some("\\land"),
        BuiltIn::Or => Some("\\lor"),
        BuiltIn::Implies => Some("=>"),
        BuiltIn::Equiv => Some("\\equiv"),
        BuiltIn::ConjList => Some("Conjunction list"),
        BuiltIn::DisjList => Some("Disjunction list"),
        _ => None,
    };
    let has = |level: Level| {
        args.iter()
            .any(|a| matches!(a, Arg::Expr(x) if x.level == Some(level)))
    };
    if let Some(name) = name
        && has(Level::Temporal)
        && has(Level::Action)
    {
        found.push(crate::error::SemanticError {
            at: e.loc.clone(),
            message: format!("{name} has both temporal formula and action as arguments."),
            warning: false,
        });
    }
}
