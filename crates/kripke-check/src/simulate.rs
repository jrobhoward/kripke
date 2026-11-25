//! Random simulation (`-simulate`, ROADMAP K5): traces from a random
//! initial state, each step to a random successor, to `-depth` steps,
//! with the invariants checked in every state and the action properties
//! on every step, as TLC's simulation mode does.
//!
//! Trace `k` draws from a generator of its own, seeded from the run's seed
//! and `k`, so that it is the same trace on any worker. Traces are taken in
//! turn by the workers and their results counted in the order of their
//! numbers: with `num=N` (N traces in all, where TLC runs N on each worker)
//! the counts and the violation reported, the lowest-numbered trace's,
//! are the same at any worker count. TLC's random choices are its own, so
//! the traces are not TLC's.

use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use kripke_eval::{EvalError, Model, State, set_level};
use kripke_ir::{ExprKind, OpRef};
use kripke_value::{Bump, Value};

use super::{
    CheckError, Event, Options, Outcome, Plan, Step, Verdict, eval_value_error, invariants,
    view_fingerprint,
};
use crate::fingerprint::Fingerprint;

/// How to simulate (`-simulate`, `-depth`, `-seed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Simulate {
    /// Traces to run in all (`num=N`); until stopped when `None`.
    pub traces: Option<u64>,
    /// Steps a trace takes at most (`-depth`, TLC's default 100).
    pub depth: u64,
    /// The run's seed (`-seed`).
    pub seed: u64,
}

/// What a simulation found besides TLC's counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Simulation {
    /// The seed it ran with.
    pub seed: u64,
    /// Traces counted.
    pub traces: u64,
    /// Distinct states among those its traces went through.
    pub distinct: u64,
    /// Each action, as TLC labels it, and the steps taken by it.
    pub actions: Vec<(String, u64)>,
    /// The traces' lengths in steps: mean, variance and standard
    /// deviation, rounded down, as TLC prints them.
    pub lengths: (u64, u64, u64),
}

/// A progress report of a simulation, TLC's `Progress:` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimProgress {
    /// States checked: the initial states, then every step.
    pub checked: u64,
    /// Traces counted.
    pub traces: u64,
    /// The traces' lengths: mean, variance, standard deviation.
    pub lengths: (u64, u64, u64),
}

/// SplitMix64: small, fast, and enough to choose among successors.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n`, which is not 0.
    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap_or(0)
    }

    /// Trace `k`'s generator of a run seeded `seed`.
    fn for_trace(seed: u64, k: u64) -> Self {
        let mut r = Self(seed ^ k.wrapping_mul(0xD1B5_4A32_D192_ED03));
        r.next();
        r
    }
}

/// What one trace found.
struct Trace {
    /// Its states' fingerprints, the initial state's first.
    fps: Vec<Fingerprint>,
    /// The action of each step.
    actions: Vec<usize>,
    /// How it ended, when not at the depth or a deadlock unchecked.
    violation: Option<(Verdict, Vec<Step>)>,
}

/// The results counted so far, in the order of the traces' numbers.
#[derive(Default)]
struct Counted {
    /// The next trace to count.
    next: u64,
    /// Traces done but not yet counted: a lower-numbered one is running.
    waiting: BTreeMap<u64, Trace>,
    checked: u64,
    traces: u64,
    seen: HashSet<Fingerprint>,
    actions: Vec<u64>,
    sum: u128,
    squares: u128,
    /// The violation counted, which ends the counting.
    violation: Option<(Verdict, Vec<Step>)>,
}

impl Counted {
    fn take(&mut self, k: u64, trace: Trace) {
        self.waiting.insert(k, trace);
        while self.violation.is_none() {
            let Some(t) = self.waiting.remove(&self.next) else {
                break;
            };
            self.next += 1;
            self.traces += 1;
            let steps = t.actions.len() as u64;
            self.checked += steps;
            self.sum += u128::from(steps);
            self.squares += u128::from(steps) * u128::from(steps);
            self.seen.extend(t.fps);
            for a in t.actions {
                if let Some(c) = self.actions.get_mut(a) {
                    *c += 1;
                }
            }
            self.violation = t.violation;
        }
    }

    fn lengths(&self) -> (u64, u64, u64) {
        if self.traces == 0 {
            return (0, 0, 0);
        }
        let n = u128::from(self.traces);
        let mean = self.sum / n;
        let var = (self.squares / n).saturating_sub(mean * mean);
        let sd = (var as f64).sqrt() as u64;
        (
            u64::try_from(mean).unwrap_or(u64::MAX),
            u64::try_from(var).unwrap_or(u64::MAX),
            sd,
        )
    }
}

