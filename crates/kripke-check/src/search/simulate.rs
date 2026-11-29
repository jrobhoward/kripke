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

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use kripke_eval::{
    EvalError, Model, State, exit_requested, set_level, set_thread_stack, take_exit,
};
use kripke_ir::{ExprKind, OpRef};
use kripke_value::{Bump, Value};

use super::{
    CheckError, Event, LassoEnd, Options, Outcome, Plan, Step, Verdict, eval_value_error,
    invariants, view_fingerprint,
};
use crate::error::Unsupported;
use crate::fingerprint::Fingerprint;
use crate::liveness::{Graph, Liveness};
use crate::tracelog::Place;

/// How to simulate (`-simulate`, `-depth`, `-seed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Simulate {
    /// Traces to run in all (`num=N`); until stopped when `None`.
    pub traces: Option<u64>,
    /// Steps a trace takes at most (`-depth`, TLC's default 100).
    pub depth: u64,
    /// The run's seed (`-seed`).
    pub seed: u64,
    /// TLC's adjustment of the seed (`-aril`), mixed into each trace's.
    pub aril: u64,
}

/// What a simulation found besides TLC's counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Simulation {
    /// The seed it ran with.
    pub seed: u64,
    /// The adjustment of the seed it ran with (`-aril`).
    pub aril: u64,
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

    /// Trace `k`'s generator of a run seeded `seed` and adjusted by
    /// `aril` (0: the seed's own).
    fn for_trace(seed: u64, aril: u64, k: u64) -> Self {
        let mut r = Self(
            seed ^ k.wrapping_mul(0xD1B5_4A32_D192_ED03) ^ aril.wrapping_mul(0x8CB9_2BA7_2F3D_8DD7),
        );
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
    /// The successors generated, of every action tried at each step.
    generated: u64,
    /// How it ended, when not at the depth or a deadlock unchecked.
    violation: Option<(Verdict, Vec<Step>)>,
    /// A temporal property's violation: how its cycle closes.
    lasso: Option<LassoEnd>,
    /// It evaluated `TLCSet("exit", TRUE)`: the last trace counted.
    exit: bool,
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
    /// The traces whose lengths are counted, their sum and the sum of
    /// their squares.
    lengths_counted: u64,
    sum: u128,
    squares: u128,
    /// The violation counted, which ends the counting.
    violation: Option<(Verdict, Vec<Step>)>,
    lasso: Option<LassoEnd>,
    /// A trace counted set `TLCSet("exit", TRUE)`.
    exited: bool,
}

impl Counted {
    fn take(&mut self, k: u64, trace: Trace) {
        self.waiting.insert(k, trace);
        while self.violation.is_none() && !self.exited {
            let Some(t) = self.waiting.remove(&self.next) else {
                break;
            };
            self.next += 1;
            self.traces += 1;
            let steps = t.actions.len() as u64;
            self.checked += t.generated;
            // TLC counts a trace's length once it is checked: not that of
            // a trace that ends in a violation.
            if t.violation.is_none() && !t.exit {
                self.lengths_counted += 1;
                self.sum += u128::from(steps);
                self.squares += u128::from(steps) * u128::from(steps);
            }
            self.seen.extend(t.fps);
            for a in t.actions {
                if let Some(c) = self.actions.get_mut(a) {
                    *c += 1;
                }
            }
            self.violation = t.violation;
            self.lasso = t.lasso;
            self.exited = t.exit;
        }
    }

