//! Enumerating initial states and successors, as TLC does.
//!
//! The initial predicate and the next-state action are walked as TLC's
//! `getInitStates` and `getNextStates` walk them: conjuncts left to right,
//! each disjunct, each element of an `\E` or `x' \in S` in TLC's order, an
//! `IF` or `CASE` by its guards, and definitions of the right level
//! expanded in place. `x' = e` (`x = e` in the initial predicate) gives
//! the variable a value if it has none, and is a test if it has one;
//! `UNCHANGED e` gives each variable of `e` its current value. Any other
//! conjunct is a guard, evaluated to a boolean. A state is complete when
//! every variable has a value.

use kripke_ir::{Arg, BuiltIn, Expr, ExprKind, OpRef};
use kripke_value::{Value, elements, tlc_eq};

use crate::error::EvalError;
use crate::eval::{Binding, Ctx, Env, Vars, lookup_binding};
use crate::model::{Model, State};

/// Which variables an assignment gives values to.
#[derive(Debug, Clone, Copy)]
enum Mode<'s> {
    /// The initial predicate: unprimed variables.
    Init,
    /// The next-state action from this state: primed variables.
    Next(&'s [Value]),
}

/// The values given so far, one per variable.
type Partial = Vec<Option<Value>>;

/// Called with each complete assignment.
type Cont<'k> = dyn FnMut(&mut Partial) -> Result<(), EvalError> + 'k;

impl Model {
    fn ctx<'s>(mode: Mode<'s>, part: &'s Partial) -> Ctx<'s> {
        match mode {
            Mode::Init => Ctx {
                cur: Vars::Partial(part),
                next: Vars::Absent,
                primed: false,
            },
            Mode::Next(cur) => Ctx {
                cur: Vars::Full(cur),
                next: Vars::Partial(part),
                primed: false,
            },
        }
    }

    /// Calls `found` with each initial state of the predicate whose
    /// conjuncts are `init`, in TLC's order.
    ///
    /// # Errors
    ///
    /// The errors of evaluation, those `found` returns, and
    /// [`EvalError::NotSpecified`] when a branch leaves a variable without
    /// a value.
    pub fn init_states(
        &self,
        init: &[&Expr],
        found: &mut dyn FnMut(State) -> Result<(), EvalError>,
    ) -> Result<(), EvalError> {
        let mut part: Partial = vec![None; self.variables.len()];
        let mut done =
            |p: &mut Partial| -> Result<(), EvalError> { found(self.complete(p, "Initial")?) };
        let items: Vec<(&Expr, Env<'_>)> = init.iter().map(|&e| (e, None)).collect();
        self.conj(&items, Mode::Init, &mut part, &mut done)
    }

    /// Calls `found` with each successor of `state` under `next`, in TLC's
    /// order (a successor reached twice is passed twice).
    ///
    /// # Errors
    ///
    /// The errors of evaluation, those `found` returns, and
    /// [`EvalError::NotSpecified`] when a branch leaves a primed variable
    /// without a value.
    pub fn next_states(
        &self,
        next: &Expr,
        state: &[Value],
        found: &mut dyn FnMut(State) -> Result<(), EvalError>,
    ) -> Result<(), EvalError> {
        self.walk_next(next, &None, state, found)
    }

    /// Successors of `state` under `e` walked in `env`.
    pub(crate) fn walk_next<'a>(
        &'a self,
        e: &'a Expr,
        env: &Env<'a>,
        state: &[Value],
        found: &mut dyn FnMut(State) -> Result<(), EvalError>,
    ) -> Result<(), EvalError> {
        let mut part: Partial = vec![None; self.variables.len()];
        self.walk_next_in(e, env, state, &mut part, found)
    }

