//! Evaluating expressions to values.
//!
//! An expression is evaluated in an environment of bound parameters and a
//! context of variables: the current state, and for an action the next
//! state (possibly still being built, so a primed variable may not have a
//! value yet). Operator arguments are passed by name: an argument that is
//! not constant is bound as a thunk evaluated where it is used, so that
//! `Op(e) == e'` primes `e` as TLA+ says. A `LET` definition without
//! parameters is bound the same way where the `LET` is entered, as TLC
//! binds it to a `LazyValue`. A thunk keeps its value once computed where
//! the value cannot change ([`Model::force`]).

use std::borrow::Cow;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::ops::ControlFlow;
use std::sync::{Arc, OnceLock};

use kripke_ir::{Arg, Bound, BuiltIn, DefId, Expr, ExprKind, Level, Loc, OpRef, ParamId};
use kripke_value::{LazySet, Symbol, Value, contains, elements, tlc_eq, try_sort};

use crate::error::EvalError;
use crate::model::{ConstBinding, Model, Override};
use crate::stdlib::{self, StdOp};

/// What a parameter is bound to.
#[derive(Debug, Clone)]
pub(crate) enum Binding<'a> {
    /// A value.
    Value(Value),
    /// An argument passed by name, or a `LET` definition without
    /// parameters: the expression, its environment, and its value once
    /// kept.
    Thunk(&'a Expr, Env<'a>, OnceLock<Value>),
    /// An operator passed as an argument.
    Op(OpRef),
    /// The name of a recursive function inside its own definition.
    FcnDef(DefId),
}

/// The largest constant a thread copies for itself, in sets, tuples,
/// records and functions.
const COPY_BUDGET: usize = 4096;

/// One thread's copies of a model's constants.
struct Copies {
    model: u64,
    /// By definition, then by declaration ([`Model::thread_copy`]).
    values: Vec<Option<Option<Value>>>,
}

thread_local! {
    static COPIES: RefCell<Copies> = const {
        RefCell::new(Copies { model: u64::MAX, values: Vec::new() })
    };
}

/// What a frame binds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    /// A parameter or bound variable.
    Param(ParamId),
    /// A `LET` definition without parameters.
    Let(DefId),
    /// The value `@` stands for.
    At,
}

#[derive(Debug)]
pub(crate) struct Frame<'a> {
    key: Key,
    binding: Binding<'a>,
    next: Env<'a>,
}

/// The names in scope, innermost first.
pub(crate) type Env<'a> = Option<Arc<Frame<'a>>>;

fn push<'a>(env: &Env<'a>, key: Key, binding: Binding<'a>) -> Env<'a> {
    Some(Arc::new(Frame {
        key,
        binding,
        next: env.clone(),
    }))
}

pub(crate) fn bind<'a>(env: &Env<'a>, param: ParamId, binding: Binding<'a>) -> Env<'a> {
    push(env, Key::Param(param), binding)
}

fn bind_at<'a>(env: &Env<'a>, value: Value) -> Env<'a> {
    push(env, Key::At, Binding::Value(value))
}

/// Called with each binding of a quantifier's variables: the environment
/// and the bound values in order; breaks to stop.
pub(crate) type OnBinding<'f, 'a, B> =
    dyn FnMut(&Env<'a>, &[Value]) -> Result<ControlFlow<B>, EvalError> + 'f;

/// A thunk of `e` in `env`, its value not yet computed.
pub(crate) fn thunk<'a>(e: &'a Expr, env: &Env<'a>) -> Binding<'a> {
    Binding::Thunk(e, env.clone(), OnceLock::new())
}

pub(crate) fn lookup_binding<'e, 'a>(env: &'e Env<'a>, param: ParamId) -> Option<&'e Binding<'a>> {
    lookup(env, Key::Param(param))
}

fn lookup<'e, 'a>(env: &'e Env<'a>, key: Key) -> Option<&'e Binding<'a>> {
    let mut frame = env.as_deref();
    while let Some(f) = frame {
        if f.key == key {
            return Some(&f.binding);
        }
        frame = f.next.as_deref();
    }
    None
}

fn lookup_at<'e, 'a>(env: &'e Env<'a>) -> Option<&'e Value> {
    match lookup(env, Key::At) {
        Some(Binding::Value(v)) => Some(v),
        _ => None,
    }
}

/// The variables of one state: all of them, some (a state being built),
/// or none (a constant expression).
#[derive(Debug, Clone, Copy)]
pub(crate) enum Vars<'s> {
    Full(&'s [Value]),
    Partial(&'s [Option<Value>]),
    Absent,
}

impl<'s> Vars<'s> {
    fn get(self, slot: usize) -> Option<&'s Value> {
        match self {
            Self::Full(values) => values.get(slot),
            Self::Partial(values) => values.get(slot).and_then(Option::as_ref),
            Self::Absent => None,
        }
    }
}

/// The states variables are read from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ctx<'s> {
    pub(crate) cur: Vars<'s>,
    pub(crate) next: Vars<'s>,
    /// Inside a prime: variables read the next state.
    pub(crate) primed: bool,
}

impl Ctx<'_> {
    pub(crate) const CONSTANT: Ctx<'static> = Ctx {
        cur: Vars::Absent,
        next: Vars::Absent,
        primed: false,
    };
}

fn arg_expr(arg: &Arg) -> Result<&Expr, EvalError> {
    match arg {
        Arg::Expr(e) => Ok(e),
        Arg::Op { loc, .. } => Err(EvalError::unsupported(
            "an operator where a value is expected",
            loc.as_ref(),
        )),
    }
}

