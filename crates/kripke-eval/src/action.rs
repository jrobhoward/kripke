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

use std::cell::RefCell;
use std::ops::ControlFlow;

use bumpalo::collections::Vec as BumpVec;
use kripke_ir::{Arg, Bound, BuiltIn, Expr, ExprKind, Level, OpRef, ParamId};
use kripke_value::{
    Bump, Value, contains, elements, elements_in_tlc_order, for_each_combination, tlc_eq,
};

use crate::error::{EvalError, Fail, Raised};
use crate::eval::{Binding, Ctx, Depth, Env, Frames, Vars};
use crate::model::Model;
use crate::split::Action;

/// An action's `\E x \in SUBSET S` of more elements than this is walked a
/// subset at a time ([`Model::exists_subset`]).
const SUBSETS_WALKED: usize = 6;

/// Which variables an assignment gives values to.
#[derive(Debug, Clone, Copy)]
enum Mode<'s, 'v> {
    /// The initial predicate: unprimed variables.
    Init,
    /// The next-state action from this state: primed variables.
    Next(&'s [Value<'v>]),
}

/// The values given so far, one per variable, in the arena.
type Partial<'v> = BumpVec<'v, Option<Value<'v>>>;

/// Called with each complete assignment.
type Cont<'k, 'v> = dyn FnMut(&mut Partial<'v>) -> Result<(), Fail> + 'k;

/// Called with each state found, made in the arena given.
pub type Found<'f, 'v> = dyn FnMut(&'v [Value<'v>]) -> Result<(), EvalError> + 'f;