/// TLC's label of a simulated trace's first state: the initial
/// predicate's name and where its body is, `<Init line 11, col 9 to ...>`.
fn init_label(model: &Model, plan: &Plan<'_>) -> String {
    if let [e] = plan.init.as_slice()
        && let ExprKind::Apply {
            op: OpRef::Def(d),
            args,
            ..
        } = &e.kind
        && args.is_empty()
    {
        let def = model.spec().def(*d);
        return match &def.body.loc {
            Some(loc) => format!("<{} {loc}>", def.name),
            None => format!("<{}>", def.name),
        };
    }
    "<Initial predicate>".to_owned()
}

fn fingerprint<'v>(
    model: &Model,
    plan: &Plan<'_>,
    state: &[Value<'v>],
    arena: &'v Bump,
) -> Result<Fingerprint, EvalError> {
    match plan.view {
        Some(view) => view_fingerprint(model, plan, view, state, arena),
        None => plan
            .fingerprints
            .of(model, state, arena)
            .map_err(|e| eval_value_error(&e)),
    }
}

/// Simulates `model` as `plan` and `sim` say.
pub(super) fn simulate(
    model: &Model,
    plan: &Plan<'_>,
    options: &Options,
    sim: &Simulate,
    empty: Outcome,
    events: &mut dyn FnMut(Event),
) -> Result<Outcome, CheckError> {
    if plan.live.is_some() {
        return Err(CheckError::Unsupported(
            "temporal properties with -simulate".to_owned(),
        ));
    }
    if !plan.goals.is_empty() {
        return Err(CheckError::Unsupported("-reach with -simulate".to_owned()));
    }
    let mut out = empty;
    let label = init_label(model, plan);

    // The initial states, each checked before any trace starts.
    let arena = Bump::new();
    let mut found = Vec::new();
    set_level(0);
    let computed = model.init_states(&plan.init, &arena, &mut |s| {
        found.push(s);
        Ok(())
    });
    if let Err(e) = computed {
        out.verdict = Verdict::Error(e);
        return Ok(out);
    }
    events(Event::ComputedInitialStates(found.len() as u64));
    let mut inits: Vec<State> = Vec::new();
    let mut fps = HashSet::new();
    set_level(1);
    for s in found {
        let admitted = (|| -> Result<bool, EvalError> {
            for c in &plan.constraints {
                if !model.holds(c, s, &arena)? {
                    return Ok(false);
                }
            }
            Ok(true)
        })();
        match admitted {
            Ok(true) => {}
            Ok(false) => continue,
            Err(e) => {
                out.verdict = Verdict::Error(e);
                return Ok(out);
            }
        }
        let violated = invariants(model, plan, &arena, s).or_else(|| {
            plan.implied_inits
                .iter()
                .find_map(|(name, p)| match p.holds(model, s, &arena) {
                    Ok(true) => None,
                    Ok(false) => Some(Ok(name.clone())),
                    Err(e) => Some(Err(e)),
                })
        });
        if let Some(v) = violated {
            out.trace = vec![Step {
                label: label.clone(),
                state: model.keep(s),
                alias: None,
            }];
            out.verdict = match v {
                Ok(name) if plan.invariants.iter().any(|(n, _)| *n == name) => {
                    Verdict::InvariantViolatedInitial(name)
                }
                Ok(name) => Verdict::PropertyViolatedInitial(name),
                Err(e) => Verdict::Error(e),
            };
            return Ok(out);
        }
        match fingerprint(model, plan, s, &arena) {
            Ok(fp) => {
                fps.insert(fp);
            }
            Err(e) => {
                out.verdict = Verdict::Error(e);
                return Ok(out);
            }
        }
        inits.push(model.keep(s));
    }
    out.generated = inits.len() as u64;
    out.initial = fps.len() as u64;
    events(Event::InitialStates {
        generated: out.generated,
        distinct: out.initial,
    });
    if inits.is_empty() {
        out.distinct = 0;
        return Ok(out);
    }

    let counted = Mutex::new(Counted {
        actions: vec![0; plan.actions.len()],
        seen: fps,
        ..Counted::default()
    });
    let next = AtomicU64::new(0);
    let lowest_violation = AtomicU64::new(u64::MAX);
    let limit = sim.traces.unwrap_or(u64::MAX);
    let finished = AtomicU64::new(0);
    let workers = options.workers.max(1);
    let stop = options
        .stop
        .clone()
        .unwrap_or_else(|| std::sync::Arc::new(AtomicBool::new(false)));
    let stopped = AtomicBool::new(false);

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= limit || k > lowest_violation.load(Ordering::Relaxed) {
                        break;
                    }
                    if stop.load(Ordering::Relaxed) {
                        stopped.store(true, Ordering::Relaxed);
                        break;
                    }
                    let trace = run_trace(model, plan, sim, &inits, &label, k);
                    if trace.violation.is_some() {
                        lowest_violation.fetch_min(k, Ordering::Relaxed);
                    }
                    if let Ok(mut c) = counted.lock() {
                        c.take(k, trace);
                    }
                }
                finished.fetch_add(1, Ordering::Relaxed);
            });
        }
        // Progress, TLC's way, while the workers run.
        let every = options.progress_every;
        let mut last = Instant::now();
        while finished.load(Ordering::Relaxed) < workers as u64 {
            std::thread::sleep(Duration::from_millis(50));
            if last.elapsed() >= every {
                last = Instant::now();
                if let Ok(c) = counted.lock() {
                    events(Event::SimulationProgress(SimProgress {
                        checked: out.generated + c.checked,
                        traces: c.traces,
                        lengths: c.lengths(),
                    }));
                }
            }
        }
    });

    let c = counted.into_inner().map_err(|_| {
        CheckError::Unsupported("internal: a simulation worker panicked".to_owned())
    })?;
    out.generated += c.checked;
    out.distinct = c.seen.len() as u64;
    out.simulation = Some(Simulation {
        seed: sim.seed,
        traces: c.traces,
        distinct: c.seen.len() as u64,
        actions: plan
            .actions
            .iter()
            .map(|a| a.trace_label())
            .zip(c.actions.iter().copied())
            .collect(),
        lengths: c.lengths(),
    });
    match c.violation {
        Some((verdict, trace)) => {
            out.verdict = verdict;
            out.trace = trace;
        }
        None if stopped.load(Ordering::Relaxed) => out.verdict = Verdict::Stopped,
        None => {}
    }
    Ok(out)
}

