//! Breadth-first search with one worker, as TLC's `ModelChecker`.
//!
//! For each successor, in TLC's order (`ModelChecker.doNext`): the
//! constraints decide whether it is in the model; a new state in the
//! model is counted and recorded; a new state, or one outside the model,
//! has its invariants checked; every step has its action properties
//! checked; and only new states in the model are queued. The trace log
//! keeps a fingerprint and a parent per state, and a counterexample is
//! rebuilt by running the actions again from an initial state, as TLC
//! rebuilds its traces.

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use kripke_cfg::Config;
use kripke_eval::{Action, EvalError, Model, State};
use kripke_ir::{Arg, BuiltIn, Expr, OpRef};
use kripke_value::{Value, elements};
use thiserror::Error;

use crate::fingerprint::{Fingerprint, Fingerprinter};

/// How to check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Report deadlocks (TLC's default; `-deadlock` turns it off).
    pub check_deadlock: bool,
    /// The fingerprint seed (`-fp`).
    pub fp_seed: u64,
    /// How often to report progress.
    pub progress_every: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            check_deadlock: true,
            fp_seed: 0,
            progress_every: Duration::from_secs(60),
        }
    }
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Verdict {
    /// Every reachable state checked; nothing violated.
    Pass,
    /// An assumption is false; its location.
    AssumptionFalse(String),
    /// An invariant violated by an initial state.
    InvariantViolatedInitial(String),
    /// An invariant violated by a reachable state.
    InvariantViolated(String),
    /// A `[][A]_v` property violated by a step.
    ActionPropertyViolated(String),
    /// A reachable state without successors.
    Deadlock,
    /// An evaluation error, with the trace to the state it happened in.
    Error(EvalError),
}

/// One state of a counterexample and how it was reached.
#[derive(Debug, Clone)]
pub struct Step {
    /// `<Initial predicate>` or the action's label.
    pub label: String,
    /// The state.
    pub state: State,
}

/// What a run found.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// How it ended.
    pub verdict: Verdict,
    /// Distinct initial states.
    pub initial: u64,
    /// States generated (initial states included).
    pub generated: u64,
    /// Distinct states found.
    pub distinct: u64,
    /// States left on the queue.
    pub left: u64,
    /// The depth of the search.
    pub depth: u64,
    /// The counterexample, when the verdict has one.
    pub trace: Vec<Step>,
    /// The optimistic estimate of a fingerprint collision.
    pub collision: f64,
}

/// A progress report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// The depth reached.
    pub level: u64,
    /// States generated so far.
    pub generated: u64,
    /// Distinct states so far.
    pub distinct: u64,
    /// States on the queue.
    pub left: u64,
}

/// Something that happened during a run, for its messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// The initial states are computed: this many distinct.
    InitialStates(u64),
    /// A periodic progress report.
    Progress(Progress),
}

/// A model kripke cannot check as configured.
#[derive(Debug, Clone, PartialEq, Error)]
#[non_exhaustive]
pub enum CheckError {
    /// The configuration does not fit the specification.
    #[error("{0}")]
    Config(String),
    /// Something kripke does not check yet.
    #[error("not supported: {0}")]
    Unsupported(String),
    /// An error before the search started (binding constants, finding
    /// the next-state action, the symmetry set).
    #[error("{0}")]
    Eval(EvalError),
}

impl From<EvalError> for CheckError {
    fn from(e: EvalError) -> Self {
        match e {
            EvalError::Config(m) => Self::Config(m),
            other => Self::Eval(other),
        }
    }
}

/// The `[A]_v` of a property `[][A]_v`.
fn step_property(e: &Expr) -> Option<&Expr> {
    match e.as_apply()? {
        (OpRef::BuiltIn(BuiltIn::Always), [Arg::Expr(inner)], _) => match inner.as_apply()? {
            (OpRef::BuiltIn(BuiltIn::SquareAct), _, _) => Some(inner),
            _ => None,
        },
        _ => None,
    }
}

