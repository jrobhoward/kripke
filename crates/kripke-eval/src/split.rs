//! The next-state relation split into actions, as TLC splits it
//! (`Tool.getActions`): each disjunct, each element of an `\E` over a
//! constant set, and the body of each definition applied, until an
//! expression that is none of these. Each action is named after the
//! innermost definition it came from, with its arguments' values
//! (`GoAloneUnanswered(A)`), and located at that definition's body; a
//! definition applied to an argument that is not a constant is one action,
//! named after it and located at the application, as TLC takes it. A
//! trace labels each step with the action that took it.

use kripke_ir::{Arg, BuiltIn, Expr, ExprKind, Level, Loc, OpRef};
use kripke_value::Bump;

use crate::error::{EvalError, Fail};
use crate::eval::{Binding, Ctx, Env, Frames, Link};
use crate::model::Model;

/// One action of the next-state relation.
#[derive(Debug, Clone)]
pub struct Action<'a> {
    pub(crate) expr: &'a Expr,
    /// The frames of the environment it was split in, and the innermost
    /// one's index plus one; their values are in the model's arena.
    pub(crate) links: Vec<Link<'a, 'static>>,
    pub(crate) top: u32,
    /// TLC's name for it: a definition with its arguments.
    pub label: String,
    /// The parameters of the definition it is named after, each with its
    /// value as TLC prints it (TLC's `context` of the action).
    pub params: Vec<(String, String)>,
    /// The definition's body, where TLC locates the action.
    pub loc: Option<Loc>,
}

impl Action<'_> {
    /// The label TLC prints before a state of a trace:
    /// `<Name(args) line 1, col 1 to line 2, col 9 of module M>`.
    #[must_use]
    pub fn trace_label(&self) -> String {
        match &self.loc {
            Some(loc) => format!("<{} {loc}>", self.label),
            None => format!("<{}>", self.label),
        }
    }
}

impl Model {
    /// The actions of `next`, in TLC's order; `name` labels one that is
    /// `next` whole (the configuration's `NEXT`, else `Next`).
    ///
    /// # Errors
    ///
    /// The errors of evaluating an argument for a label.
    pub fn split<'a>(&'a self, next: &'a Expr, name: &str) -> Result<Vec<Action<'a>>, EvalError> {
        let mut out = Vec::new();
        let arena = Bump::new();
        let frames = Frames::new(&arena);
        self.split_into(
            next,
            Env::new(&frames, 0),
            (name.to_owned(), Vec::new()),
            next.loc.clone(),
            &mut out,
        )
        .map_err(|e| *e)?;
        Ok(out)
    }

    /// The frames of `env`, their values copied into the model's arena,
    /// to evaluate in that environment after it is gone: a split action,
    /// a liveness predicate.
    pub(crate) fn kept_links<'a>(&self, env: Env<'_, 'a, '_>) -> Vec<Link<'a, 'static>> {
        env.frames
            .links(env.top)
            .into_iter()
            .map(|link| Link {
                binding: match link.binding {
                    Binding::Value(v) => Binding::Value(self.keep_value(&v)),
                    Binding::Thunk(e, top) => Binding::Thunk(e, top),
                    Binding::Op(op) => Binding::Op(op),
                    Binding::FcnDef(d) => Binding::FcnDef(d),
                },
                key: link.key,
                next: link.next,
            })
            .collect()
    }

    fn split_into<'a>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, '_>,
        named: (String, Vec<(String, String)>),
        loc: Option<Loc>,
        out: &mut Vec<Action<'a>>,
    ) -> Result<(), Fail> {
        match &e.kind {
            // An instance's action: split under its substitutions, which
            // the split actions keep in their frames.
            ExprKind::SubstIn { substs, body } => {
                let inner = Self::substitute(substs, env);
                return self.split_into(body, inner, named, loc, out);
            }
            // As TLC: split through a `LET`, its definitions bound in the
            // frames the actions keep, located at its body.
            ExprKind::Let { defs, body } => {
                let inner = self.bind_lets(defs, env);
                let at = body.loc.clone().or_else(|| loc.clone());
                return self.split_into(body, inner, named, at, out);
            }
            ExprKind::Apply {
                op: OpRef::BuiltIn(BuiltIn::Or | BuiltIn::DisjList),
                args,
                ..
            } => {
                // Each disjunct its own action, labeled by where it is
                // written under the definition's name, as TLC labels it.
                for a in args {
                    if let Arg::Expr(a) = a {
                        let at = a.loc.clone().or_else(|| loc.clone());
                        self.split_into(a, env, named.clone(), at, out)?;
                    }
                }
                return Ok(());
            }
            ExprKind::Apply {
                op: OpRef::BuiltIn(BuiltIn::BoundedExists),
                args,
                bounds,
            } => {
                // Split only over a domain known without a state, as TLC.
                if let [Arg::Expr(body)] = args.as_slice()
                    && let Ok(envs) = self.bindings_first_fastest(bounds, env, Ctx::CONSTANT)
                {
                    let at = body.loc.clone().or_else(|| loc.clone());
                    for inner in envs {
                        self.split_into(body, inner, named.clone(), at.clone(), out)?;
                    }
                    return Ok(());
                }
            }
            ExprKind::Apply {
                op: OpRef::Def(d),
                args,
                ..
            } if self.plain_def(*d) && !(args.is_empty() && self.precomputed[d.index()]) => {
                let def = self.spec.def(*d);
                // An argument that is not a constant (`Step(s, x)`): TLC
                // takes the application whole, an action named after the
                // operator at the application's place, rather than its body.
                if args.iter().any(
                    |a| matches!(a, Arg::Expr(x) if x.level.is_some_and(|l| l > Level::Constant)),
                ) {
                    let links = self.kept_links(env);
                    out.push(Action {
                        expr: e,
                        links,
                        top: env.top,
                        label: def.name.clone(),
                        params: Vec::new(),
                        loc: e.loc.clone(),
                    });
                    return Ok(());
                }
                let inner =
                    self.bind_args(&def.params, args, env, Ctx::CONSTANT, e.loc.as_ref())?;
                let mut name = def.name.clone();
                let mut params = Vec::new();
                if !def.params.is_empty() {
                    let shown: Vec<String> = def
                        .params
                        .iter()
                        .zip(args)
                        .map(|(&p, a)| match inner.lookup_binding(p) {
                            Some(Binding::Value(v)) => v.show(&self.symbols).to_string(),
                            _ => match a {
                                Arg::Expr(x) => self.spec.show(x).to_string(),
                                Arg::Op { op, .. } => match op {
                                    OpRef::Def(o) => self.spec.def(*o).name.clone(),
                                    _ => "_".to_owned(),
                                },
                            },
                        })
                        .collect();
                    // TLC's separator: a comma alone (`JugToJug("j2","j1")`).
                    name = format!("{name}({})", shown.join(","));
                    params = def
                        .params
                        .iter()
                        .map(|&p| self.spec.param(p).name.clone())
                        .zip(shown)
                        .collect();
                }
                return self.split_into(
                    &def.body,
                    inner,
                    (name, params),
                    def.body.loc.clone(),
                    out,
                );
            }
            _ => {}
        }
        let links = self.kept_links(env);
        let (label, params) = named;
        out.push(Action {
            expr: e,
            links,
            top: env.top,
            label,
            params,
            loc,
        });
        Ok(())
    }
}