/// Trace `k`: from a random initial state, a random successor at each
/// step, to `sim.depth` steps, a deadlock (when TLC would report one) or
/// a violation.
fn run_trace(
    model: &Model,
    plan: &Plan<'_>,
    sim: &Simulate,
    inits: &[State],
    label: &str,
    k: u64,
) -> Trace {
    let mut rng = Rng::for_trace(sim.seed, k);
    let arena = Bump::new();
    let first = inits[rng.below(inits.len())];
    let mut trace = Trace {
        fps: Vec::new(),
        actions: Vec::new(),
        violation: None,
    };
    // The trace's states, for a counterexample: the action of each step.
    let mut path: Vec<(Option<usize>, &[Value<'_>])> = vec![(None, first)];
    let report =
        |path: &[(Option<usize>, &[Value<'_>])], verdict: Verdict| -> (Verdict, Vec<Step>) {
            let steps = path
                .iter()
                .map(|&(a, s)| Step {
                    label: a
                        .and_then(|a| plan.actions.get(a))
                        .map_or_else(|| label.to_owned(), |act| act.trace_label()),
                    state: model.keep(s),
                    alias: None,
                })
                .collect();
            (verdict, steps)
        };
    match fingerprint(model, plan, first, &arena) {
        Ok(fp) => trace.fps.push(fp),
        Err(e) => {
            trace.violation = Some(report(&path, Verdict::Error(e)));
            return trace;
        }
    }
    let mut state: &[Value<'_>] = first;
    for depth in 1..=sim.depth {
        set_level(depth - 1);
        let mut candidates: Vec<(usize, &[Value<'_>])> = Vec::new();
        for (a, action) in plan.actions.iter().enumerate() {
            let found = model.action_states(action, state, &arena, &mut |t| {
                set_level(depth);
                for c in &plan.constraints {
                    if !model.holds(c, t, &arena)? {
                        set_level(depth - 1);
                        return Ok(());
                    }
                }
                set_level(depth - 1);
                for c in &plan.action_constraints {
                    if !model.holds_on_step(c, state, t, &arena)? {
                        return Ok(());
                    }
                }
                candidates.push((a, t));
                Ok(())
            });
            if let Err(e) = found {
                trace.violation = Some(report(&path, Verdict::Error(e)));
                return trace;
            }
        }
        if candidates.is_empty() {
            if plan.check_deadlock {
                trace.violation = Some(report(&path, Verdict::Deadlock));
            }
            return trace;
        }
        let (a, t) = candidates[rng.below(candidates.len())];
        path.push((Some(a), t));
        trace.actions.push(a);
        set_level(depth - 1);
        for (name, p) in &plan.properties {
            match p.holds_on_step(model, state, t, &arena) {
                Ok(true) => {}
                Ok(false) => {
                    trace.violation =
                        Some(report(&path, Verdict::ActionPropertyViolated(name.clone())));
                    return trace;
                }
                Err(e) => {
                    trace.violation = Some(report(&path, Verdict::Error(e)));
                    return trace;
                }
            }
        }
        set_level(depth);
        if let Some(v) = invariants(model, plan, &arena, t) {
            let verdict = match v {
                Ok(name) => Verdict::InvariantViolated(name),
                Err(e) => Verdict::Error(e),
            };
            trace.violation = Some(report(&path, verdict));
            return trace;
        }
        match fingerprint(model, plan, t, &arena) {
            Ok(fp) => trace.fps.push(fp),
            Err(e) => {
                trace.violation = Some(report(&path, Verdict::Error(e)));
                return trace;
            }
        }
        state = t;
    }
    trace
}
