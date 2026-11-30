//! Counterexamples: the states from an initial state to where the search
//! stopped, rebuilt from the trace log's fingerprints by running the
//! actions again, as TLC rebuilds a trace, and shown through `VIEW` and
//! `ALIAS`.

use kripke_eval::{EvalError, Model, State, output, set_level};
use kripke_ir::{Arg, BuiltIn, DeclId, Expr, ExprKind, OpRef};
use kripke_value::{Bump, Value, tlc_eq};

use crate::fingerprint::Fingerprint;
use crate::tracelog::{Place, ROOT, TraceLog};

use super::*;

/// The fingerprint of `state` under `VIEW`: of the value `view` gives it,
/// under `SYMMETRY` of the state TLC takes for `state`'s images.
///
/// The view is evaluated at the state's own `level`, as TLC evaluates it on
/// the state (a `VIEW` with `TLCGet("level")` tells a state from its
/// repetition a step later); the level before is restored.
pub(super) fn view_fingerprint<'v>(
    model: &Model,
    plan: &Plan<'_>,
    view: &Expr,
    state: &[Value<'v>],
    level: u64,
    arena: &'v Bump,
) -> Result<Fingerprint, EvalError> {
    let back = kripke_eval::level();
    set_level(level);
    let fp = view_value_fingerprint(model, plan, view, state, arena);
    set_level(back);
    fp
}

fn view_value_fingerprint<'v>(
    model: &Model,
    plan: &Plan<'_>,
    view: &Expr,
    state: &[Value<'v>],
    arena: &'v Bump,
) -> Result<Fingerprint, EvalError> {
    // Under SYMMETRY, the view of the state TLC takes for the state's
    // images (`Fingerprinter::least_state`).
    let least;
    let state = if plan.fingerprints.symmetric() {
        least = plan
            .fingerprints
            .least_state(state, arena)
            .map_err(|e| eval_value_error(&e))?;
        &least[..]
    } else {
        state
    };
    let value = model.value_of(view, state, None, arena)?;
    plan.fingerprints
        .of_view(model, &value, arena)
        .map_err(|e| eval_value_error(&e))
}