    fn lengths(&self) -> (u64, u64, u64) {
        if self.lengths_counted == 0 {
            return (0, 0, 0);
        }
        let n = u128::from(self.lengths_counted);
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

/// `state`'s fingerprint, at depth `level`.
fn fingerprint<'v>(
    model: &Model,
    plan: &Plan<'_>,
    state: &[Value<'v>],
    level: u64,
    arena: &'v Bump,
) -> Result<Fingerprint, EvalError> {
    match plan.view {
        Some(view) => view_fingerprint(model, plan, view, state, level, arena),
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
    if !plan.goals.is_empty() {
        return Err(Unsupported::ReachWith("simulate").into());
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
        // The invariants; not the properties' initial conditions, which
        // TLC's simulation does not check (an exhaustive search does).
        let violated = invariants(model, plan, &arena, s);
        if let Some(v) = violated {
            out.trace = vec![Step {
                label: label.clone(),
                state: model.keep(s),
                alias: None,
                printed: Vec::new(),
                bare: false,
            }];
            out.verdict = match v {
                Ok(name) if plan.invariants.iter().any(|(n, _)| *n == name) => {
                    Verdict::InvariantViolatedInitial(name)
                }
                Ok(name) => Verdict::PropertyViolatedInitial(name),
                Err((_, e)) => Verdict::Error(e),
            };
            return Ok(out);
        }
        match fingerprint(model, plan, s, 1, &arena) {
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
            // The search's workers' stack, for deep recursion.
            let spawned = std::thread::Builder::new()
                .stack_size(super::WORKER_STACK)
                .spawn_scoped(scope, || {
                    set_thread_stack(super::WORKER_STACK);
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
                        // A violation, or `TLCSet("exit", TRUE)`, ends the
                        // traces after it.
                        if trace.violation.is_some() || trace.exit {
                            lowest_violation.fetch_min(k, Ordering::Relaxed);
                        }
                        if let Ok(mut c) = counted.lock() {
                            c.take(k, trace);
                        }
                    }
                    finished.fetch_add(1, Ordering::Relaxed);
                });
            if spawned.is_err() {
                finished.fetch_add(1, Ordering::Relaxed);
            }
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

    let c = counted
        .into_inner()
        .map_err(|_| CheckError::WorkerPanicked("simulation"))?;
    out.generated += c.checked;
    out.distinct = c.seen.len() as u64;
    out.simulation = Some(Simulation {
        seed: sim.seed,
        aril: sim.aril,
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
            out.lasso = c.lasso;
        }
        None if stopped.load(Ordering::Relaxed) => out.verdict = Verdict::Stopped,
        None => {}
    }
    Ok(out)
}

/// The primes TLC's `RandomGenerator.nextPrime` draws from, the first of
/// its list: any prime above the number of actions visits each of them.
const PRIMES: [usize; 8] = [
    1_277_011, 1_277_021, 1_277_039, 1_277_041, 1_277_063, 1_277_069, 1_277_077, 1_277_083,
];

/// Trace `k` ([`run_one`]), and whether it set `TLCSet("exit", TRUE)`.
fn run_trace(
    model: &Model,
    plan: &Plan<'_>,
    sim: &Simulate,
    inits: &[State],
    label: &str,
    k: u64,
) -> Trace {
    // Cleared: an exit set before this trace is not its own.
    let _ = take_exit();
    let mut trace = run_one(model, plan, sim, inits, label, k);
    trace.exit = take_exit();
    trace
}

/// Trace `k`: from a random initial state, a random successor at each
/// step, to `sim.depth` steps, a deadlock (when TLC would report one) or
/// a violation.
fn run_one(
    model: &Model,
    plan: &Plan<'_>,
    sim: &Simulate,
    inits: &[State],
    label: &str,
    k: u64,
) -> Trace {
    let mut rng = Rng::for_trace(sim.seed, sim.aril, k);
    let arena = Bump::new();
    let first = inits[rng.below(inits.len())];
    let mut trace = Trace {
        fps: Vec::new(),
        actions: Vec::new(),
        generated: 0,
        violation: None,
        lasso: None,
        exit: false,
    };
    // Each expanded state's successors by the next-state action, before
    // constraints, for `ENABLED` in the liveness check.
    let mut alls: Vec<Vec<&[Value<'_>]>> = Vec::new();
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
                    printed: Vec::new(),
                    bare: false,
                })
                .collect();
            (verdict, steps)
        };
    match fingerprint(model, plan, first, 1, &arena) {
        Ok(fp) => trace.fps.push(fp),
        Err(e) => {
            trace.violation = Some(report(&path, Verdict::Error(e)));
            return trace;
        }
    }
    let mut state: &[Value<'_>] = first;
    let actions = plan.actions.len();
    for depth in 1..=sim.depth {
        set_level(depth - 1);
        // TLC's choice: an action at random, and while it has no successor
        // in the model the one a random prime further on; then one of its
        // successors. Each successor of each action tried is counted and
        // checked against the invariants and action properties, chosen or
        // not, in the model or not, as TLC's `addElement`.
        let mut candidates: Vec<(usize, &[Value<'_>])> = Vec::new();
        let mut all: Vec<&[Value<'_>]> = Vec::new();
        let mut tried = vec![false; actions];
        let mut index = rng.below(actions.max(1));
        let stride = PRIMES[rng.below(PRIMES.len())] % actions.max(1);
        for _ in 0..actions {
            tried[index] = true;
            let mut bad: Option<(&[Value<'_>], Verdict)> = None;
            let found = model.action_states(&plan.actions[index], state, &arena, &mut |t| {
                // The first violation found is reported; the rest pass.
                if bad.is_some() {
                    return Ok(());
                }
                trace.generated += 1;
                if plan.live.is_some() {
                    all.push(t);
                }
                set_level(depth);
                if let Some(v) = invariants(model, plan, &arena, t) {
                    let verdict = match v {
                        Ok(name) => Verdict::InvariantViolated(name),
                        Err((_, e)) => Verdict::Error(e),
                    };
                    bad = Some((t, verdict));
                    return Ok(());
                }
                set_level(depth - 1);
                for (name, p) in &plan.properties {
                    match p.holds_on_step(model, state, t, &arena) {
                        Ok(true) => {}
                        Ok(false) => {
                            bad = Some((t, Verdict::ActionPropertyViolated(name.clone())));
                            return Ok(());
                        }
                        Err(e) => {
                            bad = Some((t, Verdict::Error(e)));
                            return Ok(());
                        }
                    }
                }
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
                candidates.push((index, t));
                Ok(())
            });
            if let Some((t, verdict)) = bad {
                path.push((Some(index), t));
                trace.violation = Some(report(&path, verdict));
                return trace;
            }
            if let Err(e) = found {
                trace.violation = Some(report(&path, Verdict::Error(e)));
                return trace;
            }
            if !candidates.is_empty() {
                break;
            }
            index = (index + stride) % actions;
        }
        // The liveness check's `ENABLED` takes every successor.
        if plan.live.is_some() {
            for (_, action) in plan.actions.iter().enumerate().filter(|&(a, _)| !tried[a]) {
                let found = model.action_states(action, state, &arena, &mut |t| {
                    all.push(t);
                    Ok(())
                });
                if let Err(e) = found {
                    trace.violation = Some(report(&path, Verdict::Error(e)));
                    return trace;
                }
            }
        }
        alls.push(all);
        if candidates.is_empty() {
            if plan.check_deadlock {
                trace.violation = Some(report(&path, Verdict::Deadlock));
                return trace;
            }
            break;
        }
        let (a, t) = candidates[rng.below(candidates.len())];
        path.push((Some(a), t));
        trace.actions.push(a);
        set_level(depth);
        match fingerprint(model, plan, t, depth, &arena) {
            Ok(fp) => trace.fps.push(fp),
            Err(e) => {
                trace.violation = Some(report(&path, Verdict::Error(e)));
                return trace;
            }
        }
        // `TLCSet("exit", TRUE)` in this step: the trace, and the
        // simulation, end here, as TLC's.
        if exit_requested() {
            return trace;
        }
        state = t;
    }
    // The temporal properties, on the trace alone, as TLC's `LiveCheck1`.
    if let Some(live) = &plan.live {
        let states: Vec<&[Value<'_>]> = path.iter().map(|&(_, s)| s).collect();
        let actions: Vec<Option<usize>> = path.iter().map(|&(a, _)| a).collect();
        match trace_lasso(model, live, &states, &actions, &trace.fps, &alls, &arena) {
            Ok(None) => {}
            Ok(Some(lasso)) => {
                let label_of = |a: Option<usize>| {
                    a.and_then(|a| plan.actions.get(a))
                        .map_or_else(|| "<?>".to_owned(), |act| act.trace_label())
                };
                let steps = lasso
                    .path
                    .iter()
                    .enumerate()
                    .map(|(j, &(i, a))| Step {
                        label: if j == 0 {
                            label.to_owned()
                        } else {
                            label_of(a)
                        },
                        state: model.keep(states[i]),
                        alias: None,
                        printed: Vec::new(),
                        bare: false,
                    })
                    .collect();
                trace.lasso = Some(match lasso.back {
                    None => LassoEnd::Stuttering,
                    Some((k, a)) => LassoEnd::Back {
                        to: k + 1,
                        label: label_of(a),
                    },
                });
                trace.violation = Some((Verdict::TemporalViolated(lasso.property), steps));
            }
            Err(e) => {
                trace.violation = Some(report(&path, Verdict::Error(e)));
            }
        }
    }
    trace
}

/// A lasso through a trace's states: the property violated, each state's
/// index in the trace with the action that steps to it, and the step that
/// closes the cycle (to the lasso's `k`th state, by an action), or none
/// when the last state stutters.
struct TraceLasso {
    property: String,
    path: Vec<(usize, Option<usize>)>,
    back: Option<(usize, Option<usize>)>,
}

/// The temporal properties checked on one trace, as TLC's `LiveCheck1`
/// checks a simulation's: its distinct states, each with the steps the
/// trace takes from it and stuttering, and no other successor. `alls[i]`
/// is every successor of the `i`th state, for `ENABLED`; the last state's
/// is evaluated.
fn trace_lasso<'v>(
    model: &Model,
    live: &Liveness<'_>,
    states: &[&[Value<'v>]],
    actions: &[Option<usize>],
    fps: &[Fingerprint],
    alls: &[Vec<&[Value<'v>]>],
    arena: &'v Bump,
) -> Result<Option<TraceLasso>, EvalError> {
    if states.len() != fps.len() || states.is_empty() {
        return Ok(None);
    }
    // Each distinct state's first index in the trace, as its place.
    let mut place_of: HashMap<Fingerprint, usize> = HashMap::new();
    let mut firsts: Vec<usize> = Vec::new();
    for (i, fp) in fps.iter().enumerate() {
        place_of.entry(*fp).or_insert_with(|| {
            firsts.push(i);
            firsts.len() - 1
        });
    }
    // Each place's steps in the trace: the target's fingerprint and the
    // index of its first step there.
    let mut edges: Vec<Vec<(Fingerprint, usize)>> = vec![Vec::new(); firsts.len()];
    for i in 1..fps.len() {
        let Some(&p) = place_of.get(&fps[i - 1]) else {
            continue;
        };
        if !edges[p].iter().any(|&(fp, _)| fp == fps[i]) {
            edges[p].push((fps[i], i));
        }
    }
    let fp_of = |p: Place| {
        usize::try_from(p)
            .ok()
            .and_then(|p| firsts.get(p))
            .map(|&i| fps[i])
    };
    let places = firsts.len() as Place;
    let mut graph = Graph::new(live);
    let init = live.initial(model, states[0], arena)?;
    graph.add_initial(fps[0], init, live, places, &fp_of);
    for (p, &first) in firsts.iter().enumerate() {
        let succ: Vec<(Fingerprint, &[Value<'v>])> =
            edges[p].iter().map(|&(fp, i)| (fp, states[i])).collect();
        // Its successors, from any time the trace expanded it.
        let all = (0..fps.len())
            .filter(|&i| fps[i] == fps[first])
            .find_map(|i| alls.get(i))
            .map(Vec::as_slice);
        let steps = live.steps(model, states[first], &succ, all, arena)?;
        // TLC's check of a trace has no early check: the lasso alone.
        let _ = graph.add_steps(p as Place, steps, live, places, &fp_of);
    }
    let Some(lasso) = graph.check(live, firsts.len(), &fp_of) else {
        return Ok(None);
    };
    // The action of a step between two places: of the trace's first such.
    let step = |from: Place, to: Place| -> Option<usize> {
        let (from, to) = (fp_of(from)?, fp_of(to)?);
        (1..fps.len())
            .find(|&j| fps[j - 1] == from && fps[j] == to)
            .and_then(|j| actions.get(j).copied().flatten())
    };
    let mut path = Vec::with_capacity(lasso.path.len());
    for (j, &p) in lasso.path.iter().enumerate() {
        let Some(&i) = usize::try_from(p).ok().and_then(|p| firsts.get(p)) else {
            return Ok(None);
        };
        let by = j.checked_sub(1).and_then(|k| step(lasso.path[k], p));
        path.push((i, by));
    }
    let back = match (lasso.back, lasso.path.last()) {
        (Some(k), Some(&last)) => Some((k, lasso.path.get(k).and_then(|&to| step(last, to)))),
        _ => None,
    };
    Ok(Some(TraceLasso {
        property: lasso.property,
        path,
        back,
    }))
}