impl Model {
    /// Evaluates `e` to a value.
    pub(crate) fn eval<'a>(
        &'a self,
        e: &'a Expr,
        env: &Env<'a>,
        ctx: Ctx<'_>,
    ) -> Result<Value, EvalError> {
        let loc = e.loc.as_ref();
        match &e.kind {
            ExprKind::Num(n) => i32::try_from(*n).map(Value::Int).map_err(|_| {
                EvalError::eval(format!("integer {n} is past TLC's 32-bit integers"), loc)
            }),
            ExprKind::Str(s) => Ok(Value::Str(self.literals[s.index()])),
            ExprKind::Decimal { .. } => Err(EvalError::unsupported("real numbers", loc)),
            ExprKind::Label { body, .. } => self.eval(body, env, ctx),
            ExprKind::Let { defs, body } => self.eval(body, &self.bind_lets(defs, env), ctx),
            ExprKind::At { .. } => lookup_at(env)
                .cloned()
                .ok_or_else(|| EvalError::eval("@ outside an EXCEPT", loc)),
            ExprKind::SubstIn { .. } => Err(EvalError::unsupported("INSTANCE substitutions", loc)),
            ExprKind::Apply { op, args, bounds } => self.apply(*op, args, bounds, e, env, ctx),
        }
    }

    pub(crate) fn eval_bool<'a>(
        &'a self,
        e: &'a Expr,
        env: &Env<'a>,
        ctx: Ctx<'_>,
    ) -> Result<bool, EvalError> {
        match self.eval(e, env, ctx)? {
            Value::Bool(b) => Ok(b),
            other => Err(EvalError::eval(
                format!(
                    "expected a boolean, found the {} {}",
                    other.kind(),
                    other.show(&self.symbols)
                ),
                e.loc.as_ref(),
            )),
        }
    }

    fn arg_bool<'a>(
        &'a self,
        arg: &'a Arg,
        env: &Env<'a>,
        ctx: Ctx<'_>,
    ) -> Result<bool, EvalError> {
        self.eval_bool(arg_expr(arg)?, env, ctx)
    }

    fn arg_value<'a>(
        &'a self,
        arg: &'a Arg,
        env: &Env<'a>,
        ctx: Ctx<'_>,
    ) -> Result<Value, EvalError> {
        self.eval(arg_expr(arg)?, env, ctx)
    }

    /// The value of variable `slot`, from the state the context reads.
    fn variable(
        &self,
        slot: usize,
        name: &str,
        ctx: Ctx<'_>,
        loc: Option<&Loc>,
    ) -> Result<Value, EvalError> {
        let vars = if ctx.primed { ctx.next } else { ctx.cur };
        vars.get(slot)
            .cloned()
            .ok_or_else(|| EvalError::Unassigned {
                variable: name.to_owned(),
                primed: ctx.primed,
                loc: loc.cloned(),
            })
    }

    /// `value`, a constant every thread reads (a definition computed once,
    /// a configuration's value), as this thread's own copy of it, so that
    /// the workers do not contend for one reference count: copies took a
    /// 12-worker run of `DrF_Vac_Leased` from 12.2 s to 10.5 s
    /// (BASELINE.md, "Workers, continued"). `key`
    /// is the definition's index, or the definitions' count plus the
    /// declaration's. A scalar, or a constant past [`COPY_BUDGET`], is
    /// shared.
    fn thread_copy(&self, key: usize, value: &Value) -> Value {
        if matches!(
            value,
            Value::Bool(_)
                | Value::Int(_)
                | Value::Str(_)
                | Value::Model { .. }
                | Value::Interval(..)
        ) {
            return value.clone();
        }
        COPIES.with(|copies| {
            let mut copies = copies.borrow_mut();
            if copies.model != self.id {
                copies.model = self.id;
                copies.values.clear();
                copies
                    .values
                    .resize(self.spec.defs.len() + self.spec.decls.len(), None);
            }
            match copies.values.get_mut(key) {
                Some(slot) => slot
                    .get_or_insert_with(|| value.unshared(COPY_BUDGET))
                    .clone()
                    .unwrap_or_else(|| value.clone()),
                None => value.clone(),
            }
        })
    }

    /// A thunk's value: kept once computed if the thunk's expression is
    /// constant or state level and is evaluated unprimed in a complete
    /// state. Its value then depends only on its environment and the
    /// current state, which are fixed for the thunk's lifetime. Primed, or
    /// while the initial predicate is still giving the current state its
    /// values, it is evaluated each time.
    pub(crate) fn force<'a>(
        &'a self,
        body: &'a Expr,
        captured: &Env<'a>,
        kept: &OnceLock<Value>,
        ctx: Ctx<'_>,
    ) -> Result<Value, EvalError> {
        let keep = !ctx.primed
            && matches!(ctx.cur, Vars::Full(_))
            && matches!(body.level, Some(Level::Constant | Level::State));
        if keep && let Some(v) = kept.get() {
            return Ok(v.clone());
        }
        let value = self.eval(body, captured, ctx)?;
        if keep {
            let _ = kept.set(value.clone());
        }
        Ok(value)
    }

    /// `env` with a `LET`'s definitions that have no parameters bound as
    /// thunks, each in the environment of those before it. A definition
    /// whose value cannot be kept (action level, or a recursive function)
    /// is left to [`Model::apply_def`] to evaluate at each use.
    pub(crate) fn bind_lets<'a>(&'a self, defs: &[DefId], env: &Env<'a>) -> Env<'a> {
        let mut out = env.clone();
        for &d in defs {
            let def = self.spec.def(d);
            let recursive = matches!(
                def.body.as_apply(),
                Some((OpRef::BuiltIn(BuiltIn::RecursiveFcnSpec), _, _))
            );
            if def.params.is_empty()
                && !recursive
                && self.plain_def(d)
                && matches!(def.body.level, Some(Level::Constant | Level::State))
            {
                let binding = thunk(&def.body, &out);
                out = push(&out, Key::Let(d), binding);
            }
        }
        out
    }

    /// Binds an operator's parameters to its arguments: operators as
    /// operators, constant expressions by value, others by name.
    pub(crate) fn bind_args<'a>(
        &'a self,
        params: &[ParamId],
        args: &'a [Arg],
        env: &Env<'a>,
        ctx: Ctx<'_>,
        loc: Option<&Loc>,
    ) -> Result<Env<'a>, EvalError> {
        if params.len() != args.len() {
            return Err(EvalError::eval(
                format!(
                    "operator applied to {} arguments, expects {}",
                    args.len(),
                    params.len()
                ),
                loc,
            ));
        }
        let mut out = env.clone();
        for (&p, a) in params.iter().zip(args) {
            let binding = match a {
                Arg::Op { op, .. } => Binding::Op(*op),
                Arg::Expr(e) if e.level == Some(Level::Constant) => {
                    Binding::Value(self.eval(e, env, ctx)?)
                }
                Arg::Expr(e) => thunk(e, env),
            };
            out = bind(&out, p, binding);
        }
        Ok(out)
    }

    /// The body of a definition to evaluate in place of an application,
    /// unless it is a standard operator or overridden.
    pub(crate) fn plain_def(&self, d: DefId) -> bool {
        self.std_ops[d.index()].is_none() && self.overrides[d.index()].is_none()
    }

    fn apply<'a>(
        &'a self,
        op: OpRef,
        args: &'a [Arg],
        bounds: &'a [Bound],
        e: &'a Expr,
        env: &Env<'a>,
        ctx: Ctx<'_>,
    ) -> Result<Value, EvalError> {
        let loc = e.loc.as_ref();
        match op {
            OpRef::BuiltIn(b) => self.builtin(b, args, bounds, e, env, ctx),
            OpRef::Decl(d) => {
                let decl = self.spec.decl(d);
                if let Some(slot) = self.slots[d.index()] {
                    return self.variable(slot, &decl.name, ctx, loc);
                }
                match &self.constants[d.index()] {
                    Some(ConstBinding::Value(v)) if args.is_empty() => {
                        Ok(self.thread_copy(self.spec.defs.len() + d.index(), v))
                    }
                    Some(ConstBinding::Def(other)) => self.apply_def(*other, args, env, ctx, loc),
                    Some(ConstBinding::Value(_)) => Err(EvalError::eval(
                        format!("constant {} takes no arguments", decl.name),
                        loc,
                    )),
                    None => Err(EvalError::eval(
                        format!("constant {} has no value", decl.name),
                        loc,
                    )),
                }
            }
            OpRef::Param(p) => match lookup(env, Key::Param(p)) {
                Some(Binding::Value(v)) if args.is_empty() => Ok(v.clone()),
                Some(Binding::Thunk(body, captured, kept)) if args.is_empty() => {
                    self.force(body, captured, kept, ctx)
                }
                Some(Binding::Op(op)) => self.apply_op(*op, args, env, ctx, loc),
                Some(Binding::FcnDef(d)) if args.is_empty() => {
                    self.apply_def(*d, &[], env, ctx, loc)
                }
                Some(_) => Err(EvalError::eval("a value applied to arguments", loc)),
                None => Err(EvalError::eval(
                    format!("internal: {} is not bound", self.spec.param(p).name),
                    loc,
                )),
            },
            OpRef::Def(d) => self.apply_def(d, args, env, ctx, loc),
        }
    }

    /// Applies an operator passed as an argument.
    fn apply_op<'a>(
        &'a self,
        op: OpRef,
        args: &'a [Arg],
        env: &Env<'a>,
        ctx: Ctx<'_>,
        loc: Option<&Loc>,
    ) -> Result<Value, EvalError> {
        match op {
            OpRef::Def(d) => self.apply_def(d, args, env, ctx, loc),
            OpRef::Param(p) => match lookup(env, Key::Param(p)) {
                Some(Binding::Op(inner)) => self.apply_op(*inner, args, env, ctx, loc),
                _ => Err(EvalError::unsupported("this operator argument", loc)),
            },
            _ => Err(EvalError::unsupported(
                "a built-in or declared operator as an argument",
                loc,
            )),
        }
    }

    /// Applies an operator passed as an argument to values.
    fn apply_op_values<'a>(
        &'a self,
        op: OpRef,
        values: Vec<Value>,
        env: &Env<'a>,
        ctx: Ctx<'_>,
        loc: Option<&Loc>,
    ) -> Result<Value, EvalError> {
        let OpRef::Def(d) = op else {
            return match op {
                OpRef::Param(p) => match lookup(env, Key::Param(p)) {
                    Some(Binding::Op(inner)) => self.apply_op_values(*inner, values, env, ctx, loc),
                    _ => Err(EvalError::unsupported("this operator argument", loc)),
                },
                _ => Err(EvalError::unsupported(
                    "a built-in or declared operator as an argument",
                    loc,
                )),
            };
        };
        let def = self.spec.def(d);
        if !self.plain_def(d) || def.params.len() != values.len() {
            return Err(EvalError::unsupported("this operator as an argument", loc));
        }
        let mut inner = env.clone();
        for (&p, v) in def.params.iter().zip(values) {
            inner = bind(&inner, p, Binding::Value(v));
        }
        self.eval(&def.body, &inner, ctx)
    }

    pub(crate) fn apply_def<'a>(
        &'a self,
        d: DefId,
        args: &'a [Arg],
        env: &Env<'a>,
        ctx: Ctx<'_>,
        loc: Option<&Loc>,
    ) -> Result<Value, EvalError> {
        if let Some(o) = &self.overrides[d.index()] {
            return match o {
                Override::Value(v) if args.is_empty() => Ok(v.clone()),
                Override::Value(_) => Err(EvalError::eval(
                    "an overridden definition applied to arguments",
                    loc,
                )),
                Override::Def(other) => self.apply_def(*other, args, env, ctx, loc),
            };
        }
        if let Some(op) = self.std_ops[d.index()] {
            return self.apply_std(op, d, args, env, ctx, loc);
        }
        if args.is_empty()
            && self.let_defs[d.index()]
            && let Some(Binding::Thunk(body, captured, kept)) = lookup(env, Key::Let(d))
        {
            return self.force(body, captured, kept, ctx);
        }
        let def = self.spec.def(d);
        let cacheable = args.is_empty() && self.precomputed[d.index()];
        if cacheable && let Some(v) = self.cache[d.index()].get() {
            return Ok(self.thread_copy(d.index(), v));
        }
        let inner = self.bind_args(&def.params, args, env, ctx, loc)?;
        let value = self.eval_def_body(d, &inner, ctx)?;
        if cacheable {
            let _ = self.cache[d.index()].set(value.clone());
        }
        Ok(value)
    }

    /// A definition's body; a function definition `f[x \in S] == e` binds
    /// its own name for the recursive applications inside.
    fn eval_def_body<'a>(
        &'a self,
        d: DefId,
        env: &Env<'a>,
        ctx: Ctx<'_>,
    ) -> Result<Value, EvalError> {
        let body = &self.spec.def(d).body;
        if let Some((OpRef::BuiltIn(BuiltIn::RecursiveFcnSpec), [body_arg], bounds)) =
            body.as_apply()
            && let Some((name, rest)) = bounds.split_first()
            && let [p] = name.params.as_slice()
        {
            let inner = bind(env, *p, Binding::FcnDef(d));
            return self.function(rest, arg_expr(body_arg)?, &inner, ctx);
        }
        self.eval(body, env, ctx)
    }

    fn apply_std<'a>(
        &'a self,
        op: StdOp,
        d: DefId,
        args: &'a [Arg],
        env: &Env<'a>,
        ctx: Ctx<'_>,
        loc: Option<&Loc>,
    ) -> Result<Value, EvalError> {
        let fail = |m: String| EvalError::eval(m, loc);
        match op {
            StdOp::Unsupported => Err(EvalError::unsupported(
                format!(
                    "{} of module {}",
                    self.spec.def(d).name,
                    self.spec.standard_module(d).unwrap_or("?")
                ),
                loc,
            )),
            StdOp::Assert => {
                let [c, m] = args else {
                    return Err(fail("Assert takes two arguments".to_owned()));
                };
                if self.arg_bool(c, env, ctx)? {
                    Ok(Value::TRUE)
                } else {
                    let message = self.arg_value(m, env, ctx)?;
                    Err(fail(format!(
                        "the first argument of Assert evaluated to FALSE; the second argument was: {}",
                        message.show(&self.symbols)
                    )))
                }
            }
            StdOp::SelectSeq | StdOp::SortSeq => {
                let [s, Arg::Op { op: test, .. }] = args else {
                    return Err(fail("expected a sequence and an operator".to_owned()));
                };
                let Value::Tuple(items) = self.arg_value(s, env, ctx)? else {
                    return Err(fail("expected a sequence".to_owned()));
                };
                let truth = |v: Value| -> Result<bool, EvalError> {
                    match v {
                        Value::Bool(b) => Ok(b),
                        _ => Err(fail("the operator did not give a boolean".to_owned())),
                    }
                };
                if op == StdOp::SelectSeq {
                    let mut kept = Vec::new();
                    for item in items.iter() {
                        if truth(self.apply_op_values(*test, vec![item.clone()], env, ctx, loc)?)? {
                            kept.push(item.clone());
                        }
                    }
                    Ok(Value::tuple(kept))
                } else {
                    let sorted = try_sort(items.to_vec(), |a, b| {
                        if truth(self.apply_op_values(
                            *test,
                            vec![a.clone(), b.clone()],
                            env,
                            ctx,
                            loc,
                        )?)? {
                            Ok(Ordering::Less)
                        } else if truth(self.apply_op_values(
                            *test,
                            vec![b.clone(), a.clone()],
                            env,
                            ctx,
                            loc,
                        )?)? {
                            Ok(Ordering::Greater)
                        } else {
                            Ok(Ordering::Equal)
                        }
                    })?;
                    Ok(Value::tuple(sorted))
                }
            }
            _ => {
                let symbols = &self.symbols;
                let print = &mut |v: &Value| println!("{}", v.show(symbols));
                let v = |a| self.arg_value(a, env, ctx);
                // Most operators take one to three arguments: on the stack,
                // not collected into a vector.
                match args {
                    [] => stdlib::apply(op, &[], print),
                    [a] => stdlib::apply(op, &[v(a)?], print),
                    [a, b] => stdlib::apply(op, &[v(a)?, v(b)?], print),
                    [a, b, c] => stdlib::apply(op, &[v(a)?, v(b)?, v(c)?], print),
                    _ => {
                        let values = args.iter().map(v).collect::<Result<Vec<_>, _>>()?;
                        stdlib::apply(op, &values, print)
                    }
                }
                .map_err(fail)
            }
        }
    }

    /// Calls `f` with each binding of `bounds`' variables to elements of
    /// their domains, in TLC's order (the first bound outermost), and the
    /// bound values in that order, until `f` breaks. Every domain is
    /// evaluated first, in `env`, as TLC's `Tool.contexts` does: a domain
    /// cannot name a variable bound beside it (SANY refuses it).
    pub(crate) fn for_each_binding<'a, B>(
        &'a self,
        bounds: &'a [Bound],
        env: &Env<'a>,
        ctx: Ctx<'_>,
        f: &mut OnBinding<'_, 'a, B>,
    ) -> Result<ControlFlow<B>, EvalError> {
        let mut domains = Vec::with_capacity(bounds.len());
        for b in bounds {
            let Some(domain) = &b.domain else {
                return Err(EvalError::unsupported(
                    "an unbounded quantifier or CHOOSE",
                    None,
                ));
            };
            domains.push(self.eval(domain, env, ctx)?);
        }
        let mut lists = Vec::with_capacity(bounds.len());
        for (b, set) in bounds.iter().zip(&domains) {
            let loc = b.domain.as_ref().and_then(|d| d.loc.as_ref());
            lists.push(elements(set).map_err(|e| EvalError::value(&e, loc))?);
        }
        let mut values = Vec::new();
        self.bind_bounds(bounds, &lists, env, &mut values, f)
    }

    fn bind_bounds<'a, B>(
        &'a self,
        bounds: &'a [Bound],
        lists: &[Cow<'_, [Value]>],
        env: &Env<'a>,
        values: &mut Vec<Value>,
        f: &mut OnBinding<'_, 'a, B>,
    ) -> Result<ControlFlow<B>, EvalError> {
        let (Some((b, rest)), Some((items, more))) = (bounds.split_first(), lists.split_first())
        else {
            return f(env, values);
        };
        if !b.tuple {
            return self.bind_params(&b.params, items, rest, more, env, values, f);
        }
        let loc = b.domain.as_ref().and_then(|d| d.loc.as_ref());
        for item in items.iter() {
            let Value::Tuple(parts) = item else {
                return Err(EvalError::eval(
                    "a tuple pattern over a set of non-tuples",
                    loc,
                ));
            };
            if parts.len() != b.params.len() {
                return Err(EvalError::eval("a tuple pattern of the wrong length", loc));
            }
            let mut inner = env.clone();
            for (&p, v) in b.params.iter().zip(parts.iter()) {
                inner = bind(&inner, p, Binding::Value(v.clone()));
                values.push(v.clone());
            }
            let flow = self.bind_bounds(rest, more, &inner, values, f);
            values.truncate(values.len() - parts.len());
            if let ControlFlow::Break(x) = flow? {
                return Ok(ControlFlow::Break(x));
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    /// The variables `params` of one bound, each over `items`, the first
    /// outermost; then the bounds after it.
    #[allow(clippy::too_many_arguments)]
    fn bind_params<'a, B>(
        &'a self,
        params: &[ParamId],
        items: &[Value],
        bounds: &'a [Bound],
        lists: &[Cow<'_, [Value]>],
        env: &Env<'a>,
        values: &mut Vec<Value>,
        f: &mut OnBinding<'_, 'a, B>,
    ) -> Result<ControlFlow<B>, EvalError> {
        let Some((&p, ps)) = params.split_first() else {
            return self.bind_bounds(bounds, lists, env, values, f);
        };
        for v in items {
            let inner = bind(env, p, Binding::Value(v.clone()));
            values.push(v.clone());
            let flow = self.bind_params(ps, items, bounds, lists, &inner, values, f);
            values.pop();
            if let ControlFlow::Break(x) = flow? {
                return Ok(ControlFlow::Break(x));
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    /// Every binding of `bounds`' variables, as [`Model::for_each_binding`],
    /// collected as environments.
    pub(crate) fn bindings<'a>(
        &'a self,
        bounds: &'a [Bound],
        env: &Env<'a>,
        ctx: Ctx<'_>,
    ) -> Result<Vec<Env<'a>>, EvalError> {
        let mut envs = Vec::new();
        let _: ControlFlow<()> = self.for_each_binding(bounds, env, ctx, &mut |inner, _| {
            envs.push(inner.clone());
            Ok(ControlFlow::Continue(()))
        })?;
        Ok(envs)
    }

    /// `[x \in S, y \in T |-> body]`, materialized.
    fn function<'a>(
        &'a self,
        bounds: &'a [Bound],
        body: &'a Expr,
        env: &Env<'a>,
        ctx: Ctx<'_>,
    ) -> Result<Value, EvalError> {
        let mut pairs = Vec::new();
        let _: ControlFlow<()> =
            self.for_each_binding(bounds, env, ctx, &mut |inner, values| {
                let key = match values {
                    [one] => one.clone(),
                    _ => Value::tuple(values.to_vec()),
                };
                pairs.push((key, self.eval(body, inner, ctx)?));
                Ok(ControlFlow::Continue(()))
            })?;
        // The keys come in TLC's order without duplicates: each domain's
        // elements are normalized, and the keys of several variables are
        // tuples in nested order, which is lexicographic, TLC's order on
        // tuples of one length. No sort is needed.
        Ok(Value::function_sorted(pairs))
    }

    /// `f[arg]` for a function value.
    pub(crate) fn select(
        &self,
        f: &Value,
        arg: &Value,
        loc: Option<&Loc>,
    ) -> Result<Value, EvalError> {
        self.select_ref(f, arg, loc).cloned()
    }

    /// `f[arg]`, borrowed from `f`.
    fn select_ref<'v>(
        &self,
        f: &'v Value,
        arg: &Value,
        loc: Option<&Loc>,
    ) -> Result<&'v Value, EvalError> {
        let missing = || {
            EvalError::eval(
                format!(
                    "attempted to apply the function {} to {}, which is not in its domain",
                    f.show(&self.symbols),
                    arg.show(&self.symbols)
                ),
                loc,
            )
        };
        match (f, arg) {
            (Value::Tuple(items), Value::Int(i)) => usize::try_from(*i)
                .ok()
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| items.get(i))
                .ok_or_else(missing),
            (Value::Record(fields), Value::Str(s)) => fields
                .iter()
                .find(|(name, _)| name == s)
                .map(|(_, v)| v)
                .ok_or_else(missing),
            (Value::Fcn(fcn), _) => {
                // In place: copying the function's pairs to look one up
                // was a fifth of the evaluator's time on bulkhead's models.
                for (k, v) in fcn.domain.iter().zip(fcn.values.iter()) {
                    if tlc_eq(k, arg).map_err(|e| EvalError::value(&e, loc))? {
                        return Ok(v);
                    }
                }
                Err(missing())
            }
            _ if f.is_function() => Err(missing()),
            _ => Err(EvalError::eval(
                format!(
                    "attempted to apply {}, which is not a function",
                    f.show(&self.symbols)
                ),
                loc,
            )),
        }
    }

    /// The value `e` names inside the state the context reads, borrowed
    /// rather than copied: a variable, or `f[x]` or `r.h` of such a value.
    /// `None` for any other expression, or a variable without a value yet
    /// (evaluated then as usual, with its error), before anything of `e`
    /// is evaluated. Reading a variable's function without copying it
    /// keeps workers from touching the reference counts of a state another
    /// thread made (BASELINE.md, "Workers, continued").
    fn place<'s>(
        &self,
        e: &Expr,
        env: &Env<'_>,
        ctx: Ctx<'s>,
    ) -> Result<Option<&'s Value>, EvalError> {
        let loc = e.loc.as_ref();
        match e.as_apply() {
            Some((OpRef::Decl(d), [], _)) => Ok(self.slots[d.index()].and_then(|slot| {
                let vars = if ctx.primed { ctx.next } else { ctx.cur };
                vars.get(slot)
            })),
            Some((OpRef::BuiltIn(BuiltIn::FcnApply), [Arg::Expr(f), Arg::Expr(x)], _)) => {
                let Some(function) = self.place(f, env, ctx)? else {
                    return Ok(None);
                };
                let argument = self.eval(x, env, ctx)?;
                self.select_ref(function, &argument, loc).map(Some)
            }
            Some((OpRef::BuiltIn(BuiltIn::RcdSelect), [Arg::Expr(r), name], _)) => {
                let Some(record) = self.place(r, env, ctx)? else {
                    return Ok(None);
                };
                let field = Value::Str(self.field(name, loc)?);
                self.select_ref(record, &field, loc).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// `f` with the value at `path` replaced by `update(old)`; an argument
    /// outside the domain leaves `f` as it is, as in TLC.
    fn except(
        &self,
        f: &Value,
        path: &[Value],
        update: &mut dyn FnMut(Value) -> Result<Value, EvalError>,
        loc: Option<&Loc>,
    ) -> Result<Value, EvalError> {
        let Some((key, rest)) = path.split_first() else {
            return update(f.clone());
        };
        // Each representation is updated in place: the domain does not
        // change, so nothing is sorted again.
        let position = |keys: &mut dyn Iterator<Item = Value>| -> Result<Option<usize>, EvalError> {
            for (i, k) in keys.enumerate() {
                if tlc_eq(&k, key).map_err(|e| EvalError::value(&e, loc))? {
                    return Ok(Some(i));
                }
            }
            Ok(None)
        };
        match f {
            Value::Tuple(items) => {
                let Some(i) = position(
                    &mut (1..=items.len())
                        .map(|i| Value::Int(i32::try_from(i).unwrap_or(i32::MAX))),
                )?
                else {
                    return Ok(f.clone());
                };
                let mut items = items.to_vec();
                items[i] = self.except(&items[i], rest, update, loc)?;
                Ok(Value::tuple(items))
            }
            Value::Record(fields) => {
                let Some(i) = position(&mut fields.iter().map(|(n, _)| Value::Str(*n)))? else {
                    return Ok(f.clone());
                };
                let mut fields = fields.to_vec();
                fields[i].1 = self.except(&fields[i].1, rest, update, loc)?;
                Ok(Value::Record(fields.into()))
            }
            Value::Fcn(fcn) => {
                let Some(i) = position(&mut fcn.domain.iter().cloned())? else {
                    return Ok(f.clone());
                };
                let mut values = fcn.values.to_vec();
                values[i] = self.except(&values[i], rest, update, loc)?;
                Ok(Value::Fcn(std::sync::Arc::new(kripke_value::Fcn {
                    domain: fcn.domain.clone(),
                    values: values.into(),
                })))
            }
            _ => Err(EvalError::eval(
                format!(
                    "EXCEPT of {}, which is not a function",
                    f.show(&self.symbols)
                ),
                loc,
            )),
        }
    }

    /// The `$Pair`'s two operands.
    fn pair<'a>(arg: &'a Arg, loc: Option<&Loc>) -> Result<(&'a Arg, &'a Arg), EvalError> {
        match arg_expr(arg)?.as_apply() {
            Some((OpRef::BuiltIn(BuiltIn::Pair), [a, b], _)) => Ok((a, b)),
            _ => Err(EvalError::eval("internal: expected a $Pair", loc)),
        }
    }

    fn field(&self, arg: &Arg, loc: Option<&Loc>) -> Result<Symbol, EvalError> {
        match &arg_expr(arg)?.kind {
            ExprKind::Str(s) => Ok(self.literals[s.index()]),
            _ => Err(EvalError::eval("internal: expected a field name", loc)),
        }
    }

    /// `f[arg]` where `f` is a function definition: its body at `arg`,
    /// without building the whole function (whose domain may be
    /// infinite, as `Seq(S)`'s is).
    fn apply_fcn_def<'a>(
        &'a self,
        d: DefId,
        arg: Value,
        env: &Env<'a>,
        ctx: Ctx<'_>,
        loc: Option<&Loc>,
    ) -> Result<Option<Value>, EvalError> {
        let body = &self.spec.def(d).body;
        let Some((
            OpRef::BuiltIn(b @ (BuiltIn::RecursiveFcnSpec | BuiltIn::NonRecursiveFcnSpec)),
            [body_arg],
            bounds,
        )) = body.as_apply()
        else {
            return Ok(None);
        };
        let (env, bounds) = match (b, bounds.split_first()) {
            (BuiltIn::RecursiveFcnSpec, Some((name, rest))) if name.params.len() == 1 => {
                (bind(env, name.params[0], Binding::FcnDef(d)), rest)
            }
            (BuiltIn::NonRecursiveFcnSpec, _) => (env.clone(), bounds),
            _ => return Ok(None),
        };
        let [bound] = bounds else { return Ok(None) };
        let [p] = bound.params.as_slice() else {
            return Ok(None);
        };
        if bound.tuple {
            return Ok(None);
        }
        let Some(domain) = &bound.domain else {
            return Ok(None);
        };
        let set = self.eval(domain, &env, ctx)?;
        if !contains(&set, &arg).map_err(|e| EvalError::value(&e, loc))? {
            return Err(EvalError::eval(
                format!(
                    "attempted to apply {} to {}, which is not in its domain",
                    self.spec.def(d).name,
                    arg.show(&self.symbols)
                ),
                loc,
            ));
        }
        let inner = bind(&env, *p, Binding::Value(arg));
        self.eval(arg_expr(body_arg)?, &inner, ctx).map(Some)
    }

    /// The function definition an expression names, if it is one applied
    /// with `[ ]`: `Sum` in `Sum[s]`.
    fn fcn_def_of(&self, e: &Expr, env: &Env<'_>) -> Option<DefId> {
        match e.as_apply()? {
            (OpRef::Def(d), [], _) if self.plain_def(d) && self.spec.def(d).params.is_empty() => {
                Some(d)
            }
            (OpRef::Param(p), [], _) => match lookup(env, Key::Param(p))? {
                Binding::FcnDef(d) => Some(*d),
                _ => None,
            },
            _ => None,
        }
    }

    fn quantifier<'a>(
        &'a self,
        bounds: &'a [Bound],
        body: &'a Arg,
        env: &Env<'a>,
        ctx: Ctx<'_>,
        exists: bool,
    ) -> Result<bool, EvalError> {
        let found = self.for_each_binding(bounds, env, ctx, &mut |inner, _| {
            Ok(if self.arg_bool(body, inner, ctx)? == exists {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            })
        })?;
        Ok(if found.is_break() { exists } else { !exists })
    }

    fn set_of(&self, items: Vec<Value>, loc: Option<&Loc>) -> Result<Value, EvalError> {
        Value::set(items).map_err(|e| EvalError::value(&e, loc))
    }

    fn elements_of<'v>(
        &self,
        set: &'v Value,
        loc: Option<&Loc>,
    ) -> Result<std::borrow::Cow<'v, [Value]>, EvalError> {
        elements(set).map_err(|e| EvalError::value(&e, loc))
    }

    #[allow(clippy::too_many_lines)]
    fn builtin<'a>(
        &'a self,
        b: BuiltIn,
        args: &'a [Arg],
        bounds: &'a [Bound],
        e: &'a Expr,
        env: &Env<'a>,
        ctx: Ctx<'_>,
    ) -> Result<Value, EvalError> {
        let loc = e.loc.as_ref();
        let value = |i: usize| -> Result<Value, EvalError> {
            let a = args
                .get(i)
                .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
            self.arg_value(a, env, ctx)
        };
        let boolean = |i: usize| -> Result<bool, EvalError> {
            let a = args
                .get(i)
                .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
            self.arg_bool(a, env, ctx)
        };
        let vexp = |r: Result<bool, kripke_value::ValueError>| {
            r.map(Value::Bool).map_err(|e| EvalError::value(&e, loc))
        };
        Ok(match b {
            BuiltIn::True => Value::TRUE,
            BuiltIn::False => Value::FALSE,
            BuiltIn::Boolean => Value::boolean(),
            BuiltIn::String => Value::lazy(LazySet::Strings),
            BuiltIn::Not => Value::Bool(!boolean(0)?),
            BuiltIn::And | BuiltIn::ConjList => {
                for i in 0..args.len() {
                    if !boolean(i)? {
                        return Ok(Value::FALSE);
                    }
                }
                Value::TRUE
            }
            BuiltIn::Or | BuiltIn::DisjList => {
                for i in 0..args.len() {
                    if boolean(i)? {
                        return Ok(Value::TRUE);
                    }
                }
                Value::FALSE
            }
            BuiltIn::Implies => Value::Bool(!boolean(0)? || boolean(1)?),
            BuiltIn::Equiv => Value::Bool(boolean(0)? == boolean(1)?),
            BuiltIn::Eq => vexp(tlc_eq(&value(0)?, &value(1)?))?,
            BuiltIn::Neq => vexp(tlc_eq(&value(0)?, &value(1)?).map(|x| !x))?,
            BuiltIn::In => vexp(contains(&value(1)?, &value(0)?))?,
            BuiltIn::NotIn => vexp(contains(&value(1)?, &value(0)?).map(|x| !x))?,
            BuiltIn::SubsetEq => {
                let (a, s) = (value(0)?, value(1)?);
                for x in self.elements_of(&a, loc)?.iter() {
                    if !contains(&s, x).map_err(|e| EvalError::value(&e, loc))? {
                        return Ok(Value::FALSE);
                    }
                }
                Value::TRUE
            }
            BuiltIn::Cup | BuiltIn::Cap | BuiltIn::SetMinus => {
                let (a, s) = (value(0)?, value(1)?);
                let left = self.elements_of(&a, loc)?.into_owned();
                let mut out = Vec::new();
                if b == BuiltIn::Cup {
                    out.extend(left);
                    out.extend(self.elements_of(&s, loc)?.iter().cloned());
                } else {
                    for x in left {
                        let inside = contains(&s, &x).map_err(|e| EvalError::value(&e, loc))?;
                        if inside == (b == BuiltIn::Cap) {
                            out.push(x);
                        }
                    }
                }
                self.set_of(out, loc)?
            }
            BuiltIn::Union => {
                let s = value(0)?;
                let mut out = Vec::new();
                for inner in self.elements_of(&s, loc)?.iter() {
                    out.extend(self.elements_of(inner, loc)?.iter().cloned());
                }
                self.set_of(out, loc)?
            }
            BuiltIn::Subset => Value::lazy(LazySet::Subset(value(0)?)),
            BuiltIn::Domain => {
                let f = value(0)?;
                match &f {
                    Value::Tuple(items) => {
                        Value::Interval(1, i32::try_from(items.len()).unwrap_or(i32::MAX))
                    }
                    _ => {
                        let pairs = f.function_pairs().ok_or_else(|| {
                            EvalError::eval(
                                format!(
                                    "DOMAIN of {}, which is not a function",
                                    f.show(&self.symbols)
                                ),
                                loc,
                            )
                        })?;
                        self.set_of(pairs.into_iter().map(|(k, _)| k).collect(), loc)?
                    }
                }
            }
            BuiltIn::Prime => {
                if ctx.primed {
                    return Err(EvalError::eval("a prime inside a prime", loc));
                }
                let a = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
                self.arg_value(
                    a,
                    env,
                    Ctx {
                        primed: true,
                        ..ctx
                    },
                )?
            }
            BuiltIn::Unchanged => {
                let a = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
                let now = self.arg_value(a, env, ctx)?;
                let then = self.arg_value(
                    a,
                    env,
                    Ctx {
                        primed: true,
                        ..ctx
                    },
                )?;
                vexp(tlc_eq(&now, &then))?
            }
            BuiltIn::SquareAct | BuiltIn::AngleAct => {
                let action = boolean(0)?;
                let a = args
                    .get(1)
                    .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
                let now = self.arg_value(a, env, ctx)?;
                let then = self.arg_value(
                    a,
                    env,
                    Ctx {
                        primed: true,
                        ..ctx
                    },
                )?;
                let unchanged = tlc_eq(&now, &then).map_err(|e| EvalError::value(&e, loc))?;
                Value::Bool(if b == BuiltIn::SquareAct {
                    action || unchanged
                } else {
                    action && !unchanged
                })
            }
            BuiltIn::BoundedExists | BuiltIn::BoundedForall => {
                let body = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing body", loc))?;
                Value::Bool(self.quantifier(bounds, body, env, ctx, b == BuiltIn::BoundedExists)?)
            }
            BuiltIn::BoundedChoose => {
                let body = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing body", loc))?;
                let [bound] = bounds else {
                    return Err(EvalError::unsupported("CHOOSE over several bounds", loc));
                };
                let chosen = self.for_each_binding(bounds, env, ctx, &mut |inner, values| {
                    Ok(if self.arg_bool(body, inner, ctx)? {
                        ControlFlow::Break(if bound.tuple {
                            Value::tuple(values.to_vec())
                        } else {
                            values.first().cloned().unwrap_or(Value::FALSE)
                        })
                    } else {
                        ControlFlow::Continue(())
                    })
                })?;
                if let ControlFlow::Break(v) = chosen {
                    return Ok(v);
                }
                return Err(EvalError::eval(
                    "attempted to compute the value of CHOOSE x \\in S : P, but no element of S satisfies P",
                    loc,
                ));
            }
            BuiltIn::SetOfAll => {
                let body = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing body", loc))?;
                let mut out = Vec::new();
                let _: ControlFlow<()> =
                    self.for_each_binding(bounds, env, ctx, &mut |inner, _| {
                        out.push(self.arg_value(body, inner, ctx)?);
                        Ok(ControlFlow::Continue(()))
                    })?;
                self.set_of(out, loc)?
            }
            BuiltIn::SubsetOf => {
                let body = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing body", loc))?;
                let [bound] = bounds else {
                    return Err(EvalError::unsupported(
                        "a set filter over several bounds",
                        loc,
                    ));
                };
                if bound.domain.is_none() {
                    return Err(EvalError::unsupported("an unbounded set filter", loc));
                }
                // The element kept is the bound's value: the element itself,
                // or the tuple of a tuple pattern's parts.
                let mut out = Vec::new();
                let _: ControlFlow<()> =
                    self.for_each_binding(bounds, env, ctx, &mut |inner, values| {
                        if self.arg_bool(body, inner, ctx)? {
                            out.push(match values {
                                [one] if !bound.tuple => one.clone(),
                                _ => Value::tuple(values.to_vec()),
                            });
                        }
                        Ok(ControlFlow::Continue(()))
                    })?;
                self.set_of(out, loc)?
            }
            BuiltIn::SetEnumerate => {
                let items = (0..args.len()).map(value).collect::<Result<Vec<_>, _>>()?;
                self.set_of(items, loc)?
            }
            BuiltIn::Tuple => {
                Value::tuple((0..args.len()).map(value).collect::<Result<Vec<_>, _>>()?)
            }
            BuiltIn::CartesianProd => Value::lazy(LazySet::Product(
                (0..args.len()).map(value).collect::<Result<_, _>>()?,
            )),
            BuiltIn::SetOfFcns => Value::lazy(LazySet::Functions {
                domain: value(0)?,
                range: value(1)?,
            }),
            BuiltIn::RcdConstructor | BuiltIn::SetOfRcds => {
                let mut fields = Vec::new();
                for a in args {
                    let (name, v) = Self::pair(a, loc)?;
                    fields.push((self.field(name, loc)?, self.arg_value(v, env, ctx)?));
                }
                if b == BuiltIn::RcdConstructor {
                    Value::record(fields).map_err(|e| EvalError::value(&e, loc))?
                } else {
                    fields.sort_by_key(|(n, _)| *n);
                    Value::lazy(LazySet::Records(fields.into()))
                }
            }
            BuiltIn::RcdSelect => {
                if let Some(v) = self.place(e, env, ctx)? {
                    return Ok(v.clone());
                }
                let record = value(0)?;
                let name = args
                    .get(1)
                    .ok_or_else(|| EvalError::eval("internal: missing field", loc))?;
                self.select(&record, &Value::Str(self.field(name, loc)?), loc)?
            }
            BuiltIn::FcnApply => {
                if let Some(v) = self.place(e, env, ctx)? {
                    return Ok(v.clone());
                }
                let f = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing function", loc))?;
                let argument = value(1)?;
                if let Some(d) = self.fcn_def_of(arg_expr(f)?, env)
                    && let Some(v) = self.apply_fcn_def(d, argument.clone(), env, ctx, loc)?
                {
                    return Ok(v);
                }
                let function = value(0)?;
                self.select(&function, &argument, loc)?
            }
            BuiltIn::FcnConstructor | BuiltIn::NonRecursiveFcnSpec => {
                let body = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing body", loc))?;
                self.function(bounds, arg_expr(body)?, env, ctx)?
            }
            BuiltIn::RecursiveFcnSpec => {
                return Err(EvalError::unsupported(
                    "a recursive function outside its definition",
                    loc,
                ));
            }
            BuiltIn::IfThenElse => {
                if boolean(0)? {
                    value(1)?
                } else {
                    value(2)?
                }
            }
            BuiltIn::Case => {
                let mut other = None;
                for a in args {
                    let (guard, v) = Self::pair(a, loc)?;
                    if matches!(&arg_expr(guard)?.kind, ExprKind::Str(s) if self.spec.string(*s) == "$Other")
                    {
                        other = Some(v);
                        continue;
                    }
                    if self.arg_bool(guard, env, ctx)? {
                        return self.arg_value(v, env, ctx);
                    }
                }
                match other {
                    Some(v) => self.arg_value(v, env, ctx)?,
                    None => {
                        return Err(EvalError::eval(
                            "CASE: no arm's guard is true and there is no OTHER",
                            loc,
                        ));
                    }
                }
            }
            BuiltIn::Except => {
                let mut f = value(0)?;
                for update in &args[1..] {
                    let (path, new) = Self::pair(update, loc)?;
                    let steps = match arg_expr(path)?.as_apply() {
                        Some((OpRef::BuiltIn(BuiltIn::Seq), steps, _)) => steps,
                        _ => return Err(EvalError::eval("internal: expected an EXCEPT path", loc)),
                    };
                    let keys = steps
                        .iter()
                        .map(|s| self.arg_value(s, env, ctx))
                        .collect::<Result<Vec<_>, _>>()?;
                    let new = arg_expr(new)?;
                    f = self.except(
                        &f,
                        &keys,
                        &mut |old| self.eval(new, &bind_at(env, old), ctx),
                        loc,
                    )?;
                }
                f
            }
            BuiltIn::Enabled => return Err(EvalError::unsupported("ENABLED", loc)),
            other => {
                return Err(EvalError::unsupported(
                    format!(
                        "{} in an expression evaluated to a value",
                        other.sany_name()
                    ),
                    loc,
                ));
            }
        })
    }
}