/// Each step's state as `alias` shows it, as TLC prints a counterexample
/// under `ALIAS`: the record it gives, a field a line, primed variables
/// reading the next step's state (the last step's own). A step whose alias is not a record or
/// fails keeps its state shown as it is.
pub(super) fn show_alias(model: &Model, alias: &Expr, steps: &mut [Step]) {
    for i in 0..steps.len() {
        let arena = Bump::new();
        // The last state is its own next, as in TLC.
        let next = steps.get(i + 1).map_or(steps[i].state, |s| s.state);
        set_level(i as u64 + 1);
        let shown = match model.value_of(alias, steps[i].state, Some(next), &arena) {
            // A record of one field without the conjunction, as TLC
            // prints a state of one variable.
            Ok(Value::Record([(name, v)])) => {
                format!("{} = {}", model.symbols().text(*name), model.show_value(v))
            }
            Ok(Value::Record(fields)) => fields
                .iter()
                .map(|(name, v)| {
                    format!(
                        "/\\ {} = {}",
                        model.symbols().text(*name),
                        model.show_value(v)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            _ => continue,
        };
        steps[i].alias = Some(shown);
    }
}

/// The fingerprints from an initial state to the recorded state `at`,
/// following each entry's parent in `log`. A parent is always written
/// before its child, so one that is not ends the chain: a damaged log
/// (a checkpoint's past its digest) cannot make it go round for ever.
pub(crate) fn chain(log: &TraceLog, at: Option<Place>) -> Vec<Fingerprint> {
    let mut chain = Vec::new();
    let mut cursor = at;
    while let Some(i) = cursor {
        let Some((fp, parent)) = log.get(i) else {
            break;
        };
        chain.push(fp);
        cursor = (parent != ROOT && parent < i).then_some(parent);
    }
    chain.reverse();
    chain
}

/// Which of TLC's printers a trace goes through: they differ under
/// `-difftrace`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Printed {
    /// A search's counterexample, or a goal's trace: its last state in
    /// full.
    Search,
    /// A liveness lasso: every state in full.
    Lasso,
    /// A simulation's trace: its last state only as it changed too.
    Simulation,
}

/// Each step's state as TLC prints it: through `ALIAS` when there is one;
/// otherwise under `-difftrace` (TLC 2026.02.28) only the variables
/// changed since the step before, but for the first state and a search's
/// last, and under `-view` through `VIEW`.
pub(super) fn show(model: &Model, plan: &Plan<'_>, steps: &mut [Step], printed: Printed) {
    // Under `-userFile`, the rebuild's output goes to the file, in order.
    if output::to_user_sink() {
        release(steps);
    }
    if let Some(alias) = plan.alias {
        show_alias(model, alias, steps);
        return;
    }
    let view = plan.view.filter(|_| plan.shown.view);
    let n = steps.len();
    for i in 0..n {
        let diffed = plan.shown.diff
            && printed != Printed::Lasso
            && i > 0
            && (i + 1 < n || printed == Printed::Simulation);
        if diffed {
            steps[i].alias = Some(changed(model, steps[i - 1].state, steps[i].state));
        } else if let Some(view) = view
            && let Some((text, bare)) = view_text(model, view, steps[i].state, i as u64 + 1)
        {
            steps[i].alias = Some(text);
            steps[i].bare = bare;
        }
    }
}

/// The variables of `state` whose values differ from `before`'s, as a
/// state is printed.
fn changed(model: &Model, before: &[Value<'_>], state: &[Value<'_>]) -> String {
    let arena = Bump::new();
    let lines: Vec<(DeclId, String)> = model
        .variables()
        .iter()
        .zip(before.iter().zip(state))
        .filter(|(_, (a, b))| !tlc_eq(a, b, &arena).unwrap_or(false))
        .map(|(&v, (_, b))| (v, model.show_value(b)))
        .collect();
    state_lines(model, &lines)
}

/// Variables and their values as TLC prints a state: `/\ v = value` a
/// line, without the conjunction for a specification of one variable.
fn state_lines(model: &Model, lines: &[(DeclId, String)]) -> String {
    let one = model.variables().len() == 1;
    lines
        .iter()
        .map(|(v, value)| {
            let name = &model.spec().decl(*v).name;
            if one {
                format!("{name} = {value}")
            } else {
                format!("/\\ {name} = {value}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `state` through `VIEW` at its `level`, as TLC prints it under `-view`:
/// a tuple of distinct variables as a state of those variables, named in
/// declaration order and given the tuple's values in its order (TLC
/// 2026.02.28 prints `<<z, x>>` as `x` with `z`'s value); any other view
/// as its value, `bare`. `None` when the view fails.
fn view_text(
    model: &Model,
    view: &Expr,
    state: &[Value<'_>],
    level: u64,
) -> Option<(String, bool)> {
    let arena = Bump::new();
    let back = kripke_eval::level();
    set_level(level);
    let value = model.value_of(view, state, None, &arena);
    set_level(back);
    let value = value.ok()?;
    if let (Some(mut vars), Value::Tuple(items)) = (view_variables(model, view), value) {
        vars.sort_by_key(|v| model.variables().iter().position(|w| w == v));
        let lines: Vec<(DeclId, String)> = vars
            .into_iter()
            .zip(items.iter())
            .map(|(v, item)| (v, model.show_value(item)))
            .collect();
        return Some((state_lines(model, &lines), false));
    }
    Some((model.show_value(&value), true))
}

/// The variables of a view written as a tuple of distinct state
/// variables, in the tuple's order.
fn view_variables(model: &Model, view: &Expr) -> Option<Vec<DeclId>> {
    let ExprKind::Apply {
        op: OpRef::BuiltIn(BuiltIn::Tuple),
        args,
        ..
    } = &view.kind
    else {
        return None;
    };
    let mut vars = Vec::with_capacity(args.len());
    for arg in args {
        let Arg::Expr(Expr {
            kind:
                ExprKind::Apply {
                    op: OpRef::Decl(d),
                    args: inner,
                    ..
                },
            ..
        }) = arg
        else {
            return None;
        };
        if !inner.is_empty() || !model.variables().contains(d) || vars.contains(d) {
            return None;
        }
        vars.push(*d);
    }
    (!vars.is_empty()).then_some(vars)
}

/// Prints the `Print` output kept in `steps` now, for a trace whose
/// output is not printed in TLC's order.
pub(super) fn release(steps: &mut [Step]) {
    for step in steps {
        output::print_all(&step.printed);
        step.printed.clear();
    }
}

impl Search<'_, '_, '_> {
    /// The states from an initial state to the recorded state `at`, then
    /// `then`, rebuilt by running the actions again and matching
    /// fingerprints, as TLC rebuilds a trace.
    pub(super) fn trace(&self, at: Option<Place>, then: Option<State>) -> Vec<Step> {
        let chain = chain(&self.log, at);
        let mut steps = self.steps_of(&chain);
        if let Some(last) = then {
            let (label, printed) = output::captured(|| {
                steps.last().and_then(|prev| {
                    let depth = steps.len() as u64 + 1;
                    let want = self.fingerprint_of(last, depth);
                    self.successor(prev.state, |s| self.fingerprint_of(s, depth) == want)
                        .map(|s| s.label)
                })
            });
            let label = label.unwrap_or_else(|| {
                if steps.is_empty() {
                    "<Initial predicate>".to_owned()
                } else {
                    "<?>".to_owned()
                }
            });
            steps.push(Step {
                label,
                state: last,
                alias: None,
                printed,
                bare: false,
            });
        }
        steps
    }

    /// A state's fingerprint at depth `level`, as the search took it.
    pub(super) fn fingerprint_of(&self, s: &[Value<'_>], level: u64) -> Option<Fingerprint> {
        let scratch = Bump::new();
        match self.plan.view {
            Some(view) => view_fingerprint(self.model, self.plan, view, s, level, &scratch).ok(),
            None => self.plan.fingerprints.of(self.model, s, &scratch).ok(),
        }
    }

    /// The states whose fingerprints are `chain`, an initial state then a
    /// successor of each, rebuilt by running the actions again, as TLC
    /// rebuilds a trace; as far as they are found.
    pub(super) fn steps_of(&self, chain: &[Fingerprint]) -> Vec<Step> {
        let arena = Bump::new();
        let fp_of = |s: &[Value<'_>], level: u64| self.fingerprint_of(s, level);
        let mut steps: Vec<Step> = Vec::new();
        for (i, target) in chain.iter().enumerate() {
            // The actions run again as in the search, at the depth of the
            // state they leave.
            set_level(i as u64);
            let (found, printed) = output::captured(|| {
                if i == 0 {
                    let mut hit = None;
                    let _ = self.model.init_states(&self.plan.init, &arena, &mut |s| {
                        if hit.is_none() && fp_of(s, 1) == Some(*target) {
                            hit = Some(Step {
                                label: "<Initial predicate>".to_owned(),
                                state: self.model.keep(s),
                                alias: None,
                                printed: Vec::new(),
                                bare: false,
                            });
                        }
                        Ok(())
                    });
                    hit
                } else {
                    steps.last().and_then(|prev| {
                        self.successor(prev.state, |s| fp_of(s, i as u64 + 1) == Some(*target))
                    })
                }
            });
            match found {
                Some(step) => steps.push(Step { printed, ..step }),
                None => {
                    output::print_all(&printed);
                    return steps;
                }
            }
        }
        steps
    }

    /// A successor not completely specified, as TLC reports it: with the
    /// label of the action that made it, the first in TLC's order that
    /// leaves a variable without a value from the trace's last state.
    /// What `Print` printed in finding it, which TLC prints before it.
    pub(super) fn label_unspecified(&self, verdict: &mut Verdict) -> Vec<String> {
        let Verdict::Error(EvalError::NotSpecified {
            which: "Successor",
            action,
            ..
        }) = verdict
        else {
            return Vec::new();
        };
        let Some(from) = self.out.trace.last().map(|s| s.state) else {
            return Vec::new();
        };
        set_level(self.out.trace.len() as u64);
        let (found, printed) = output::captured(|| {
            self.plan.actions.iter().find_map(|a| {
                let arena = Bump::new();
                let made = self.model.action_states(a, from, &arena, &mut |_| Ok(()));
                matches!(made, Err(EvalError::NotSpecified { .. })).then(|| a.trace_label())
            })
        });
        *action = found;
        printed
    }

    /// Where the rebuilt trace's `Print` output goes, as TLC prints it
    /// ([`Outcome::trace_head`], [`Outcome::trace_after`]): `step` when
    /// the trace ends at a step rather than a state, `unspecified` the
    /// output of finding a successor not completely specified.
    pub(super) fn rebuild_order(&mut self, step: bool, unspecified: Vec<String>) {
        let trace = &self.out.trace;
        let n = trace.len();
        let all = || -> Vec<String> { trace.iter().flat_map(|s| s.printed.clone()).collect() };
        let last = || trace.last().map(|s| s.printed.clone()).unwrap_or_default();
        // A trace that ends at a step: a violation or error of an
        // invariant or action property in a successor, or an error in a
        // successor's constraint.
        let step = step
            || matches!(
                (&self.out.verdict, &self.out.error_in),
                (
                    Verdict::InvariantViolated(_) | Verdict::ActionPropertyViolated(_),
                    _
                ) | (
                    Verdict::Error(_),
                    Some(ErrorIn::Invariant { initial: false, .. } | ErrorIn::ActionProperty(_))
                )
            );
        let mut head = if step {
            n.saturating_sub(2)
        } else {
            n.saturating_sub(1)
        };
        let after = match (&self.out.verdict, &self.out.error_in) {
            // At an initial state TLC rebuilds nothing.
            (Verdict::InvariantViolatedInitial(_) | Verdict::PropertyViolatedInitial(_), _)
            | (
                Verdict::Error(_),
                Some(ErrorIn::Invariant { initial: true, .. } | ErrorIn::InitialConstraint),
            ) => {
                for s in &mut self.out.trace {
                    s.printed.clear();
                }
                self.out.trace_head = 0;
                self.out.trace_after = Vec::new();
                return;
            }
            (
                Verdict::InvariantViolated(_)
                | Verdict::ActionPropertyViolated(_)
                | Verdict::Deadlock,
                _,
            ) => all(),
            (
                Verdict::Error(EvalError::NotSpecified {
                    which: "Successor", ..
                }),
                _,
            ) => unspecified,
            // An error in the next-state action: TLC runs the trace again,
            // then the action that failed, for the error's positions.
            (Verdict::Error(_), Some(ErrorIn::Next { .. })) if !step => {
                let mut again = all();
                if let Some(from) = trace.last().map(|s| s.state) {
                    again.extend(self.failing_again(from, n));
                }
                again
            }
            (
                Verdict::Error(_),
                Some(
                    ErrorIn::Next { .. }
                    | ErrorIn::Invariant { initial: false, .. }
                    | ErrorIn::ActionProperty(_),
                ),
            ) => last(),
            // Elsewhere TLC's order is not followed: the whole output
            // now, before the report.
            _ => {
                head = 0;
                release(&mut self.out.trace);
                Vec::new()
            }
        };
        self.out.trace_head = head;
        self.out.trace_after = after;
    }

    /// What `Print` prints when the actions run again from `from`, the
    /// trace's last state at depth `depth`, up to the first that fails.
    fn failing_again(&self, from: State, depth: usize) -> Vec<String> {
        set_level(depth as u64);
        let ((), printed) = output::captured(|| {
            for action in &self.plan.actions {
                let arena = Bump::new();
                if self
                    .model
                    .action_states(action, from, &arena, &mut |_| Ok(()))
                    .is_err()
                {
                    break;
                }
            }
        });
        printed
    }

    /// The first successor of `from`, by action, that `matches`.
    pub(super) fn successor(
        &self,
        from: State,
        matches: impl Fn(&[Value<'_>]) -> bool,
    ) -> Option<Step> {
        for action in &self.plan.actions {
            let arena = Bump::new();
            let mut hit = None;
            let _ = self.model.action_states(action, from, &arena, &mut |t| {
                if hit.is_none() && matches(t) {
                    hit = Some(self.model.keep(t));
                }
                Ok(())
            });
            if let Some(state) = hit {
                return Some(Step {
                    label: action.trace_label(),
                    state,
                    alias: None,
                    printed: Vec::new(),
                    bare: false,
                });
            }
        }
        None
    }
}