/// What the configuration asks for, resolved against the model.
struct Plan<'a> {
    init: Vec<&'a Expr>,
    actions: Vec<Action<'a>>,
    invariants: Vec<(String, &'a Expr)>,
    properties: Vec<(String, &'a Expr)>,
    constraints: Vec<&'a Expr>,
    action_constraints: Vec<&'a Expr>,
    fingerprints: Fingerprinter,
    check_deadlock: bool,
}

fn body<'a>(model: &'a Model, name: &kripke_cfg::Name) -> Result<&'a Expr, CheckError> {
    model
        .def(&name.text)
        .map(|d| &model.spec().def(d).body)
        .ok_or_else(|| {
            CheckError::Config(format!(
                "line {}: no definition {}",
                name.pos.line, name.text
            ))
        })
}

fn plan<'a>(model: &'a Model, config: &Config, options: &Options) -> Result<Plan<'a>, CheckError> {
    for (present, what) in [
        (config.view.is_some(), "VIEW"),
        (config.alias.is_some(), "ALIAS"),
        (!config.postconditions.is_empty(), "POSTCONDITION"),
        (config.periodic.is_some(), "_PERIODIC"),
        (config.rl_reward.is_some(), "_RL_REWARD"),
        (!config.possible.is_empty(), "_POSSIBLE"),
    ] {
        if present {
            return Err(CheckError::Unsupported(format!(
                "{what} in the configuration"
            )));
        }
    }
    let behavior = model.behavior(config)?;
    let next = behavior.next.ok_or_else(|| {
        CheckError::Unsupported("a specification without a next-state action".to_owned())
    })?;
    let mut properties = Vec::new();
    for name in &config.properties {
        let b = body(model, name)?;
        let p = step_property(b).ok_or_else(|| {
            CheckError::Unsupported(format!(
                "PROPERTY {}: temporal properties other than [][A]_v (liveness is ROADMAP phase 3)",
                name.text
            ))
        })?;
        properties.push((name.text.clone(), p));
    }
    let mut perms = Vec::new();
    if let Some(name) = &config.symmetry {
        let set = model.constant(body(model, name)?)?;
        let items = elements(&set)
            .map_err(|e| CheckError::Config(format!("SYMMETRY {}: {e}", name.text)))?;
        for perm in items.iter() {
            let pairs = perm.function_pairs().ok_or_else(|| {
                CheckError::Config(format!("SYMMETRY {}: not a set of permutations", name.text))
            })?;
            let mut map = Vec::new();
            for (from, to) in pairs {
                let Value::Model { name: symbol, .. } = from else {
                    return Err(CheckError::Config(format!(
                        "SYMMETRY {}: permutations must be of model values",
                        name.text
                    )));
                };
                map.push((symbol, to));
            }
            perms.push(map);
        }
    }
    Ok(Plan {
        init: behavior.init,
        actions: model.split(next)?,
        invariants: config
            .invariants
            .iter()
            .map(|n| Ok((n.text.clone(), body(model, n)?)))
            .collect::<Result<_, CheckError>>()?,
        properties,
        constraints: config
            .constraints
            .iter()
            .map(|n| body(model, n))
            .collect::<Result<_, _>>()?,
        action_constraints: config
            .action_constraints
            .iter()
            .map(|n| body(model, n))
            .collect::<Result<_, _>>()?,
        fingerprints: Fingerprinter::new(options.fp_seed, perms),
        check_deadlock: options.check_deadlock && config.check_deadlock != Some(false),
    })
}

/// No parent: an initial state.
const ROOT: u32 = u32::MAX;

/// Where the search stopped, for the counterexample: the recorded state
/// to trace back from, and a last state not in the log.
struct Stop {
    verdict: Verdict,
    at: Option<u32>,
    then: Option<State>,
}

struct Search<'m, 'a> {
    model: &'m Model,
    plan: &'m Plan<'a>,
    seen: HashSet<Fingerprint>,
    log: Vec<(Fingerprint, u32)>,
    queue: VecDeque<(State, u32, u64)>,
    out: Outcome,
}

impl Search<'_, '_> {
    fn eval_error(e: EvalError, at: Option<u32>) -> Stop {
        Stop {
            verdict: Verdict::Error(e),
            at,
            then: None,
        }
    }