impl Model {
    fn ctx<'s, 'v>(mode: Mode<'s, 'v>, part: &'s Partial<'v>) -> Ctx<'s, 'v> {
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
    /// conjuncts are `init`, in TLC's order, made in `arena`.
    ///
    /// # Errors
    ///
    /// The errors of evaluation, those `found` returns, and
    /// [`EvalError::NotSpecified`] when a branch leaves a variable without
    /// a value.
    pub fn init_states<'a, 'v>(
        &'a self,
        init: &[&'a Expr],
        arena: &'v Bump,
        found: &mut Found<'_, 'v>,
    ) -> Result<(), EvalError>
    where
        'a: 'v,
    {
        let mut part = Partial::from_iter_in(self.variables.iter().map(|_| None), arena);
        let mut done =
            |p: &mut Partial<'v>| -> Result<(), Fail> { Ok(found(self.complete(p, "Initial")?)?) };
        let frames = Frames::new(arena);
        let env = Env::new(&frames, 0);
        let items: Vec<(&Expr, Env<'_, '_, 'v>)> = init.iter().map(|&e| (e, env)).collect();
        self.conj(&items, Mode::Init, &mut part, &mut done)
            .map_err(|e| *e)
    }

    /// Calls `found` with each successor of `state` under `next`, in TLC's
    /// order (a successor reached twice is passed twice), made in `arena`.
    ///
    /// # Errors
    ///
    /// The errors of evaluation, those `found` returns, and
    /// [`EvalError::NotSpecified`] when a branch leaves a primed variable
    /// without a value.
    pub fn next_states<'a, 'v>(
        &'a self,
        next: &'a Expr,
        state: &[Value<'v>],
        arena: &'v Bump,
        found: &mut Found<'_, 'v>,
    ) -> Result<(), EvalError>
    where
        'a: 'v,
    {
        let frames = Frames::new(arena);
        let mut part = Partial::from_iter_in(self.variables.iter().map(|_| None), arena);
        self.walk_next_in(next, Env::new(&frames, 0), state, &mut part, found)
            .map_err(|e| *e)
    }

    /// Calls `found` with each successor of `state` under one action.
    ///
    /// # Errors
    ///
    /// As [`Model::next_states`].
    pub fn action_states<'a, 'v>(
        &'a self,
        action: &'a Action<'a>,
        state: &[Value<'v>],
        arena: &'v Bump,
        found: &mut Found<'_, 'v>,
    ) -> Result<(), EvalError>
    where
        'a: 'v,
    {
        self.all_action_states(std::slice::from_ref(action), state, arena, found)
    }

    /// Calls `found` with each successor of `state` under each of
    /// `actions` in turn, in TLC's order, made in `arena`; one buffer for
    /// the variables' values and one for the frames serve them all. Each
    /// action's walk starts from the frames it was split in, each thunk
    /// without a value.
    ///
    /// # Errors
    ///
    /// As [`Model::next_states`]; the first error stops the walk.
    pub fn all_action_states<'a, 'v>(
        &'a self,
        actions: &'a [Action<'a>],
        state: &[Value<'v>],
        arena: &'v Bump,
        found: &mut Found<'_, 'v>,
    ) -> Result<(), EvalError>
    where
        'a: 'v,
    {
        let frames = Frames::new(arena);
        let mut part = Partial::from_iter_in(self.variables.iter().map(|_| None), arena);
        for action in actions {
            frames.reset(&action.links);
            let env = Env::new(&frames, action.top);
            self.walk_next_in(action.expr, env, state, &mut part, found)
                .map_err(|e| *e)?;
        }
        Ok(())
    }

    /// Calls `found` with each successor of `state` under `e` walked in
    /// `env`, in `part`, which has no values and is left with none: the
    /// walk takes back every value it gives, error or not.
    pub(crate) fn walk_next_in<'a, 'v>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        state: &[Value<'v>],
        part: &mut Partial<'v>,
        found: &mut Found<'_, 'v>,
    ) -> Result<(), Fail> {
        let mut done = |p: &mut Partial<'v>| -> Result<(), Fail> {
            Ok(found(self.complete(p, "Successor")?)?)
        };
        self.action(e, env, Mode::Next(state), part, &mut done)
    }

    /// Whether a state predicate (an invariant, a constraint) holds; what
    /// evaluating it makes is made in `arena`.
    ///
    /// # Errors
    ///
    /// The errors of evaluation, including a predicate that is not a
    /// boolean.
    pub fn holds<'a, 'v>(
        &'a self,
        predicate: &'a Expr,
        state: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<bool, EvalError>
    where
        'a: 'v,
    {
        let ctx = Ctx {
            cur: Vars::Full(state),
            next: Vars::Absent,
            primed: false,
        };
        let frames = Frames::new(arena);
        self.eval_bool(predicate, Env::new(&frames, 0), ctx)
            .map_err(|e| *e)
    }

    /// Whether an action predicate (`[A]_v` of a property, an action
    /// constraint) holds of the step from `state` to `next`.
    ///
    /// # Errors
    ///
    /// The errors of evaluation.
    pub fn holds_on_step<'a, 'v>(
        &'a self,
        action: &'a Expr,
        state: &[Value<'v>],
        next: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<bool, EvalError>
    where
        'a: 'v,
    {
        let ctx = Ctx {
            cur: Vars::Full(state),
            next: Vars::Full(next),
            primed: false,
        };
        let frames = Frames::new(arena);
        self.eval_bool(action, Env::new(&frames, 0), ctx)
            .map_err(|e| *e)
    }

    /// `ENABLED e` in state `cur`: whether `e` has a successor from it,
    /// walked as the next-state action is, with a next state of its own
    /// (TLC's `enabled`); primed variables `e` leaves without a value do
    /// not matter. The walk stops at the first successor.
    pub(crate) fn enabled<'a, 'v>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        cur: &[Value<'v>],
    ) -> Result<bool, Fail> {
        let mut part = self.enabled_partial(env.arena());
        let before = crate::tlc::set_enabled(true);
        let argument = crate::tlc::set_argument(false);
        let mark = env.mark();
        let entered = crate::tlc::set_enabled_mark(mark);
        let walked = self.action(e, env, Mode::Next(cur), &mut part, &mut |_| {
            Err(EvalError::found())
        });
        crate::tlc::set_enabled_mark(entered);
        crate::tlc::set_argument(argument);
        crate::tlc::set_enabled(before);
        env.end(mark);
        match walked {
            Ok(()) => Ok(false),
            Err(e) if EvalError::is_found(&e) => Ok(true),
            Err(e) => Err(e),
        }
    }

    /// A next state given in part for an `ENABLED` walk: the state's
    /// variables, then a slot for each substituted instance variable.
    fn enabled_partial<'v>(&self, arena: &'v Bump) -> Partial<'v> {
        let n = self.variables.len() + self.ghosts.iter().flatten().count();
        Partial::from_iter_in((0..n).map(|_| None), arena)
    }

    /// `ENABLED <<e>>_vars` in state `cur`: whether `e` has a successor
    /// from it in which `vars` changes. A variable of `vars` that `e`
    /// leaves without a value may change, so its successor counts.
    pub(crate) fn enabled_changing<'a, 'v>(
        &'a self,
        e: &'a Expr,
        vars: &'a Expr,
        env: Env<'_, 'a, 'v>,
        cur: &[Value<'v>],
    ) -> Result<bool, Fail> {
        let mut part = self.enabled_partial(env.arena());
        let before = crate::tlc::set_enabled(true);
        let argument = crate::tlc::set_argument(false);
        let mark = env.mark();
        let entered = crate::tlc::set_enabled_mark(mark);
        let walked = self.action(e, env, Mode::Next(cur), &mut part, &mut |p| {
            let ctx = Ctx {
                cur: Vars::Full(cur),
                next: Vars::Partial(p),
                primed: false,
            };
            match self.changes(vars, env, ctx) {
                Ok(false) => Ok(()),
                Ok(true) => Err(EvalError::found()),
                // A variable of `v` the action leaves without a value: TLC's
                // error (`TLC_STATE_NOT_COMPLETELY_SPECIFIED_LIVE`), where
                // TLA+ would let it change.
                Err(e) => match *e {
                    EvalError::Unassigned { variable, loc, .. } => Err(EvalError::raised(
                        format!(
                            "The action formula A appearing in a WF_v(A) or SF_v(A) operator does \
                             not specify the primed value of the variable {variable} occurring in \
                             the state formula v."
                        ),
                        loc.as_ref(),
                        Raised::Evaluator,
                    )),
                    other => Err(Box::new(other)),
                },
            }
        });
        crate::tlc::set_enabled_mark(entered);
        crate::tlc::set_argument(argument);
        crate::tlc::set_enabled(before);
        env.end(mark);
        match walked {
            Ok(()) => Ok(false),
            Err(e) if EvalError::is_found(&e) => Ok(true),
            Err(e) => Err(e),
        }
    }

    /// Whether `vars` differs between the context's state and the next.
    pub(crate) fn changes<'a, 'v>(
        &'a self,
        vars: &'a Expr,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<bool, Fail> {
        let now = self.eval(vars, env, ctx)?;
        let then = self.eval(
            vars,
            env,
            Ctx {
                primed: true,
                ..ctx
            },
        )?;
        Ok(!tlc_eq(&now, &then, env.arena())
            .map_err(|e| EvalError::value(&e, vars.loc.as_ref()))?)
    }

    /// The value of `e` in `state`, primed variables reading `next` when
    /// given (a counterexample's `ALIAS`), made in `arena`.
    ///
    /// # Errors
    ///
    /// The errors of evaluation, including a primed variable without
    /// `next`.
    pub fn value_of<'a, 'v>(
        &'a self,
        e: &'a Expr,
        state: &[Value<'v>],
        next: Option<&[Value<'v>]>,
        arena: &'v Bump,
    ) -> Result<Value<'v>, EvalError>
    where
        'a: 'v,
    {
        let ctx = Ctx {
            cur: Vars::Full(state),
            next: next.map_or(Vars::Absent, Vars::Full),
            primed: false,
        };
        let frames = Frames::new(arena);
        self.eval(e, Env::new(&frames, 0), ctx).map_err(|e| *e)
    }

    /// The value of a constant expression, made in `arena`.
    ///
    /// # Errors
    ///
    /// The errors of evaluation, including a variable in the expression.
    pub fn constant<'a, 'v>(&'a self, e: &'a Expr, arena: &'v Bump) -> Result<Value<'v>, EvalError>
    where
        'a: 'v,
    {
        let frames = Frames::new(arena);
        self.eval(e, Env::new(&frames, 0), Ctx::CONSTANT)
            .map_err(|e| *e)
    }

    fn complete<'v>(
        &self,
        part: &Partial<'v>,
        which: &'static str,
    ) -> Result<&'v [Value<'v>], Fail> {
        if part.iter().any(Option::is_none) {
            let state = self
                .variables
                .iter()
                .zip(part.iter())
                .map(|(&v, value)| {
                    (
                        self.spec.decl(v).name.clone(),
                        value.as_ref().map(|value| self.show_value(value)),
                    )
                })
                .collect();
            return Err(Box::new(EvalError::NotSpecified {
                which,
                state,
                action: None,
            }));
        }
        Ok(part
            .bump()
            .alloc_slice_fill_iter(part.iter().map(|v| v.unwrap_or(Value::FALSE))))
    }

    fn conj<'a, 'v>(
        &'a self,
        items: &[(&'a Expr, Env<'_, 'a, 'v>)],
        mode: Mode<'_, 'v>,
        part: &mut Partial<'v>,
        k: &mut Cont<'_, 'v>,
    ) -> Result<(), Fail> {
        match items.split_first() {
            None => k(part),
            Some(((first, env), rest)) => self.action(first, *env, mode, part, &mut |p| {
                self.conj(rest, mode, p, k)
            }),
        }
    }

    /// The conjunction of `args`, all in `env`, without collecting them.
    fn conj_args<'a, 'v>(
        &'a self,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        mode: Mode<'_, 'v>,
        part: &mut Partial<'v>,
        k: &mut Cont<'_, 'v>,
    ) -> Result<(), Fail> {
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
    /// predicate, `x'` in the next-state action; an instantiated module's
    /// variable names what its substitution names.
    fn target<'a>(
        &'a self,
        lhs: &'a Arg,
        mode: Mode<'_, '_>,
        env: Env<'_, 'a, '_>,
    ) -> Option<usize> {
        let Arg::Expr(lhs) = lhs else { return None };
        self.target_expr(lhs, mode, env)
    }

    /// As [`Model::target`], of an expression: a parameter passed `x'` by
    /// name stands for it (`newHash = h` in a definition applied to
    /// `lastHash'`), as TLC's `getPrimedVar` looks through its context.
    fn target_expr<'a>(
        &'a self,
        lhs: &'a Expr,
        mode: Mode<'_, '_>,
        env: Env<'_, 'a, '_>,
    ) -> Option<usize> {
        if let Some((OpRef::Param(p), [], _)) = lhs.as_apply()
            && let Some(Binding::Thunk(e, captured)) = env.lookup_binding(p)
        {
            return self.target_expr(e, mode, env.at(captured));
        }
        // A definition that is a variable, primed or not (`a == x'`, then
        // `a = x + 1`), as TLC's `getPrimedVar` follows it.
        if let Some(body) = self.named_body(lhs) {
            return self.target_expr(body, mode, env);
        }
        // An instance's definition that is its variable (`I!F` for `F ==
        // x'` under `x <- a`): through the substitutions, the frames they
        // need taken off again.
        if let ExprKind::SubstIn { substs, body } = &lhs.kind {
            let mark = env.mark();
            let found = self.target_expr(body, mode, Self::substitute(substs, env));
            env.end(mark);
            return found;
        }
        // `LET y == a' IN y`: its body, whose definitions are found by
        // their ids.
        if let ExprKind::Let { body, .. } = &lhs.kind {
            return self.target_expr(body, mode, env);
        }
        let var = match mode {
            Mode::Init => lhs,
            Mode::Next(_) => match lhs.as_apply()? {
                (OpRef::BuiltIn(BuiltIn::Prime), [Arg::Expr(inner)], _) => inner,
                _ => return None,
            },
        };
        self.variable_slot(var, env)
    }

    /// The body and bound of the function definition `f` names, when its
    /// values are actions (`N[n \in S] == x' = n`), over one variable.
    fn action_function<'a>(&'a self, f: &'a Expr) -> Option<(&'a Expr, &'a Bound)> {
        let (OpRef::Def(d), [], _) = f.as_apply()? else {
            return None;
        };
        if !self.plain_def(d) {
            return None;
        }
        let def = self.spec.def(d);
        match def.body.as_apply()? {
            (
                OpRef::BuiltIn(BuiltIn::NonRecursiveFcnSpec | BuiltIn::RecursiveFcnSpec),
                [Arg::Expr(body)],
                [bound],
            ) if bound.params.len() == 1 && !bound.tuple && body.level == Some(Level::Action) => {
                Some((body, bound))
            }
            _ => None,
        }
    }

    /// The body of the definition `e` names, when `e` is a user's
    /// definition without parameters that the configuration does not
    /// replace and no `RECURSIVE` statement names.
    fn named_body<'a>(&'a self, e: &'a Expr) -> Option<&'a Expr> {
        match e.as_apply()? {
            (OpRef::Def(d), [], _) if self.plain_def(d) => {
                let def = self.spec.def(d);
                (def.params.is_empty() && !def.recursive).then_some(&def.body)
            }
            _ => None,
        }
    }

    /// The state variable `var` is, following substitutions: a variable of
    /// the root module, or an instantiated module's variable substituted
    /// by one.
    fn variable_slot<'a>(&'a self, var: &'a Expr, env: Env<'_, 'a, '_>) -> Option<usize> {
        // A definition that is a variable (`c == x`, then `c' = TRUE`).
        if let Some(body) = self.named_body(var) {
            return self.variable_slot(body, env);
        }
        // An instance's definition that is its variable (`I!F'` for `F ==
        // x` under `x <- a`).
        if let ExprKind::SubstIn { substs, body } = &var.kind {
            let mark = env.mark();
            let found = self.variable_slot(body, Self::substitute(substs, env));
            env.end(mark);
            return found;
        }
        match var.as_apply()? {
            (OpRef::Decl(d), [], _) => match self.substitution(d, env) {
                // An instance's variable that is substituted. Under an
                // `ENABLED` written inside the instance it is its own, as
                // TLC's `getPrimedVar` stops at the instance (`x' = 0 /\ y'
                // = 1` is enabled under `x <- z, y <- z`). Otherwise it is
                // the variable that stands for it, or, standing for an
                // expression that is no variable, its own under `ENABLED`.
                Some((frame, Binding::Thunk(e, captured))) => self
                    .ghost_around(d, frame)
                    .or_else(|| self.variable_slot(e, env.at(captured)))
                    .or_else(|| self.ghost(d)),
                Some(_) => self.ghost(d),
                None => self.slots[d.index()],
            },
            // A parameter passed a variable by name: `q' = ...` in
            // `Lose(q)` applied to `msgQ`, as TLC's `getVar` follows it.
            (OpRef::Param(p), [], _) => match env.lookup_binding(p) {
                Some(Binding::Thunk(e, captured)) => self.variable_slot(e, env.at(captured)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The slot of substituted instance variable `d` in an `ENABLED` walk.
    pub(crate) fn ghost(&self, d: kripke_ir::DeclId) -> Option<usize> {
        if crate::tlc::in_enabled() {
            self.ghosts.get(d.index()).copied().flatten()
        } else {
            None
        }
    }

    /// [`Model::ghost`] for a variable whose substitution, in frame
    /// `frame`, was in effect where the `ENABLED` walk began: the
    /// `ENABLED` is written inside the instance, and TLC gives the
    /// instance's primed variables slots of their own whatever stands for
    /// them. Not for an instance entered inside the `ENABLED` (`ENABLED
    /// Next`, `Next` using `I!Deliver`), whose variables are those that
    /// stand for them, nor for an action that came as an operator's
    /// argument (`B(d) == ENABLED d`), which TLC evaluates where it was
    /// written. Probed on TLC's test models `test55` and `test57` and on
    /// tlaplus/Examples' `EnvironmentController`.
    fn ghost_around(&self, d: kripke_ir::DeclId, frame: usize) -> Option<usize> {
        let around = u32::try_from(frame).is_ok_and(|f| f < crate::tlc::enabled_mark());
        if around && !crate::tlc::in_argument() {
            self.ghost(d)
        } else {
            None
        }
    }

    /// Whether to walk a definition's body in place rather than evaluate
    /// it: TLC walks every user definition except those it has computed
    /// as constants, whatever their level, so a guard's disjuncts and
    /// `\E`s branch as an action's do.
    fn expands(&self, d: kripke_ir::DefId, args: &[Arg]) -> bool {
        self.plain_def(d) && !(args.is_empty() && self.precomputed[d.index()])
    }

    /// A `LET` or an instance's substitutions: the body walked with the
    /// definitions or substitutions bound.
    fn scoped<'a, 'v>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        mode: Mode<'_, 'v>,
        part: &mut Partial<'v>,
        k: &mut Cont<'_, 'v>,
    ) -> Result<(), Fail> {
        // Taken before the bindings, so that they are taken off after.
        let mark = env.mark();
        let (inner, body) = match &e.kind {
            ExprKind::SubstIn { substs, body } => (Self::substitute(substs, env), body),
            ExprKind::Let { defs, body } => (self.bind_lets(defs, env), body),
            _ => return self.action(e, env, mode, part, k),
        };
        let walked = self.action(body, inner, mode, part, k);
        env.end(mark);
        walked
    }

    #[allow(clippy::too_many_lines)]
    fn action<'a, 'v>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        mode: Mode<'_, 'v>,
        part: &mut Partial<'v>,
        k: &mut Cont<'_, 'v>,
    ) -> Result<(), Fail> {
        // TLC's `getInitStates` and `getNextStatesAllAssigned`: once the
        // initial predicate or the action has given every variable its
        // value, what is left is evaluated, not walked, so a `\/` or `\E`
        // there gives the state once (`\A m \in S : P \/ Q` after the
        // assignments, once, not once for each true disjunct of each `m`).
        if !part.is_empty() && part.iter().all(Option::is_some) {
            return if self.walk_bool(e, env, mode, part, true)? {
                k(part)
            } else {
                Ok(())
            };
        }
        let loc = e.loc.as_ref();
        match &e.kind {
            ExprKind::Label { body, .. } => return self.action(body, env, mode, part, k),
            ExprKind::SubstIn { .. } | ExprKind::Let { .. } => {
                return self.scoped(e, env, mode, part, k);
            }
            ExprKind::Apply { op, args, bounds } => match (op, args.as_slice()) {
                (OpRef::BuiltIn(BuiltIn::And | BuiltIn::ConjList), _) => {
                    return self.conj_args(args, env, mode, part, k);
                }
                // `Init!1`, a subexpression by its place, walked as the
                // expression itself, as TLC does (`TraceInit == Init!1
                // /\ ...` gives a variable its value).
                (OpRef::BuiltIn(BuiltIn::Nop), [Arg::Expr(inner)]) => {
                    return self.action(inner, env, mode, part, k);
                }
                (OpRef::BuiltIn(BuiltIn::Or | BuiltIn::DisjList), _) => {
                    for a in args {
                        if let Arg::Expr(a) = a {
                            self.action(a, env, mode, part, k)?;
                        }
                    }
                    return Ok(());
                }
                (
                    OpRef::BuiltIn(q @ (BuiltIn::BoundedExists | BuiltIn::BoundedForall)),
                    [Arg::Expr(body)],
                ) => {
                    let exists = *q == BuiltIn::BoundedExists;
                    return self.quantified(bounds, body, exists, env, mode, part, k);
                }
                (OpRef::BuiltIn(BuiltIn::Implies), [Arg::Expr(p), Arg::Expr(q)]) => {
                    if self.eval_bool(p, env, Self::ctx(mode, part))? {
                        return self.action(q, env, mode, part, k);
                    }
                    return k(part);
                }
                // `A \cdot B`: the states `A` leads to from this one, and
                // from each of them the states `B` leads to, as TLC computes
                // it (`-Dtlc2.tool.impl.Tool.cdot=true`).
                (OpRef::BuiltIn(BuiltIn::Cdot), [Arg::Expr(a), Arg::Expr(b)]) => {
                    if let Mode::Next(cur) = mode {
                        let arena = env.arena();
                        let mut middle: Vec<&'v [Value<'v>]> = Vec::new();
                        let mut first =
                            Partial::from_iter_in(self.variables.iter().map(|_| None), arena);
                        let mut keep = |p: &mut Partial<'v>| -> Result<(), Fail> {
                            middle.push(self.complete(p, "Successor")?);
                            Ok(())
                        };
                        self.action(a, env, Mode::Next(cur), &mut first, &mut keep)?;
                        // TLC counts these among the states generated.
                        crate::tlc::add_middles(middle.len() as u64);
                        for m in middle {
                            self.action(b, env, Mode::Next(m), part, k)?;
                        }
                        return Ok(());
                    }
                }
                (OpRef::BuiltIn(BuiltIn::AngleAct), [Arg::Expr(a), Arg::Expr(vars)]) => {
                    if let Mode::Next(cur) = mode {
                        let mut changed = |p: &mut Partial<'v>| -> Result<(), Fail> {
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
                            if tlc_eq(&now, &then, env.arena())
                                .map_err(|e| EvalError::value(&e, loc))?
                            {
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
                    let branch = if self.condition(c, env, Self::ctx(mode, part), loc)? {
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
                    if let Some(slot) = self.target(lhs, mode, env)
                        && part[slot].is_none()
                    {
                        let v = self.eval(rhs, env, Self::ctx(mode, part))?;
                        return self.assign(slot, v, part, k);
                    }
                }
                (OpRef::BuiltIn(BuiltIn::In), [lhs, Arg::Expr(set)]) => {
                    if let Some(slot) = self.target(lhs, mode, env)
                        && part[slot].is_none()
                    {
                        let set = self.eval(set, env, Self::ctx(mode, part))?;
                        let items = elements_in_tlc_order(&set, env.arena())
                            .map_err(|err| EvalError::value(&err, loc))?;
                        // What is evaluated for each value and does not
                        // read it is evaluated once (`Serializable'` of
                        // `opOrder' \in SUBSET ...` in MCInnerSerial).
                        let mark = match mode {
                            Mode::Next(cur) if items.len() > 1 => {
                                Some(env.frames.begin_loop(cur, part))
                            }
                            _ => None,
                        };
                        let mut walked = Ok(());
                        for &v in items {
                            walked = self.assign(slot, v, part, k);
                            if walked.is_err() {
                                break;
                            }
                        }
                        if let Some(mark) = mark {
                            env.frames.end_loop(mark);
                        }
                        return walked;
                    }
                }
                (OpRef::BuiltIn(BuiltIn::Unchanged), [Arg::Expr(vars)]) => {
                    if let Mode::Next(cur) = mode {
                        return self.unchanged(vars, env, cur, part, k);
                    }
                }
                (OpRef::BuiltIn(BuiltIn::SquareAct), [Arg::Expr(a), Arg::Expr(vars)]) => {
                    if let Mode::Next(cur) = mode {
                        self.action(a, env, mode, part, k)?;
                        return self.unchanged(vars, env, cur, part, k);
                    }
                }
                (OpRef::Decl(d), _)
                    if self
                        .declared_op(*d, env)
                        .is_some_and(|x| self.expands(x, args)) =>
                {
                    // A declared operator replaced by a definition (an
                    // action, say): walked as the definition is.
                    if let Some(x) = self.declared_op(*d, env) {
                        let def = self.spec.def(x);
                        let _depth = Depth::enter(loc)?;
                        let mark = env.mark();
                        let walked = self
                            .bind_args(&def.params, args, env, Self::ctx(mode, part), loc)
                            .and_then(|inner| self.action(&def.body, inner, mode, part, k));
                        env.end(mark);
                        return walked;
                    }
                }
                // `Init <- MCInit` in the configuration: the replacement
                // walked as an action, as TLC walks it.
                (OpRef::Def(d), _)
                    if let Some(crate::model::Override::Def(other)) =
                        &self.overrides[d.index()] =>
                {
                    let def = self.spec.def(*other);
                    // Counted as an application is: a replacement that names
                    // what it replaces (`Init <- MCInit`, `MCInit` using
                    // `Init`) and a recursive action recurse here, and the
                    // continuation runs on this frame's stack.
                    let _depth = Depth::enter(loc)?;
                    let mark = env.mark();
                    let walked = self
                        .bind_args(&def.params, args, env, Self::ctx(mode, part), loc)
                        .and_then(|inner| self.action(&def.body, inner, mode, part, k));
                    env.end(mark);
                    return walked;
                }
                (OpRef::Def(d), _) if self.expands(*d, args) => {
                    let def = self.spec.def(*d);
                    // Counted as an application is: a replacement that names
                    // what it replaces (`Init <- MCInit`, `MCInit` using
                    // `Init`) and a recursive action recurse here, and the
                    // continuation runs on this frame's stack.
                    let _depth = Depth::enter(loc)?;
                    let mark = env.mark();
                    let walked = self
                        .bind_args(&def.params, args, env, Self::ctx(mode, part), loc)
                        .and_then(|inner| self.action(&def.body, inner, mode, part, k));
                    env.end(mark);
                    return walked;
                }
                // `N[i]` of a function definition whose values are actions
                // (`N[n \in S] == x' = n`): its body walked with `n` bound
                // to the argument, which must be in its domain, as TLC's
                // `getNextStates` walks a function it keeps unevaluated.
                (OpRef::BuiltIn(BuiltIn::FcnApply), [Arg::Expr(f), Arg::Expr(arg)])
                    if let Some((body, bound)) = self.action_function(f) =>
                {
                    let ctx = Self::ctx(mode, part);
                    let value = self.eval(arg, env, ctx)?;
                    if let Some(domain) = &bound.domain {
                        let set = self.eval(domain, env, ctx)?;
                        if !contains(&set, &value, env.arena())
                            .map_err(|err| EvalError::value(&err, loc))?
                        {
                            // TLC's words, the function printed as its
                            // `FcnLambdaValue` prints, its body by its place.
                            let name = bound
                                .params
                                .first()
                                .map(|&p| self.spec.param(p).name.clone())
                                .unwrap_or_default();
                            let at = body
                                .loc
                                .as_ref()
                                .map(ToString::to_string)
                                .unwrap_or_default();
                            return Err(EvalError::raised(
                                format!(
                                    "In applying the function\n[{name} \\in {} |-> <expression \
                                     {at}>],\nthe first argument is:\n{}which is not in its domain.",
                                    self.show_value(&set),
                                    self.show_value(&value)
                                ),
                                loc,
                                Raised::Evaluator,
                            ));
                        }
                    }
                    let mark = env.mark();
                    let walked = self
                        .bind_pattern(bound, value, env)
                        .and_then(|inner| self.action(body, inner, mode, part, k));
                    env.end(mark);
                    return walked;
                }
                (OpRef::Param(p), []) => {
                    if let Some(Binding::Thunk(body, captured)) = env.lookup_binding(*p) {
                        // The argument's walk is marked (`Model::ghost`),
                        // what follows it in the action is not.
                        let outer = crate::tlc::set_argument(true);
                        let walked = self.action(body, env.at(captured), mode, part, &mut |p| {
                            let inner = crate::tlc::set_argument(outer);
                            let rest = k(p);
                            crate::tlc::set_argument(inner);
                            rest
                        });
                        crate::tlc::set_argument(outer);
                        return walked;
                    }
                }
                _ => {}
            },
            _ => {}
        }
        if self.walk_bool(e, env, mode, part, false)? {
            k(part)
        } else {
            Ok(())
        }
    }

    /// An expression the walk evaluates rather than walks, with TLC's
    /// words for one that is no boolean: those of its `getInitStates` and
    /// `getNextStates` for a literal reached by the walk, those of its
    /// evaluation of an operator's application or of what is left once
    /// every variable has its value (`assigned`) otherwise, each with the
    /// semantic node (a numeral as itself, anything else as its place).
    fn walk_bool<'a, 'v>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        mode: Mode<'_, 'v>,
        part: &Partial<'v>,
        assigned: bool,
    ) -> Result<bool, Fail> {
        let value = self.eval(e, env, Self::ctx(mode, part))?;
        if let Value::Bool(b) = value {
            return Ok(b);
        }
        let node = match (&e.kind, e.loc.as_ref()) {
            (ExprKind::Num(n), _) => n.to_string(),
            (_, Some(at)) => at.to_string(),
            (_, None) => String::new(),
        };
        let (relation, states) = match mode {
            Mode::Init => ("init", "initial states"),
            Mode::Next(_) => ("next", "next states"),
        };
        let literal = matches!(
            e.kind,
            ExprKind::Num(_) | ExprKind::Str(_) | ExprKind::Decimal { .. }
        );
        let message = if literal && !assigned {
            format!("The {relation} state relation is not a boolean expression.\n{node}")
        } else {
            format!(
                "In computing {states}, TLC expected a boolean expression,\nbut instead found {}.\n{node}",
                self.show_value(&value)
            )
        };
        Err(EvalError::raised(message, None, Raised::Evaluator))
    }

    /// `\E` (each binding in turn) or `\A` (the conjunction of the
    /// bindings) of `body` over `bounds`. The bindings are collected
    /// first: their domains read `part`, which the bodies then give
    /// values to.
    #[allow(clippy::too_many_arguments)]
    fn quantified<'a, 'v>(
        &'a self,
        bounds: &'a [kripke_ir::Bound],
        body: &'a Expr,
        exists: bool,
        env: Env<'_, 'a, 'v>,
        mode: Mode<'_, 'v>,
        part: &mut Partial<'v>,
        k: &mut Cont<'_, 'v>,
    ) -> Result<(), Fail> {
        if exists && let Some(walked) = self.exists_subset(bounds, body, env, mode, part, k)? {
            return Ok(walked);
        }
        let mark = env.mark();
        let walked = self
            .bindings_first_fastest(bounds, env, Self::ctx(mode, part))
            .and_then(|envs| {
                if exists {
                    envs.into_iter()
                        .try_for_each(|inner| self.action(body, inner, mode, part, k))
                } else {
                    let items: Vec<(&Expr, Env<'_, 'a, 'v>)> =
                        envs.into_iter().map(|inner| (body, inner)).collect();
                    self.conj(&items, mode, part, k)
                }
            });
        env.end(mark);
        walked
    }

    /// `\E p \in SUBSET S : body` of more than 2^6 subsets, walked a
    /// subset at a time in TLC's order, each subset's frames taken off
    /// after it, rather than with an environment made for every subset
    /// first. `None` (nothing walked) for any other quantifier; the set is
    /// told by how it is written, so that another quantifier's set is not
    /// evaluated twice.
    fn exists_subset<'a, 'v>(
        &'a self,
        bounds: &'a [kripke_ir::Bound],
        body: &'a Expr,
        env: Env<'_, 'a, 'v>,
        mode: Mode<'_, 'v>,
        part: &mut Partial<'v>,
        k: &mut Cont<'_, 'v>,
    ) -> Result<Option<()>, Fail> {
        let [b] = bounds else {
            return Ok(None);
        };
        let (false, [p], Some(domain)) = (b.tuple, b.params.as_slice(), &b.domain) else {
            return Ok(None);
        };
        let Some((OpRef::BuiltIn(BuiltIn::Subset), [Arg::Expr(of)], _)) = domain.as_apply() else {
            return Ok(None);
        };
        let arena = env.arena();
        let base = self.eval(of, env, Self::ctx(mode, part))?;
        let base = elements(&base, arena).map_err(|e| EvalError::value(&e, of.loc.as_ref()))?;
        if base.len() <= SUBSETS_WALKED || base.len() >= 64 {
            return Ok(None);
        }
        let Some((fixed, free)) = self.narrowed(base, *p, body, env, Self::ctx(mode, part)) else {
            // No subset meets the bounds: nothing to walk.
            return Ok(Some(()));
        };
        let mut failed = None;
        let mut chosen: Vec<usize> = Vec::with_capacity(base.len());
        let _ = for_each_combination(free.len(), &mut |idx| {
            // The fixed elements and the chosen free ones, in the base's order.
            chosen.clear();
            chosen.extend(fixed.iter().copied());
            chosen.extend(idx.iter().map(|&i| free[i]));
            chosen.sort_unstable();
            let subset = Value::Set(arena.alloc_slice_fill_iter(chosen.iter().map(|&i| base[i])));
            let mark = env.mark();
            let walked = self.action(body, env.bind(*p, Binding::Value(subset)), mode, part, k);
            env.end(mark);
            match walked {
                Ok(()) => ControlFlow::Continue(()),
                Err(e) => {
                    failed = Some(e);
                    ControlFlow::Break(())
                }
            }
        });
        match failed {
            Some(e) => Err(e),
            None => Ok(Some(())),
        }
    }

    /// The elements of `base` (those of `SUBSET S` in `\E p \in SUBSET S :
    /// body`) every subset to walk has, and those it may have, by place in
    /// `base`, from `body`'s leading conjuncts `p \subseteq E` (an element
    /// not in `E` is never chosen) and `L \subseteq p` (an element of `L`
    /// always is), `E` and `L` naming neither `p` nor anything that prints,
    /// reads the run or draws at random. The subsets those conjuncts leave
    /// are exactly these, gone through in the same order: by size, then by
    /// their elements' places, which the smallest place two of them differ
    /// in decides, always a free one (bosco's `Receive`). `None` when no
    /// subset is left. A bound that cannot be evaluated here, or an element
    /// that cannot be looked for, ends the narrowing where it is, so that
    /// the walk meets what it would have.
    #[allow(clippy::type_complexity)]
    fn narrowed<'a, 'v>(
        &'a self,
        base: &'v [Value<'v>],
        p: ParamId,
        body: &'a Expr,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Option<(Vec<usize>, Vec<usize>)> {
        let mut fixed: Vec<usize> = Vec::new();
        let mut free: Vec<usize> = (0..base.len()).collect();
        let conjuncts: Vec<&Expr> = match body.as_apply() {
            Some((OpRef::BuiltIn(BuiltIn::And | BuiltIn::ConjList), args, _)) => args
                .iter()
                .map_while(|a| match a {
                    Arg::Expr(x) => Some(x),
                    Arg::Op { .. } => None,
                })
                .collect(),
            _ => vec![body],
        };
        let arena = env.arena();
        let is_p = |e: &Expr| matches!(e.as_apply(), Some((OpRef::Param(q), [], [])) if q == p);
        for c in conjuncts {
            let Some((OpRef::BuiltIn(BuiltIn::SubsetEq), [Arg::Expr(lhs), Arg::Expr(rhs)], _)) =
                c.as_apply()
            else {
                break;
            };
            if is_p(lhs) && self.closed_pure(rhs, p) {
                // An upper bound: the elements outside it go.
                let Ok(upper) = self.eval(rhs, env, ctx) else {
                    break;
                };
                let inside = |i: usize| kripke_value::contains(&upper, &base[i], arena);
                if fixed.iter().any(|&i| !matches!(inside(i), Ok(true))) {
                    if fixed.iter().any(|&i| inside(i).is_err()) {
                        break;
                    }
                    return None;
                }
                let mut kept = Vec::with_capacity(free.len());
                for &i in &free {
                    match inside(i) {
                        Ok(true) => kept.push(i),
                        Ok(false) => {}
                        Err(_) => return Some((fixed, free)),
                    }
                }
                free = kept;
            } else if is_p(rhs) && self.closed_pure(lhs, p) {
                // A lower bound: its elements are always chosen.
                let Ok(lower) = self.eval(lhs, env, ctx) else {
                    break;
                };
                let Ok(needed) = elements(&lower, arena) else {
                    break;
                };
                for l in needed {
                    let mut at = None;
                    for (i, b) in base.iter().enumerate() {
                        match tlc_eq(b, l, arena) {
                            Ok(true) => {
                                at = Some(i);
                                break;
                            }
                            Ok(false) => {}
                            Err(_) => return Some((fixed, free)),
                        }
                    }
                    let i = at?;
                    if let Some(k) = free.iter().position(|&f| f == i) {
                        free.remove(k);
                        fixed.push(i);
                    } else if !fixed.contains(&i) {
                        return None;
                    }
                }
            } else {
                break;
            }
        }
        Some((fixed, free))
    }

    /// Whether `e` names neither parameter `p` nor anything impure
    /// ([`Model::impure`]), nor a `LET` or an operator argument (not looked
    /// into).
    fn closed_pure(&self, e: &Expr, p: ParamId) -> bool {
        let arg = |a: &Arg| match a {
            Arg::Expr(x) => self.closed_pure(x, p),
            Arg::Op { .. } => false,
        };
        match &e.kind {
            ExprKind::Num(_) | ExprKind::Decimal { .. } | ExprKind::Str(_) => true,
            ExprKind::Apply { op, args, bounds } => {
                let own = match op {
                    OpRef::Param(q) => *q != p,
                    OpRef::Def(d) => !self.impure.get(d.index()).copied().unwrap_or(true),
                    OpRef::Decl(_) | OpRef::BuiltIn(_) => true,
                };
                own && args.iter().all(arg)
                    && bounds
                        .iter()
                        .all(|b| b.domain.as_ref().is_none_or(|d| self.closed_pure(d, p)))
            }
            ExprKind::Label { body, .. } => self.closed_pure(body, p),
            ExprKind::Let { .. } | ExprKind::At { .. } | ExprKind::SubstIn { .. } => false,
        }
    }

    fn case<'a, 'v>(
        &'a self,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        mode: Mode<'_, 'v>,
        part: &mut Partial<'v>,
        k: &mut Cont<'_, 'v>,
        loc: Option<&kripke_ir::Loc>,
    ) -> Result<(), Fail> {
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
            None => Err(EvalError::raised(
                "Attempted to evaluate a CASE with no conditions true.",
                loc,
                Raised::EvaluatorAt,
            )),
        }
    }

    fn assign<'v>(
        &self,
        slot: usize,
        v: Value<'v>,
        part: &mut Partial<'v>,
        k: &mut Cont<'_, 'v>,
    ) -> Result<(), Fail> {
        part[slot] = Some(v);
        let result = k(part);
        part[slot] = None;
        result
    }

    /// The variables of `UNCHANGED e`: a variable, a tuple of them, or a
    /// definition of either; in an `ENABLED` walk, a substituted instance
    /// variable's slot too, its current value into `ghosts` (TLC's
    /// `processUnchangedImplVar`, the variable found with its cutoff).
    /// `out` is the frames' list, borrowed only while a slot is added.
    fn unchanged_slots<'a, 'v>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        cur: &[Value<'v>],
        out: &RefCell<BumpVec<'_, usize>>,
        ghosts: &mut Vec<(usize, Value<'v>)>,
    ) -> Result<(), Fail> {
        match e.as_apply() {
            Some((OpRef::Decl(d), [], _))
                if let Some(g) = self.ghost(d)
                    && self.substitution(d, env).is_some()
                    && self.variable_slot(e, env) == Some(g) =>
            {
                let ctx = Ctx {
                    cur: Vars::Full(cur),
                    next: Vars::Absent,
                    primed: false,
                };
                // `out` is not borrowed here: what the variable stands for
                // may hold an `ENABLED` whose walk enters `unchanged` again,
                // which keeps its own slots above these and takes them off.
                ghosts.push((g, self.eval(e, env, ctx)?));
                out.borrow_mut().push(g);
                Ok(())
            }
            Some((OpRef::Decl(d), [], _)) if self.substitution(d, env).is_some() => {
                match self.substitution(d, env) {
                    Some((_, Binding::Thunk(body, captured))) => {
                        self.unchanged_slots(body, env.at(captured), cur, out, ghosts)
                    }
                    _ => Err(EvalError::unsupported(
                        "UNCHANGED of a substituted operator",
                        e.loc.as_ref(),
                    )),
                }
            }
            Some((OpRef::Decl(d), [], _)) if self.slots[d.index()].is_some() => {
                out.borrow_mut().extend(self.slots[d.index()]);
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
                    self.unchanged_slots(item, env, cur, out, ghosts)?;
                }
                Ok(())
            }
            Some((OpRef::Def(d), [], _)) if self.plain_def(d) => {
                self.unchanged_slots(&self.spec.def(d).body, env, cur, out, ghosts)
            }
            Some((OpRef::Param(p), [], _)) => match env.lookup_binding(p) {
                Some(Binding::Thunk(body, captured)) => {
                    self.unchanged_slots(body, env.at(captured), cur, out, ghosts)
                }
                _ => Err(EvalError::unsupported(
                    "UNCHANGED of a parameter",
                    e.loc.as_ref(),
                )),
            },
            // A constant (an instance's variable replaced by one): no step
            // changes it, as TLC finds comparing its values.
            _ if e.level == Some(Level::Constant) => Ok(()),
            _ => Err(EvalError::unsupported(
                "UNCHANGED of an expression that is not a variable or a tuple of variables",
                e.loc.as_ref(),
            )),
        }
    }

    /// Gives each variable of `UNCHANGED vars` its current value, or
    /// checks it has it, then continues. The variables, and those given a
    /// value here, are kept on the frames' list of slots above what an
    /// enclosing `UNCHANGED` keeps there, and taken off after.
    fn unchanged<'a, 'v>(
        &'a self,
        vars: &'a Expr,
        env: Env<'_, 'a, 'v>,
        cur: &[Value<'v>],
        part: &mut Partial<'v>,
        k: &mut Cont<'_, 'v>,
    ) -> Result<(), Fail> {
        let list = &env.frames.slots;
        let start = list.borrow().len();
        let mut ghosts = Vec::new();
        let found = self.unchanged_slots(vars, env, cur, list, &mut ghosts);
        // Not variables (`UNCHANGED dna` under `dna <- sumList(doubles)`):
        // its values in the two states compared, as TLC's
        // `verifyUnchanged`, when the next state gives what it reads.
        if let Err(refused) = &found
            && matches!(**refused, EvalError::Unsupported { .. })
        {
            list.borrow_mut().truncate(start);
            let now = Ctx {
                cur: Vars::Full(cur),
                next: Vars::Absent,
                primed: false,
            };
            let then = Ctx {
                cur: Vars::Full(cur),
                next: Vars::Partial(part),
                primed: true,
            };
            let same = self.eval(vars, env, now).and_then(|a| {
                let b = self.eval(vars, env, then)?;
                tlc_eq(&a, &b, env.arena()).map_err(|e| EvalError::value(&e, vars.loc.as_ref()))
            });
            return match same {
                Ok(true) => k(part),
                Ok(false) => Ok(()),
                Err(e) if matches!(*e, EvalError::Unassigned { .. }) => found,
                Err(e) => Err(e),
            };
        }
        let end = list.borrow().len();
        let mut result = found.map(|()| true);
        for i in start..end {
            let Ok(true) = result else { break };
            let slot = list.borrow()[i];
            // A state variable's current value, or a substituted one's.
            let Some(now) = cur
                .get(slot)
                .copied()
                .or_else(|| ghosts.iter().find(|(g, _)| *g == slot).map(|&(_, v)| v))
            else {
                break;
            };
            match &part[slot] {
                None => {
                    part[slot] = Some(now);
                    list.borrow_mut().push(slot);
                }
                Some(v) => {
                    result = tlc_eq(v, &now, env.arena()).map_err(|e| EvalError::value(&e, None));
                }
            }
        }
        let result = match result {
            Ok(true) => k(part),
            Ok(false) => Ok(()),
            Err(e) => Err(e),
        };
        let mut list = list.borrow_mut();
        for &slot in list.get(end..).unwrap_or(&[]) {
            part[slot] = None;
        }
        list.truncate(start);
        result
    }
}
