//! The next-state relation split into actions, as TLC splits it
//! (`Tool.getActions`): each disjunct, each element of an `\E` over a
//! constant set, and the body of each definition applied, until an
//! expression that is none of these. Each action is named after the
//! innermost definition it came from, with its arguments' values
//! (`GoAloneUnanswered(A)`), and located at that definition's body; a
//! definition applied to an argument that is not a constant is one action,
//! named after it and located at the application, as TLC takes it. A
//! trace labels each step with the action that took it.

use kripke_ir::{Arg, BuiltIn, DefId, Expr, ExprKind, Level, Loc, OpRef};
use kripke_value::Bump;

use crate::error::{EvalError, Fail};
use crate::eval::{Binding, Ctx, Env, Frames, Link};
use crate::model::{Model, Override};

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

/// What names the actions split from an expression: TLC's name with its
/// arguments, the parameters, and whether a definition gave the name.
#[derive(Clone)]
struct Named {
    label: String,
    params: Vec<(String, String)>,
    by_def: bool,
}

impl Model {
    /// The actions of `next`, in TLC's order; `name`, the configuration's
    /// `NEXT`, labels one that is `next` whole. Without it such an action
    /// is TLC's unnamed one, `Action` (a `SPECIFICATION`'s `[][x' = x +
    /// 1]_x`).
    ///
    /// # Errors
    ///
    /// The errors of evaluating an argument for a label.
    pub fn split<'a>(
        &'a self,
        next: &'a Expr,
        name: Option<&str>,
    ) -> Result<Vec<Action<'a>>, EvalError> {
        let mut out = Vec::new();
        let arena = Bump::new();
        let frames = Frames::new(&arena);
        // Named by a definition, as TLC's action is by the `NEXT` it is
        // given and not by a `SPECIFICATION`'s next-state relation.
        let named = Named {
            label: name.unwrap_or("Action").to_owned(),
            params: Vec::new(),
            by_def: name.is_some(),
        };
        self.split_into(
            next,
            Env::new(&frames, 0),
            named,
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

    /// The definition an application is split through: its own, or the
    /// one the configuration puts in its place (`Next <- ReDefNext`), as
    /// TLC follows it; `None` for one that is not split (an operator of a
    /// standard module, a value from the configuration, a constant
    /// definition evaluated once).
    fn split_target(&self, d: DefId, args: &[Arg]) -> Option<DefId> {
        let d = match self.overrides[d.index()] {
            Some(Override::Def(o)) => o,
            Some(_) => return None,
            None => d,
        };
        (self.plain_def(d) && !(args.is_empty() && self.precomputed[d.index()])).then_some(d)
    }

    /// The actions of definition `d` applied to `args` (written as `e`):
    /// split through its body with its parameters bound, named after it
    /// with its arguments' values.
    fn split_def<'a>(
        &'a self,
        d: DefId,
        args: &'a [Arg],
        e: &'a Expr,
        env: Env<'_, 'a, '_>,
        out: &mut Vec<Action<'a>>,
    ) -> Result<(), Fail> {
        let def = self.spec.def(d);
        // An argument that is not a constant (`Step(s, x)`): TLC
        // takes the application whole, an action named after the
        // operator at the application's place, rather than its body.
        if args
            .iter()
            .any(|a| matches!(a, Arg::Expr(x) if x.level.is_some_and(|l| l > Level::Constant)))
        {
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
        let inner = self.bind_args(&def.params, args, env, Ctx::CONSTANT, e.loc.as_ref())?;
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
        let named = Named {
            label: name,
            params,
            by_def: true,
        };
        self.split_into(&def.body, inner, named, def.body.loc.clone(), out)
    }

    fn split_into<'a>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, '_>,
        named: Named,
        loc: Option<Loc>,
        out: &mut Vec<Action<'a>>,
    ) -> Result<(), Fail> {
        match &e.kind {
            // An instance's action under substitutions is one action, not
            // split, as TLC takes it (`Tool.getActions`): named after the
            // definition it came through, else `Action`, and located at
            // the instance. Without substitutions it is split.
            ExprKind::SubstIn { substs, body } if substs.is_empty() => {
                return self.split_into(body, env, named, loc, out);
            }
            ExprKind::SubstIn { .. } => {
                let links = self.kept_links(env);
                let (label, params) = if named.by_def {
                    (named.label, named.params)
                } else {
                    ("Action".to_owned(), Vec::new())
                };
                out.push(Action {
                    expr: e,
                    links,
                    top: env.top,
                    label,
                    params,
                    loc: e.loc.clone().or(loc),
                });
                return Ok(());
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
            } if self.split_target(*d, args).is_some() => {
                let d = self.split_target(*d, args).unwrap_or(*d);
                return self.split_def(d, args, e, env, out);
            }
            _ => {}
        }
        let links = self.kept_links(env);
        let Named { label, params, .. } = named;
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
