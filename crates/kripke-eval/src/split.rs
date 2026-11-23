//! The next-state relation split into actions, as TLC splits it
//! (`Tool.getActions`): each disjunct, each element of an `\E` over a
//! constant set, and the body of each definition applied, until an
//! expression that is none of these. Each action is named after the
//! innermost definition it came from, with its arguments' values
//! (`GoAloneUnanswered(A)`), and located at that definition's body; a
//! trace labels each step with the action that took it.

use kripke_ir::{Arg, BuiltIn, Expr, ExprKind, Loc, OpRef};

use crate::error::EvalError;
use crate::eval::{Binding, Ctx, Env, lookup_binding};
use crate::model::{Model, State};

/// One action of the next-state relation.
#[derive(Debug, Clone)]
pub struct Action<'a> {
    pub(crate) expr: &'a Expr,
    pub(crate) env: Env<'a>,
    /// TLC's name for it: a definition with its arguments.
    pub label: String,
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
    /// The actions of `next`, in TLC's order.
    ///
    /// # Errors
    ///
    /// The errors of evaluating an argument for a label.
    pub fn split<'a>(&'a self, next: &'a Expr) -> Result<Vec<Action<'a>>, EvalError> {
        let mut out = Vec::new();
        self.split_into(next, &None, "Next".to_owned(), next.loc.clone(), &mut out)?;
        Ok(out)
    }

    fn split_into<'a>(
        &'a self,
        e: &'a Expr,
        env: &Env<'a>,
        label: String,
        loc: Option<Loc>,
        out: &mut Vec<Action<'a>>,
    ) -> Result<(), EvalError> {
        match &e.kind {
            ExprKind::Apply {
                op: OpRef::BuiltIn(BuiltIn::Or | BuiltIn::DisjList),
                args,
                ..
            } => {
                for a in args {
                    if let Arg::Expr(a) = a {
                        self.split_into(a, env, label.clone(), loc.clone(), out)?;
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
                    && let Ok(envs) = self.bindings(bounds, env, Ctx::CONSTANT)
                {
                    for inner in envs {
                        self.split_into(body, &inner, label.clone(), loc.clone(), out)?;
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
                let inner =
                    self.bind_args(&def.params, args, env, Ctx::CONSTANT, e.loc.as_ref())?;
                let mut name = def.name.clone();
                if !def.params.is_empty() {
                    let shown: Vec<String> = def
                        .params
                        .iter()
                        .zip(args)
                        .map(|(&p, a)| match lookup_binding(&inner, p) {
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
                    name = format!("{name}({})", shown.join(", "));
                }
                return self.split_into(&def.body, &inner, name, def.body.loc.clone(), out);
            }
            _ => {}
        }
        out.push(Action {
            expr: e,
            env: env.clone(),
            label,
            loc,
        });
        Ok(())
    }

    /// Calls `found` with each successor of `state` under one action.
    ///
    /// # Errors
    ///
    /// As [`Model::next_states`].
    pub fn action_states(
        &self,
        action: &Action<'_>,
        state: &[kripke_value::Value],
        found: &mut dyn FnMut(State) -> Result<(), EvalError>,
    ) -> Result<(), EvalError> {
        self.walk_next(action.expr, &action.env, state, found)
    }

    /// Calls `found` with each successor of `state` under each of
    /// `actions` in turn, as [`Model::action_states`] for each; one buffer
    /// for the variables' values serves them all.
    ///
    /// # Errors
    ///
    /// As [`Model::next_states`]; the first error stops the walk.
    pub fn all_action_states(
        &self,
        actions: &[Action<'_>],
        state: &[kripke_value::Value],
        found: &mut dyn FnMut(State) -> Result<(), EvalError>,
    ) -> Result<(), EvalError> {
        let mut part = vec![None; self.variables.len()];
        for action in actions {
            self.walk_next_in(action.expr, &action.env, state, &mut part, found)?;
        }
        Ok(())
    }
}