    /// One generated state, in TLC's order; `Err` stops the search.
    fn admit(
        &mut self,
        state: State,
        parent: u32,
        level: u64,
        from: Option<&State>,
    ) -> Result<(), Stop> {
        let mut in_model = true;
        for c in &self.plan.constraints {
            if !self
                .model
                .holds(c, &state)
                .map_err(|e| Self::eval_error(e, Some(parent)))?
            {
                in_model = false;
                break;
            }
        }
        if in_model && let Some(from) = from {
            for c in &self.plan.action_constraints {
                if !self
                    .model
                    .holds_on_step(c, from, &state)
                    .map_err(|e| Self::eval_error(e, Some(parent)))?
                {
                    in_model = false;
                    break;
                }
            }
        }
        let parent_at = (parent != ROOT).then_some(parent);
        let mut recorded = None;
        let unseen = if in_model {
            let fp = self.plan.fingerprints.of(self.model, &state).map_err(|e| {
                Self::eval_error(
                    EvalError::Eval {
                        message: e.to_string(),
                        loc: None,
                    },
                    parent_at,
                )
            })?;
            let new = self.seen.insert(fp);
            if new {
                self.log.push((fp, parent));
                recorded = Some(u32::try_from(self.log.len() - 1).unwrap_or(u32::MAX));
                self.out.distinct += 1;
                self.out.depth = self.out.depth.max(level);
            }
            new
        } else {
            true
        };
        if unseen {
            for (name, inv) in &self.plan.invariants {
                let holds = self.model.holds(inv, &state).map_err(|e| Stop {
                    verdict: Verdict::Error(e),
                    at: recorded.or(parent_at),
                    then: recorded.is_none().then(|| state.clone()),
                })?;
                if !holds {
                    return Err(Stop {
                        verdict: if level == 1 {
                            Verdict::InvariantViolatedInitial(name.clone())
                        } else {
                            Verdict::InvariantViolated(name.clone())
                        },
                        at: recorded.or(parent_at),
                        then: recorded.is_none().then(|| state.clone()),
                    });
                }
            }
        }
        if let Some(idx) = recorded {
            self.queue.push_back((state, idx, level));
        }
        Ok(())
    }

    fn run(&mut self, progress_every: Duration, events: &mut dyn FnMut(Event)) -> Result<(), Stop> {
        let mut initial = Vec::new();
        self.model
            .init_states(&self.plan.init, &mut |s| {
                initial.push(s);
                Ok(())
            })
            .map_err(|e| Self::eval_error(e, None))?;
        for s in initial {
            self.out.generated += 1;
            self.admit(s, ROOT, 1, None)?;
        }
        self.out.initial = self.out.distinct;
        events(Event::InitialStates(self.out.initial));

        let mut last_report = Instant::now();
        let mut level = 1;
        while let Some((state, idx, at_level)) = self.queue.pop_front() {
            level = level.max(at_level);
            let mut successors = Vec::new();
            for action in &self.plan.actions {
                self.model
                    .action_states(action, &state, &mut |t| {
                        successors.push(t);
                        Ok(())
                    })
                    .map_err(|e| Self::eval_error(e, Some(idx)))?;
            }
            if successors.is_empty() && self.plan.check_deadlock {
                return Err(Stop {
                    verdict: Verdict::Deadlock,
                    at: Some(idx),
                    then: None,
                });
            }
            for t in successors {
                self.out.generated += 1;
                self.admit(t.clone(), idx, at_level + 1, Some(&state))?;
                for (name, p) in &self.plan.properties {
                    let holds = self
                        .model
                        .holds_on_step(p, &state, &t)
                        .map_err(|e| Self::eval_error(e, Some(idx)))?;
                    if !holds {
                        return Err(Stop {
                            verdict: Verdict::ActionPropertyViolated(name.clone()),
                            at: Some(idx),
                            then: Some(t),
                        });
                    }
                }
            }
            if last_report.elapsed() >= progress_every {
                last_report = Instant::now();
                events(Event::Progress(Progress {
                    level,
                    generated: self.out.generated,
                    distinct: self.out.distinct,
                    left: self.queue.len() as u64,
                }));
            }
        }
        Ok(())
    }

