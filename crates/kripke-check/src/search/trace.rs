//! Counterexamples: the states from an initial state to where the search
//! stopped, rebuilt from the trace log's fingerprints by running the
//! actions again, as TLC rebuilds a trace, and shown through `VIEW` and
//! `ALIAS`.

use kripke_eval::{EvalError, Model, State, set_level};
use kripke_ir::Expr;
use kripke_value::{Bump, Value};

use crate::fingerprint::Fingerprint;
use crate::tracelog::{Place, ROOT};

use super::*;

/// The fingerprint of `state` under `VIEW`: of the value `view` gives it,
/// under `SYMMETRY` of the state TLC takes for `state`'s images.
pub(super) fn view_fingerprint<'v>(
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

impl Search<'_, '_, '_> {
    /// The states from an initial state to the recorded state `at`, then
    /// `then`, rebuilt by running the actions again and matching
    /// fingerprints, as TLC rebuilds a trace.
    pub(super) fn trace(&self, at: Option<Place>, then: Option<State>) -> Vec<Step> {
        let mut chain = Vec::new();
        let mut cursor = at;
        while let Some(i) = cursor {
            let Some((fp, parent)) = self.log.get(i) else {
                break;
            };
            chain.push(fp);
            cursor = (parent != ROOT).then_some(parent);
        }
        chain.reverse();
        let mut steps = self.steps_of(&chain);
        if let Some(last) = then {
            let label = steps
                .last()
                .and_then(|prev| {
                    let want = self.fingerprint_of(last);
                    self.successor(prev.state, |s| self.fingerprint_of(s) == want)
                        .map(|s| s.label)
                })
                .unwrap_or_else(|| {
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
            });
        }
        steps
    }

    /// A state's fingerprint, as the search took it.
    pub(super) fn fingerprint_of(&self, s: &[Value<'_>]) -> Option<Fingerprint> {
        let scratch = Bump::new();
        match self.plan.view {
            Some(view) => view_fingerprint(self.model, self.plan, view, s, &scratch).ok(),
            None => self.plan.fingerprints.of(self.model, s, &scratch).ok(),
        }
    }

    /// The states whose fingerprints are `chain`, an initial state then a
    /// successor of each, rebuilt by running the actions again, as TLC
    /// rebuilds a trace; as far as they are found.
    pub(super) fn steps_of(&self, chain: &[Fingerprint]) -> Vec<Step> {
        let arena = Bump::new();
        let fp_of = |s: &[Value<'_>]| {
            let scratch = Bump::new();
            match self.plan.view {
                Some(view) => view_fingerprint(self.model, self.plan, view, s, &scratch).ok(),
                None => self.plan.fingerprints.of(self.model, s, &scratch).ok(),
            }
        };
        let mut steps: Vec<Step> = Vec::new();
        for (i, target) in chain.iter().enumerate() {
            // The actions run again as in the search, at the depth of the
            // state they leave.
            set_level(i as u64);
            let found = if i == 0 {
                let mut hit = None;
                let _ = self.model.init_states(&self.plan.init, &arena, &mut |s| {
                    if hit.is_none() && fp_of(s) == Some(*target) {
                        hit = Some(Step {
                            label: "<Initial predicate>".to_owned(),
                            state: self.model.keep(s),
                            alias: None,
                        });
                    }
                    Ok(())
                });
                hit
            } else {
                steps
                    .last()
                    .and_then(|prev| self.successor(prev.state, |s| fp_of(s) == Some(*target)))
            };
            match found {
                Some(step) => steps.push(step),
                None => return steps,
            }
        }
        steps
    }

    /// A successor not completely specified, as TLC reports it: with the
    /// label of the action that made it, the first in TLC's order that
    /// leaves a variable without a value from the trace's last state.
    pub(super) fn label_unspecified(&self, verdict: &mut Verdict) {
        let Verdict::Error(EvalError::NotSpecified {
            which: "Successor",
            action,
            ..
        }) = verdict
        else {
            return;
        };
        let Some(from) = self.out.trace.last().map(|s| s.state) else {
            return;
        };
        set_level(self.out.trace.len() as u64);
        *action = self.plan.actions.iter().find_map(|a| {
            let arena = Bump::new();
            let made = self.model.action_states(a, from, &arena, &mut |_| Ok(()));
            matches!(made, Err(EvalError::NotSpecified { .. })).then(|| a.trace_label())
        });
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
                });
            }
        }
        None
    }
}