    /// As [`Model::walk_next`], in `part`, which has no values and is left
    /// with none: the walk takes back every value it gives, error or not.
    pub(crate) fn walk_next_in<'a>(
        &'a self,
        e: &'a Expr,
        env: &Env<'a>,
        state: &[Value],
        part: &mut Partial,
        found: &mut dyn FnMut(State) -> Result<(), EvalError>,
    ) -> Result<(), EvalError> {
        let mut done =
            |p: &mut Partial| -> Result<(), EvalError> { found(self.complete(p, "Successor")?) };
        self.action(e, env, Mode::Next(state), part, &mut done)
    }

    /// Whether a state predicate (an invariant, a constraint) holds.
    ///
    /// # Errors
    ///
    /// The errors of evaluation, including a predicate that is not a
    /// boolean.
    pub fn holds(&self, predicate: &Expr, state: &[Value]) -> Result<bool, EvalError> {
        let ctx = Ctx {
            cur: Vars::Full(state),
            next: Vars::Absent,
            primed: false,
        };
        self.eval_bool(predicate, &None, ctx)
    }

    /// Whether an action predicate (`[A]_v` of a property, an action
    /// constraint) holds of the step from `state` to `next`.
    ///
    /// # Errors
    ///
    /// The errors of evaluation.
    pub fn holds_on_step(
        &self,
        action: &Expr,
        state: &[Value],
        next: &[Value],
    ) -> Result<bool, EvalError> {
        let ctx = Ctx {
            cur: Vars::Full(state),
            next: Vars::Full(next),
            primed: false,
        };
        self.eval_bool(action, &None, ctx)
    }

    /// The value of a constant expression.
    ///
    /// # Errors
    ///
    /// The errors of evaluation, including a variable in the expression.
    pub fn constant(&self, e: &Expr) -> Result<Value, EvalError> {
        self.eval(e, &None, Ctx::CONSTANT)
    }

    fn complete(&self, part: &Partial, which: &'static str) -> Result<State, EvalError> {
        let mut values = Vec::with_capacity(part.len());
        for (slot, v) in part.iter().enumerate() {
            match v {
                Some(v) => values.push(v.clone()),
                None => {
                    return Err(EvalError::NotSpecified {
                        which,
                        variable: self.spec.decl(self.variables[slot]).name.clone(),
                    });
                }
            }
        }
        Ok(values.into())
    }

    fn conj<'a>(
        &'a self,
        items: &[(&'a Expr, Env<'a>)],
        mode: Mode<'_>,
        part: &mut Partial,
        k: &mut Cont<'_>,
    ) -> Result<(), EvalError> {
        match items.split_first() {
            None => k(part),
            Some(((first, env), rest)) => {
                self.action(first, env, mode, part, &mut |p| self.conj(rest, mode, p, k))
            }
        }
    }

    /// The conjunction of `args`, all in `env`, without collecting them.
    fn conj_args<'a>(
        &'a self,
        args: &'a [Arg],
        env: &Env<'a>,
        mode: Mode<'_>,
        part: &mut Partial,
        k: &mut Cont<'_>,
    ) -> Result<(), EvalError> {
        match args.split_first() {
            None => k(part),
            Some((Arg::Expr(first), rest)) => self.action(first, env, mode, part, &mut |p| {
                self.conj_args(rest, env, mode, p, k)
            }),
            Some((Arg::Op { loc, .. }, _)) => Err(EvalError::unsupported(
                "an operator as a conjunct",
                loc.as_ref(),
            )),
        }
    }

    /// The variable an assignment's left side names: `x` in the initial
    /// predicate, `x'` in the next-state action.
    fn target(&self, lhs: &Arg, mode: Mode<'_>) -> Option<usize> {
        let Arg::Expr(lhs) = lhs else { return None };
        let var = match mode {
            Mode::Init => lhs,
            Mode::Next(_) => match lhs.as_apply()? {
                (OpRef::BuiltIn(BuiltIn::Prime), [Arg::Expr(inner)], _) => inner,
                _ => return None,
            },
        };
        match var.as_apply()? {
            (OpRef::Decl(d), [], _) => self.slots[d.index()],
            _ => None,
        }
    }

    /// Whether to walk a definition's body in place rather than evaluate
    /// it: TLC walks every user definition except those it has computed
    /// as constants, whatever their level, so a guard's disjuncts and
    /// `\E`s branch as an action's do.
    fn expands(&self, d: kripke_ir::DefId, args: &[Arg]) -> bool {
        self.plain_def(d) && !(args.is_empty() && self.precomputed[d.index()])
    }

    #[allow(clippy::too_many_lines)]
    fn action<'a>(
        &'a self,
        e: &'a Expr,
        env: &Env<'a>,
        mode: Mode<'_>,
        part: &mut Partial,
        k: &mut Cont<'_>,
    ) -> Result<(), EvalError> {
        let loc = e.loc.as_ref();
        match &e.kind {
            ExprKind::Label { body, .. } => return self.action(body, env, mode, part, k),
            ExprKind::Let { defs, body } => {
                return self.action(body, &self.bind_lets(defs, env), mode, part, k);
            }
            ExprKind::Apply { op, args, bounds } => match (op, args.as_slice()) {
                (OpRef::BuiltIn(BuiltIn::And | BuiltIn::ConjList), _) => {
                    return self.conj_args(args, env, mode, part, k);
                }
                (OpRef::BuiltIn(BuiltIn::Or | BuiltIn::DisjList), _) => {
                    for a in args {
                        if let Arg::Expr(a) = a {
                            self.action(a, env, mode, part, k)?;
                        }
                    }
                    return Ok(());
                }
                (OpRef::BuiltIn(BuiltIn::BoundedExists), [Arg::Expr(body)]) => {
                    // Collected first: the domains read `part`, which the
                    // bodies then give values to.
                    let envs = self.bindings(bounds, env, Self::ctx(mode, part))?;
                    for inner in envs {
                        self.action(body, &inner, mode, part, k)?;
                    }
                    return Ok(());
                }
                (OpRef::BuiltIn(BuiltIn::BoundedForall), [Arg::Expr(body)]) => {
                    let envs = self.bindings(bounds, env, Self::ctx(mode, part))?;
                    let items: Vec<(&Expr, Env<'a>)> =
                        envs.into_iter().map(|inner| (body, inner)).collect();
                    return self.conj(&items, mode, part, k);
                }
                (OpRef::BuiltIn(BuiltIn::Implies), [Arg::Expr(p), Arg::Expr(q)]) => {
                    if self.eval_bool(p, env, Self::ctx(mode, part))? {
                        return self.action(q, env, mode, part, k);
                    }
                    return k(part);
                }
                (OpRef::BuiltIn(BuiltIn::AngleAct), [Arg::Expr(a), Arg::Expr(vars)]) => {
                    if let Mode::Next(cur) = mode {
                        let mut changed = |p: &mut Partial| -> Result<(), EvalError> {
                            let ctx = Ctx {
                                cur: Vars::Full(cur),
                                next: Vars::Partial(p),
                                primed: false,
                            };
                            let now = self.eval(vars, env, ctx)?;
                            let then = self.eval(
                                vars,
                                env,
                                Ctx {
                                    primed: true,
                                    ..ctx
                                },
                            )?;
                            if tlc_eq(&now, &then).map_err(|e| EvalError::value(&e, loc))? {
                                Ok(())
                            } else {
                                k(p)
                            }
                        };
                        return self.action(a, env, mode, part, &mut changed);
                    }
                }
                (
                    OpRef::BuiltIn(BuiltIn::IfThenElse),
                    [Arg::Expr(c), Arg::Expr(t), Arg::Expr(f)],
                ) => {
                    let branch = if self.eval_bool(c, env, Self::ctx(mode, part))? {
                        t
                    } else {
                        f
                    };
                    return self.action(branch, env, mode, part, k);
                }
                (OpRef::BuiltIn(BuiltIn::Case), _) => {
                    return self.case(args, env, mode, part, k, loc);
                }
                (OpRef::BuiltIn(BuiltIn::Eq), [lhs, Arg::Expr(rhs)]) => {
                    if let Some(slot) = self.target(lhs, mode)
                        && part[slot].is_none()
                    {
                        let v = self.eval(rhs, env, Self::ctx(mode, part))?;
                        return self.assign(slot, v, part, k);
                    }
                }
                (OpRef::BuiltIn(BuiltIn::In), [lhs, Arg::Expr(set)]) => {
                    if let Some(slot) = self.target(lhs, mode)
                        && part[slot].is_none()
                    {
                        let set = self.eval(set, env, Self::ctx(mode, part))?;
                        let items = elements(&set)
                            .map_err(|err| EvalError::value(&err, loc))?
                            .into_owned();
                        for v in items {
                            self.assign(slot, v, part, k)?;
                        }
                        return Ok(());
                    }
                }
                (OpRef::BuiltIn(BuiltIn::Unchanged), [Arg::Expr(vars)]) => {
                    if let Mode::Next(cur) = mode {
                        let mut slots = Vec::new();
                        self.unchanged_slots(vars, env, &mut slots)?;
                        return self.unchanged(&slots, cur, part, k);
                    }
                }
                (OpRef::BuiltIn(BuiltIn::SquareAct), [Arg::Expr(a), Arg::Expr(vars)]) => {
                    if let Mode::Next(cur) = mode {
                        self.action(a, env, mode, part, k)?;
                        let mut slots = Vec::new();
                        self.unchanged_slots(vars, env, &mut slots)?;
                        return self.unchanged(&slots, cur, part, k);
                    }
                }
                (OpRef::Def(d), _) if self.expands(*d, args) => {
                    let def = self.spec.def(*d);
                    let inner =
                        self.bind_args(&def.params, args, env, Self::ctx(mode, part), loc)?;
                    return self.action(&def.body, &inner, mode, part, k);
                }
                (OpRef::Param(p), []) => {
                    if let Some(Binding::Thunk(body, captured, _)) = lookup_binding(env, *p) {
                        let captured = captured.clone();
                        return self.action(body, &captured, mode, part, k);
                    }
                }
                _ => {}
            },
            _ => {}
        }
        if self.eval_bool(e, env, Self::ctx(mode, part))? {
            k(part)
        } else {
            Ok(())
        }
    }

    fn case<'a>(
        &'a self,
        args: &'a [Arg],
        env: &Env<'a>,
        mode: Mode<'_>,
        part: &mut Partial,
        k: &mut Cont<'_>,
        loc: Option<&kripke_ir::Loc>,
    ) -> Result<(), EvalError> {
        let mut other = None;
        for a in args {
            let Arg::Expr(pair) = a else { continue };
            let Some((OpRef::BuiltIn(BuiltIn::Pair), [Arg::Expr(guard), Arg::Expr(body)], _)) =
                pair.as_apply()
            else {
                return Err(EvalError::eval("internal: expected a $Pair", loc));
            };
            if matches!(&guard.kind, ExprKind::Str(s) if self.spec.string(*s) == "$Other") {
                other = Some(body);
                continue;
            }
            if self.eval_bool(guard, env, Self::ctx(mode, part))? {
                return self.action(body, env, mode, part, k);
            }
        }
        match other {
            Some(body) => self.action(body, env, mode, part, k),
            None => Err(EvalError::eval(
                "CASE: no arm's guard is true and there is no OTHER",
                loc,
            )),
        }
    }

    fn assign(
        &self,
        slot: usize,
        v: Value,
        part: &mut Partial,
        k: &mut Cont<'_>,
    ) -> Result<(), EvalError> {
        part[slot] = Some(v);
        let result = k(part);
        part[slot] = None;
        result
    }

    /// The variables of `UNCHANGED e`: a variable, a tuple of them, or a
    /// definition of either.
    fn unchanged_slots<'a>(
        &'a self,
        e: &'a Expr,
        env: &Env<'a>,
        out: &mut Vec<usize>,
    ) -> Result<(), EvalError> {
        match e.as_apply() {
            Some((OpRef::Decl(d), [], _)) if self.slots[d.index()].is_some() => {
                out.extend(self.slots[d.index()]);
                Ok(())
            }
            Some((OpRef::BuiltIn(BuiltIn::Tuple), items, _)) => {
                for item in items {
                    let Arg::Expr(item) = item else {
                        return Err(EvalError::unsupported(
                            "an operator in UNCHANGED",
                            e.loc.as_ref(),
                        ));
                    };
                    self.unchanged_slots(item, env, out)?;
                }
                Ok(())
            }
            Some((OpRef::Def(d), [], _)) if self.plain_def(d) => {
                self.unchanged_slots(&self.spec.def(d).body, env, out)
            }
            Some((OpRef::Param(p), [], _)) => match lookup_binding(env, p) {
                Some(Binding::Thunk(body, captured, _)) => {
                    let captured = captured.clone();
                    self.unchanged_slots(body, &captured, out)
                }
                _ => Err(EvalError::unsupported(
                    "UNCHANGED of a parameter",
                    e.loc.as_ref(),
                )),
            },
            _ => Err(EvalError::unsupported(
                "UNCHANGED of an expression that is not a variable or a tuple of variables",
                e.loc.as_ref(),
            )),
        }
    }

    /// Gives each of `slots` its current value, or checks it has it.
    fn unchanged(
        &self,
        slots: &[usize],
        cur: &[Value],
        part: &mut Partial,
        k: &mut Cont<'_>,
    ) -> Result<(), EvalError> {
        let mut assigned = Vec::new();
        let mut holds = true;
        for &slot in slots {
            match &part[slot] {
                None => {
                    part[slot] = Some(cur[slot].clone());
                    assigned.push(slot);
                }
                Some(v) => {
                    if !tlc_eq(v, &cur[slot]).map_err(|e| EvalError::value(&e, None))? {
                        holds = false;
                        break;
                    }
                }
            }
        }
        let result = if holds { k(part) } else { Ok(()) };
        for slot in assigned {
            part[slot] = None;
        }
        result
    }
}