    /// The states from an initial state to the recorded state `at`, then
    /// `then`, rebuilt by running the actions again and matching
    /// fingerprints, as TLC rebuilds a trace.
    fn trace(&self, at: Option<u32>, then: Option<State>) -> Vec<Step> {
        let mut chain = Vec::new();
        let mut cursor = at;
        while let Some(i) = cursor {
            let Some(&(fp, parent)) = self.log.get(i as usize) else {
                break;
            };
            chain.push(fp);
            cursor = (parent != ROOT).then_some(parent);
        }
        chain.reverse();

        let fp_of = |s: &State| self.plan.fingerprints.of(self.model, s).ok();
        let mut steps: Vec<Step> = Vec::new();
        for (i, target) in chain.iter().enumerate() {
            let found = if i == 0 {
                let mut hit = None;
                let _ = self.model.init_states(&self.plan.init, &mut |s| {
                    if hit.is_none() && fp_of(&s) == Some(*target) {
                        hit = Some(Step {
                            label: "<Initial predicate>".to_owned(),
                            state: s,
                        });
                    }
                    Ok(())
                });
                hit
            } else {
                steps
                    .last()
                    .and_then(|prev| self.successor(&prev.state, |s| fp_of(s) == Some(*target)))
            };
            match found {
                Some(step) => steps.push(step),
                None => return steps,
            }
        }
        if let Some(last) = then {
            let label = steps
                .last()
                .and_then(|prev| {
                    let want = fp_of(&last);
                    self.successor(&prev.state, |s| fp_of(s) == want)
                        .map(|s| s.label)
                })
                .unwrap_or_else(|| {
                    if steps.is_empty() {
                        "<Initial predicate>".to_owned()
                    } else {
                        "<?>".to_owned()
                    }
                });
            steps.push(Step { label, state: last });
        }
        steps
    }

    /// The first successor of `from`, by action, that `matches`.
    fn successor(&self, from: &State, matches: impl Fn(&State) -> bool) -> Option<Step> {
        for action in &self.plan.actions {
            let mut hit = None;
            let _ = self.model.action_states(action, from, &mut |t| {
                if hit.is_none() && matches(&t) {
                    hit = Some(t);
                }
                Ok(())
            });
            if let Some(state) = hit {
                return Some(Step {
                    label: action.trace_label(),
                    state,
                });
            }
        }
        None
    }
}

/// Checks `model` as `config` says, breadth first with one worker.
///
/// # Errors
///
/// [`CheckError`] when the configuration does not fit the specification
/// or asks for something kripke does not check yet; errors found while
/// checking are a [`Verdict::Error`] with their trace.
pub fn check(
    model: &Model,
    config: &Config,
    options: &Options,
    events: &mut dyn FnMut(Event),
) -> Result<Outcome, CheckError> {
    let plan = plan(model, config, options)?;
    let empty = Outcome {
        verdict: Verdict::Pass,
        initial: 0,
        generated: 0,
        distinct: 0,
        left: 0,
        depth: 0,
        trace: Vec::new(),
        collision: 0.0,
    };
    for module in &model.spec().modules {
        for assume in &module.assumes {
            let verdict = match model.constant(&assume.body) {
                Ok(Value::Bool(true)) => continue,
                Ok(_) => Verdict::AssumptionFalse(
                    assume
                        .loc
                        .as_ref()
                        .map_or_else(|| "?".to_owned(), ToString::to_string),
                ),
                Err(e) => Verdict::Error(e),
            };
            return Ok(Outcome { verdict, ..empty });
        }
    }
    let mut search = Search {
        model,
        plan: &plan,
        seen: HashSet::new(),
        log: Vec::new(),
        queue: VecDeque::new(),
        out: empty,
    };
    if let Err(stop) = search.run(options.progress_every, events) {
        search.out.trace = search.trace(stop.at, stop.then);
        search.out.verdict = stop.verdict;
    }
    search.out.left = search.queue.len() as u64;
    search.out.collision = Fingerprinter::collision_estimate(search.out.distinct);
    Ok(search.out)
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod search_tests;
