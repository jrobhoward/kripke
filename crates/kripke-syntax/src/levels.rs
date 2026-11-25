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

use std::collections::BTreeSet;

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
}

struct Levels {
    infos: Vec<Option<Info>>,
    busy: Vec<bool>,
    /// For each `EXCEPT` change being read, innermost last, the level of
    /// the changes before it, which its `@` stands for too.
    at: Vec<Level>,
}

/// Sets the level of every expression and definition of `spec`.
pub(crate) fn assign(spec: &mut Spec) {
    let mut l = Levels {
        infos: vec![None; spec.defs.len()],
        busy: vec![false; spec.defs.len()],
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
            };
        }
        self.busy[i] = true;
        let mut body = std::mem::replace(&mut spec.defs[i].body, Expr::bare(ExprKind::Num(0)));
        let (level, mut params) = self.expr(spec, &mut body);
        spec.defs[i].body = body;
        let own: Vec<Key> = spec.defs[i]
            .params
            .iter()
            .map(|p| Key::Param(p.index()))
            .collect();
        let weights = own.iter().map(|k| params.contains(k)).collect();
        for k in &own {
            params.remove(k);
        }
        spec.defs[i].level = Some(level);
        let info = Info {
            level,
            params,
            weights,
        };
        self.busy[i] = false;
        self.infos[i] = Some(info.clone());
        info
    }

    /// An operator's level, level parameters, and whether it weighs
    /// operand `i`.
    fn operator(&mut self, spec: &mut Spec, op: OpRef) -> (Level, Params, Option<Vec<bool>>) {
        match op {
            OpRef::BuiltIn(_) => (Level::Constant, Params::new(), None),
            OpRef::Def(id) => {
                let info = self.def(spec, id);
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
                    self.def(spec, d);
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
