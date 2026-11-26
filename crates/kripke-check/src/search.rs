//! Breadth-first search, as TLC's `ModelChecker` with one worker, on any
//! number of workers.
//!
//! For each successor, in TLC's order (`ModelChecker.doNext`): the
//! constraints decide whether it is in the model; a new state in the
//! model is counted and recorded; a new state, or one outside the model,
//! has its invariants checked; every step has its action properties
//! checked; and only new states in the model are queued. The trace log
//! keeps a fingerprint and a parent per state, and a counterexample is
//! rebuilt by running the actions again from an initial state, as TLC
//! rebuilds its traces.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use kripke_cfg::Config;
use kripke_eval::{
    Action, EvalError, Live, Model, Pred, State, Stats, set_level, set_stats, take_exit,
};
use kripke_ir::{Arg, BuiltIn, Expr, ExprKind, Level as ExprLevel, OpRef};
use kripke_value::{Bump, Herd, Symbol, Value, elements};
use rayon::prelude::*;

use crate::checkpoint::{self, At, Checkpointing, Writer};
use crate::error::{CheckError, StoreError, SymmetryError};
use crate::fingerprint::{Fingerprint, Fingerprinter};
use crate::fpstore::{FPMEM, table_bits};
use crate::fpstore::{FpStore, Seen};
use crate::liveness::{Graph, Liveness, Steps};
use crate::queue::{Block, Level, Tables};
use crate::tracelog::{LOG_MEM, Place, ROOT, TraceLog};

#[path = "simulate.rs"]
mod simulate;
pub use simulate::{SimProgress, Simulate, Simulation};

/// How to check.
#[derive(Debug, Clone)]
pub struct Options {
    /// Report deadlocks (TLC's default; `-deadlock` turns it off).
    pub check_deadlock: bool,
    /// The fingerprint seed (`-fp`).
    pub fp_seed: u64,
    /// Worker threads; any number gives one worker's results.
    pub workers: usize,
    /// Frontier states per batch ([`BATCH`]); any size gives the same
    /// results.
    pub batch: usize,
    /// How often to report progress.
    pub progress_every: Duration,
    /// Where and how often to write checkpoints; none when `None`.
    pub checkpoint: Option<Checkpointing>,
    /// Resume the checkpoint in [`Options::checkpoint`]'s directory rather
    /// than start afresh (`-recover`).
    pub recover: bool,
    /// Stop at the next batch boundary once this is set, after a
    /// checkpoint written there when the run writes checkpoints, due or
    /// not.
    pub stop: Option<Arc<AtomicBool>>,
    /// The run's directory (`-metadir`), where the trace log and the set
    /// of seen states go once they outgrow memory; the checkpoints'
    /// directory when there is one. `None` keeps both in memory, for small
    /// runs and tests: the set's table is then never written out, and once
    /// it is three quarters full every further state goes to one set
    /// beside it behind a single lock, slower with many workers and
    /// bounded only by memory. The command always gives a directory.
    pub metadir: Option<PathBuf>,
    /// Trace log entries kept in memory before they are written to the
    /// run's directory ([`LOG_MEM`]).
    pub log_mem: usize,
    /// The set of seen states' table has 2^`fp_bits` slots of 8 bytes
    /// ([`table_bits`] of `-fpmem`); written to the run's directory as a
    /// sorted run when three quarters full.
    pub fp_bits: u32,
    /// Reachability goals (`-reach`): state predicates defined in the
    /// specification, `~P` for P's negation; each reported with its
    /// shortest trace or as not reached ([`Outcome::goals`]), the search
    /// stopping once all are reached. At most 64.
    pub goals: Vec<String>,
    /// Simulate (`-simulate`) rather than search exhaustively.
    pub simulate: Option<Simulate>,
    /// `-seed`, which `RandomElement` draws from (a simulation's own seed
    /// is [`Simulate::seed`]).
    pub seed: u64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            check_deadlock: true,
            fp_seed: 0,
            workers: 1,
            batch: BATCH,
            progress_every: Duration::from_secs(60),
            checkpoint: None,
            recover: false,
            stop: None,
            metadir: None,
            log_mem: LOG_MEM,
            fp_bits: table_bits(0, FPMEM),
            goals: Vec::new(),
            simulate: None,
            seed: 0,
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
    /// Evaluating an assumption failed: where, and why. TLC reports it as
    /// it reports a false one, with its exit status, whatever the error
    /// (a false `Assert` among them). What kripke does not evaluate yet is
    /// [`Verdict::Error`] instead, a refusal as anywhere else.
    AssumptionFailed(String, String),
    /// An invariant violated by an initial state.
    InvariantViolatedInitial(String),
    /// A property's state predicate (TLC's implied init) false of an
    /// initial state.
    PropertyViolatedInitial(String),
    /// An invariant violated by a reachable state.
    InvariantViolated(String),
    /// A `[][A]_v` property violated by a step.
    ActionPropertyViolated(String),
    /// A liveness property violated by a behavior, the trace a lasso
    /// ([`Outcome::lasso`]).
    TemporalViolated(String),
    /// A liveness property violated by a finite behavior whatever follows
    /// it, found during the search, as TLC finds and reports it: the trace
    /// that behavior.
    TemporalPrefixViolated(String),
    /// A reachable state without successors.
    Deadlock,
    /// An evaluation error, with the trace to the state it happened in.
    Error(EvalError),
    /// Stopped before the end ([`Options::stop`]).
    Stopped,
    /// Every reachability goal ([`Options::goals`]) reached: the search
    /// stops there.
    GoalsReached,
    /// A `POSTCONDITION`, at the place it names, is false after the
    /// search (TLC reports it as an assumption).
    PostconditionFalse(String),
    /// Evaluating a `POSTCONDITION` failed: where, and why.
    PostconditionFailed(String, String),
    /// The search could not go on: a file it needed could not be
    /// written, or it has more states than it can place.
    Failed(StoreError),
}

/// TLC's buckets of the outdegree histogram ([`Outcome::outdegree`]).
pub const OUTDEGREE_BUCKETS: usize = 32;

/// One state of a counterexample and how it was reached.
#[derive(Debug, Clone)]
pub struct Step {
    /// `<Initial predicate>` or the action's label.
    pub label: String,
    /// The state.
    pub state: State,
    /// The state as the configuration's `ALIAS` shows it, `/\ f = v` a
    /// field, when there is one and it gives a record.
    pub alias: Option<String>,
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
    /// For a liveness violation, how the trace's cycle closes.
    pub lasso: Option<LassoEnd>,
    /// How long checking the liveness properties took, when they were
    /// checked.
    pub liveness: Option<Duration>,
    /// The optimistic estimate of a fingerprint collision.
    pub collision: f64,
    /// A digest of the set of states found: the wrapping sum of their
    /// fingerprints (of the view under `VIEW`, of the least permutation
    /// under `SYMMETRY`), the same whatever the order they are found in
    /// and the number of workers (ROADMAP K7).
    pub reached: u128,
    /// The reachability goals ([`Options::goals`]), in order: each with
    /// the shortest trace to a state where it holds, or `None` when the
    /// search ended without one.
    pub goals: Vec<(String, Option<Vec<Step>>)>,
    /// What a simulation found besides TLC's counts.
    pub simulation: Option<Simulation>,
    /// TLC's outdegree histogram: for each expanded state, how many of its
    /// successors in the model were new, the last bucket also counting
    /// more (TLC's workers keep 32 buckets). `None` after recovering a
    /// checkpoint that did not keep it, so that a part is not printed as
    /// the whole.
    pub outdegree: Option<[u64; OUTDEGREE_BUCKETS]>,
    /// What the search wrote to its directory, which a run that ends other
    /// than by a stop removes at the end.
    pub spilled: Spilled,
}

/// What a search wrote to its directory for `-recover`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spilled {
    /// Trace log entries in `log.bin`.
    pub log_entries: u64,
    /// Runs of the set of seen states (`fp-N.bin`).
    pub runs: usize,
}

/// How a liveness counterexample's cycle closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LassoEnd {
    /// The last state steps back to the state at this place in the trace
    /// (from 1), by the action labelled.
    Back {
        /// The state gone back to, from 1.
        to: usize,
        /// The step's action, as TLC labels it.
        label: String,
    },
    /// The last state stutters for ever.
    Stuttering,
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
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// The initial states are computed.
    InitialStates {
        /// Initial states generated.
        generated: u64,
        /// Distinct initial states.
        distinct: u64,
    },
    /// A periodic progress report.
    Progress(Progress),
    /// A checkpoint is being written.
    CheckpointStarted,
    /// The checkpoint is written.
    CheckpointWritten,
    /// The checkpoint could not be written; the search goes on, and the
    /// checkpoint before stays the one in the directory.
    CheckpointFailed(StoreError),
    /// A checkpoint is recovered: distinct states so far, and states to
    /// expand.
    Recovered {
        /// Distinct states found before the checkpoint.
        distinct: u64,
        /// States still to expand.
        left: u64,
    },
    /// A warning, as TLC words it.
    Warning(String),
    /// The liveness properties are planned: TLC's number of branches,
    /// the distinct tableau formulas of their cases.
    LivenessBranches(usize),
    /// The assumptions hold, and the initial states are being computed.
    ComputingInitialStates,
    /// A simulation's initial states are computed: how many.
    ComputedInitialStates(u64),
    /// A simulation's periodic progress report.
    SimulationProgress(SimProgress),
    /// The search is done, and the liveness properties are being checked
    /// on its behaviour graph.
    CheckingLiveness {
        /// The depth of the search.
        depth: u64,
        /// States generated.
        generated: u64,
        /// Distinct states found.
        distinct: u64,
        /// The cases of the properties' normal form, TLC's branches.
        branches: usize,
    },
}

/// The `[A]_v` of a property `[][A]_v`.
/// A part of a property, as TLC divides one (its implied inits,
/// invariants and actions, and the temporal formulas left), each part
/// named as TLC names it: the property's name when it is the whole
/// property, else its location.
enum Part<'a> {
    /// A state predicate, of the initial states.
    Init(String, &'a Expr),
    /// `[]P`, `P` a state predicate: an invariant.
    Invariant(String, &'a Expr),
    /// `[][A]_v`: of every step.
    Step(String, &'a Expr),
    /// Anything else: for liveness.
    Temporal(&'a Expr),
}

/// Where [`split_live`] puts what it divides.
struct LiveParts<'p, 'a> {
    inits: &'p mut Vec<(String, Check<'a>)>,
    invariants: &'p mut Vec<(String, Check<'a>)>,
    steps: &'p mut Vec<(String, Check<'a>)>,
    rest: &'p mut Vec<Live<'a>>,
}

/// A property's expanded formula divided as [`property_parts`] divides
/// its expression: a state predicate of the initial states, `[]` of one an
/// invariant, `[][A]_v` of each step, the rest left to liveness. A part is
/// named by its location, or by the property's name when it is the whole.
fn split_live<'a>(live: Live<'a>, name: &str, whole: bool, out: &mut LiveParts<'_, 'a>) {
    let label = |p: &Pred<'_>| {
        if whole {
            name.to_owned()
        } else {
            p.location().unwrap_or_else(|| p.text.clone())
        }
    };
    match live {
        Live::And(parts) => {
            for part in parts {
                split_live(part, name, false, out);
            }
        }
        Live::Pred(p) if !p.action => out.inits.push((label(&p), Check::Pred(Box::new(p)))),
        Live::Always(inner) => match *inner {
            Live::Pred(p) if !p.action => {
                out.invariants.push((label(&p), Check::Pred(Box::new(p))));
            }
            Live::Pred(p) if p.is_square() => out.steps.push((label(&p), Check::Pred(Box::new(p)))),
            other => out.rest.push(Live::Always(Box::new(other))),
        },
        other => out.rest.push(other),
    }
}

/// The parts of property `e`, conjunctions and definitions without
/// parameters looked through, into `out`.
fn property_parts<'a>(model: &'a Model, name: &str, e: &'a Expr, out: &mut Vec<Part<'a>>) {
    let state_level =
        |x: &Expr| matches!(x.level, None | Some(ExprLevel::Constant | ExprLevel::State));
    let label = || name.to_owned();
    if e.level != Some(ExprLevel::Temporal) {
        if state_level(e) {
            out.push(Part::Init(label(), e));
        } else {
            out.push(Part::Temporal(e));
        }
        return;
    }
    match &e.kind {
        ExprKind::Label { body, .. } => property_parts(model, name, body, out),
        ExprKind::Apply { op, args, .. } => match (op, args.as_slice()) {
            (OpRef::BuiltIn(BuiltIn::And | BuiltIn::ConjList), parts) => {
                for part in parts {
                    if let Arg::Expr(x) = part {
                        let at = x
                            .loc
                            .as_ref()
                            .map_or_else(|| name.to_owned(), ToString::to_string);
                        property_parts(model, &at, x, out);
                    } else {
                        out.push(Part::Temporal(e));
                        return;
                    }
                }
            }
            (OpRef::BuiltIn(BuiltIn::Always), [Arg::Expr(inner)]) => match inner.as_apply() {
                Some((OpRef::BuiltIn(BuiltIn::SquareAct), _, _)) => {
                    out.push(Part::Step(label(), inner));
                }
                _ if state_level(inner) => out.push(Part::Invariant(label(), inner)),
                _ => out.push(Part::Temporal(e)),
            },
            (OpRef::Def(d), []) if model.spec().def(*d).params.is_empty() => {
                property_parts(model, name, &model.spec().def(*d).body, out);
            }
            _ => out.push(Part::Temporal(e)),
        },
        _ => out.push(Part::Temporal(e)),
    }
}

/// A predicate the search checks: an expression of the root module, or
/// a property's predicate with the environment it was written in (under
/// an instance's substitutions: `Refines == A!Spec`).
enum Check<'a> {
    Expr(&'a Expr),
    Pred(Box<Pred<'a>>),
}

impl<'a> Check<'a> {
    fn holds<'v>(
        &'a self,
        model: &'a Model,
        s: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<bool, EvalError>
    where
        'a: 'v,
    {
        match self {
            Self::Expr(e) => model.holds(e, s, arena),
            Self::Pred(p) => model.pred_holds(p, s, None, arena),
        }
    }

    fn holds_on_step<'v>(
        &'a self,
        model: &'a Model,
        s: &[Value<'v>],
        t: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<bool, EvalError>
    where
        'a: 'v,
    {
        match self {
            Self::Expr(e) => model.holds_on_step(e, s, t, arena),
            Self::Pred(p) => model.pred_holds(p, s, Some(t), arena),
        }
    }
}

/// What the configuration asks for, resolved against the model.
struct Plan<'a> {
    init: Vec<&'a Expr>,
    actions: Vec<Action<'a>>,
    invariants: Vec<(String, Check<'a>)>,
    /// Properties' state predicates, of the initial states.
    implied_inits: Vec<(String, Check<'a>)>,
    properties: Vec<(String, Check<'a>)>,
    constraints: Vec<&'a Expr>,
    action_constraints: Vec<&'a Expr>,
    /// `ALIAS`: how a counterexample's states are shown.
    alias: Option<&'a Expr>,
    /// `VIEW`: what of a state its fingerprint is taken of.
    view: Option<&'a Expr>,
    /// The liveness properties, if any.
    live: Option<Liveness<'a>>,
    /// TLC's warning of liveness properties under a specification
    /// without fairness, naming it.
    unfair: Option<String>,
    fingerprints: Fingerprinter,
    check_deadlock: bool,
    /// The reachability goals: name as given, predicate, negated.
    goals: Vec<(String, &'a Expr, bool)>,
    /// `POSTCONDITION`: each name and the body of the definition it names,
    /// evaluated after a search that found nothing.
    postconditions: Vec<(String, &'a Expr)>,
    /// The goals not yet reached, a bit each: phase 1 evaluates only
    /// those. Read while phase 2 of the batch before may still clear
    /// bits, which only spares evaluating a goal reached earlier in
    /// TLC's order.
    goals_left: AtomicU64,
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
        (
            config.view.is_some() && config.symmetry.is_some(),
            "VIEW with SYMMETRY",
        ),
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
    // No initial predicate either: a model of assumptions alone.
    if behavior.next.is_none() && !behavior.init.is_empty() {
        return Err(CheckError::Unsupported(
            "a specification without a next-state action".to_owned(),
        ));
    }
    let mut properties = Vec::new();
    let mut implied_inits = Vec::new();
    let mut implied_invariants = Vec::new();
    let mut liveness = Vec::new();
    for name in &config.properties {
        let mut parts = Vec::new();
        property_parts(model, &name.text, body(model, name)?, &mut parts);
        let mut temporal = Vec::new();
        let mut lives = Vec::new();
        for part in parts {
            match part {
                Part::Init(n, e) => implied_inits.push((n, Check::Expr(e))),
                Part::Invariant(n, e) => implied_invariants.push((n, Check::Expr(e))),
                Part::Step(n, e) => properties.push((n, Check::Expr(e))),
                Part::Temporal(e) => lives.push(model.temporal(e)?),
            }
        }
        // The same division of what is left, expanded: through an
        // instance's substitutions (`Refines == A!Spec`), as TLC divides.
        let whole = lives.len() == 1;
        for live in lives {
            split_live(
                live,
                &name.text,
                whole,
                &mut LiveParts {
                    inits: &mut implied_inits,
                    invariants: &mut implied_invariants,
                    steps: &mut properties,
                    rest: &mut temporal,
                },
            );
        }
        match temporal.len() {
            0 => {}
            1 => liveness.extend(temporal.into_iter().map(|t| (name.text.clone(), t))),
            _ => liveness.push((name.text.clone(), Live::And(temporal))),
        }
    }
    let live = if liveness.is_empty() {
        None
    } else {
        let fairness = behavior
            .fairness
            .iter()
            .map(|f| model.temporal(f))
            .collect::<Result<Vec<_>, _>>()?;
        let mut live = Liveness::new(liveness, fairness)
            .map_err(|e| CheckError::Unsupported(e.to_string()))?;
        if let Some(next) = behavior.next {
            live.mark_next(model, next);
        }
        Some(live)
    };
    let mut perms = Vec::new();
    if let Some(name) = &config.symmetry {
        let arena = Bump::new();
        let set = model.constant(body(model, name)?, &arena)?;
        let items = elements(&set, &arena)
            .map_err(|e| CheckError::Config(format!("SYMMETRY {}: {e}", name.text)))?;
        for perm in items {
            let pairs = perm.pairs().ok_or_else(|| {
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
                map.push((symbol, model.keep_value(&to)));
            }
            perms.push(map);
        }
        perms = subgroup(&perms)
            .map_err(|e| CheckError::Config(format!("SYMMETRY {}: {e}", name.text)))?;
    }
    Ok(Plan {
        init: behavior.init,
        actions: match behavior.next {
            Some(next) => model.split(next)?,
            None => Vec::new(),
        },
        // TLC checks the properties' invariants after the configuration's.
        invariants: config
            .invariants
            .iter()
            .map(|n| Ok((n.text.clone(), Check::Expr(body(model, n)?))))
            .chain(implied_invariants.into_iter().map(Ok))
            .collect::<Result<_, CheckError>>()?,
        implied_inits,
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
        alias: config.alias.as_ref().map(|n| body(model, n)).transpose()?,
        view: config.view.as_ref().map(|n| body(model, n)).transpose()?,
        unfair: match (&live, &config.specification) {
            (Some(_), Some(name)) if behavior.fairness.is_empty() => {
                let at = model
                    .def(&name.text)
                    .and_then(|d| model.spec().def(d).loc.as_ref())
                    .map_or_else(|| "?".to_owned(), ToString::to_string);
                Some(format!(
                    "Temporal properties (PROPERTY or PROPERTIES) are being verified without a \
                     fairness constraint conjoined to the behavior specification {n} defined at \
                     {at}. This may lead to trivial counterexamples in which the system exhibits \
                     infinite stuttering immediately after the initial state. To avoid this, it \
                     is recommended to conjoin a suitable fairness constraint to {n} (compare \
                     Chapter 8, page 87ff of Specifying Systems at \
                     https://lamport.azurewebsites.net/tla/book.html).",
                    n = name.text
                ))
            }
            _ => None,
        },
        // Under `SYMMETRY` or `VIEW` a state stands for others: a tableau's
        // predicates are taken of each very successor, as TLC.
        live: live.map(|mut l| {
            l.actual_targets = !perms.is_empty() || config.view.is_some();
            l
        }),
        fingerprints: Fingerprinter::new(options.fp_seed, perms),
        check_deadlock: options.check_deadlock && config.check_deadlock != Some(false),
        goals: goals(model, options)?,
        postconditions: config
            .postconditions
            .iter()
            .map(|n| Ok((n.text.clone(), body(model, n)?)))
            .collect::<Result<_, CheckError>>()?,
        goals_left: AtomicU64::new(match options.goals.len() {
            64 => u64::MAX,
            n => (1u64 << n) - 1,
        }),
    })
}

/// The reachability goals, resolved: each name, the predicate it names,
/// and whether it is negated (`~P`).
fn goals<'a>(
    model: &'a Model,
    options: &Options,
) -> Result<Vec<(String, &'a Expr, bool)>, CheckError> {
    if options.goals.len() > 64 {
        return Err(CheckError::Config("-reach: more than 64 goals".to_owned()));
    }
    if !options.goals.is_empty() && options.recover {
        return Err(CheckError::Unsupported("-reach with -recover".to_owned()));
    }
    options
        .goals
        .iter()
        .map(|g| {
            let (negated, name) = match g.strip_prefix('~') {
                Some(rest) => (true, rest.trim()),
                None => (false, g.trim()),
            };
            let def = model
                .def(name)
                .ok_or_else(|| CheckError::Config(format!("-reach: no definition {name}")))?;
            Ok((g.clone(), &model.spec().def(def).body, negated))
        })
        .collect()
}

/// The goals not yet reached that hold in `state`, a bit each.
fn goal_bits<'a, 'v>(
    model: &'a Model,
    plan: &Plan<'a>,
    arena: &'v Bump,
    state: &[Value<'v>],
) -> Result<u64, EvalError>
where
    'a: 'v,
{
    let left = plan.goals_left.load(Ordering::Relaxed);
    let mut bits = 0;
    for (i, (_, p, negated)) in plan.goals.iter().enumerate() {
        if left & (1 << i) != 0 && model.holds(p, state, arena)? != *negated {
            bits |= 1 << i;
        }
    }
    Ok(bits)
}

/// The group the permutations `generators` generate, as TLC's
/// `MVPerm.permutationSubgroup` makes it: every composition of them, the
/// identity included, each once. A `SYMMETRY` set need not be a group
/// (`Permutations(Nodes) \cup Permutations(Values)` lacks the
/// permutations that move both), and the least fingerprint is taken over
/// the group.
///
/// # Errors
///
/// [`SymmetryError::NotModelValues`] when a permutation maps a model
/// value to something else.
fn subgroup(
    generators: &[Vec<(Symbol, Value<'static>)>],
) -> Result<Vec<Vec<(Symbol, Value<'static>)>>, SymmetryError> {
    type Perm = BTreeMap<Symbol, Symbol>;
    // Each image's value, to give the group's permutations back as values.
    let mut values: BTreeMap<Symbol, Value<'static>> = BTreeMap::new();
    let mut gens: Vec<Perm> = Vec::new();
    for g in generators {
        let mut perm = Perm::new();
        for (from, to) in g {
            let Value::Model { name, .. } = to else {
                return Err(SymmetryError::NotModelValues);
            };
            values.insert(*name, *to);
            if from != name {
                perm.insert(*from, *name);
            }
        }
        gens.push(perm);
    }
    let compose = |g: &Perm, p: &Perm| -> Perm {
        let mut out = Perm::new();
        for &s in g.keys().chain(p.keys()) {
            let mid = p.get(&s).copied().unwrap_or(s);
            let to = g.get(&mid).copied().unwrap_or(mid);
            if to != s {
                out.insert(s, to);
            }
        }
        out
    };
    let mut group: BTreeSet<Perm> = BTreeSet::from([Perm::new()]);
    let mut frontier: Vec<Perm> = vec![Perm::new()];
    while let Some(p) = frontier.pop() {
        for g in &gens {
            let q = compose(g, &p);
            if group.insert(q.clone()) {
                frontier.push(q);
            }
        }
    }
    Ok(group
        .into_iter()
        .map(|p| {
            p.into_iter()
                .filter_map(|(from, to)| Some((from, *values.get(&to)?)))
                .collect()
        })
        .collect())
}

/// The root module and the modules it extends, directly or not: those
/// whose assumptions TLC checks. A module only instantiated is not one
/// (its assumptions are about its own parameters, not the substitutes).
fn extended(spec: &kripke_ir::Spec) -> Vec<&kripke_ir::Module> {
    let mut out: Vec<&kripke_ir::Module> = Vec::new();
    let mut todo = vec![spec.root_module()];
    while let Some(m) = todo.pop() {
        if out.iter().any(|seen| std::ptr::eq(*seen, m)) {
            continue;
        }
        out.push(m);
        todo.extend(
            m.extends
                .iter()
                .filter_map(|name| spec.modules.iter().find(|x| &x.name == name)),
        );
    }
    // In the export's order, as before.
    spec.modules
        .iter()
        .filter(|m| out.iter().any(|seen| std::ptr::eq(*seen, *m)))
        .collect()
}

/// The fingerprint of `state` under `VIEW`: of the value `view` gives it.
fn view_fingerprint<'v>(
    model: &Model,
    plan: &Plan<'_>,
    view: &Expr,
    state: &[Value<'v>],
    arena: &'v Bump,
) -> Result<Fingerprint, EvalError> {
    let value = model.value_of(view, state, None, arena)?;
    plan.fingerprints
        .of_view(model, &value, arena)
        .map_err(|e| eval_value_error(&e))
}

/// Each step's state as `alias` shows it, as TLC prints a counterexample
/// under `ALIAS`: the record it gives, a field a line, primed variables
/// reading the next step's state (the last step's own). A step whose alias is not a record or
/// fails keeps its state shown as it is.
fn show_alias(model: &Model, alias: &Expr, steps: &mut [Step]) {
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

/// Where the search stopped, for the counterexample: the recorded state
/// to trace back from, and a last state not in the log.
struct Stop {
    verdict: Verdict,
    at: Option<Place>,
    then: Option<State>,
}

/// Each worker's stack.
pub(crate) const WORKER_STACK: usize = 64 << 20;

/// How many frontier states each batch takes by default: enough that the
/// workers seldom wait at a batch's end (16,384 rather than 4,096 took a
/// 12-worker run of `DrF_Vac_Leased` from 9.5 s to 9.1 s), few enough
/// that a batch's successors fit in memory.
pub const BATCH: usize = 16_384;

/// Drops `items` in parallel: freeing states allocated on other threads
/// is most of the cost.
fn free<T: Send>(items: Vec<T>) {
    items.into_par_iter().with_min_len(64).for_each(drop);
}

/// What phase 1 finds for one successor: everything that does not depend
/// on which states have been seen. Phase 2 reads every successor of a
/// batch on one thread, so what is seldom set is boxed apart: 64 bytes a
/// successor, where 288 made reading them most of phase 2 (BASELINE.md,
/// "Phase 2 in TLC's order").
struct Succ {
    /// The state; dropped in phase 1 when its fingerprint was already
    /// seen and nothing needs it again.
    state: Option<State>,
    /// Its fingerprint, when in the model.
    fp: Fingerprint,
    /// Its row for the queue, when it was not seen before this batch: a
    /// range of its frontier state's `rows`.
    row: Option<(u32, u32)>,
    /// Every constraint and action constraint holds.
    in_model: bool,
    /// In the set of seen states' runs on disk, which do not change
    /// during a batch, so phase 2 need not read them again.
    on_disk: bool,
    /// Errors and violations, when there are any.
    rare: Option<Box<Rare>>,
    /// The reachability goals not yet reached that hold in it, a bit
    /// each, when it was not seen before the batch.
    goals: u64,
}

/// What phase 1 seldom finds for a successor.
#[derive(Default)]
struct Rare {
    /// An error deciding the constraints or the fingerprint.
    admit_error: Option<EvalError>,
    /// The first property the step violates (`Ok`), or an error
    /// evaluating one (`Err`).
    property: Option<Result<String, EvalError>>,
    /// The first invariant it violates, or an error evaluating one, when
    /// it was not seen before this batch; phase 2 uses it only if the
    /// successor turns out new in TLC's order.
    invariant: Option<Result<String, EvalError>>,
    /// An error reading the set of seen states' runs on disk.
    store_error: Option<StoreError>,
}

impl Succ {
    fn rare(&mut self) -> &mut Rare {
        self.rare.get_or_insert_with(Box::default)
    }

    fn admit_error(&self) -> Option<&EvalError> {
        self.rare.as_ref()?.admit_error.as_ref()
    }

    fn property(&self) -> Option<&Result<String, EvalError>> {
        self.rare.as_ref()?.property.as_ref()
    }

    fn invariant(&self) -> Option<&Result<String, EvalError>> {
        self.rare.as_ref()?.invariant.as_ref()
    }

    fn store_error(&self) -> Option<&StoreError> {
        self.rare.as_ref()?.store_error.as_ref()
    }
}

/// Phase 1's result for one frontier state.
enum Expanded {
    /// Its successors, their rows for the queue end to end, and its steps
    /// in the behaviour graph when there are liveness properties.
    Successors(Vec<Succ>, Vec<u8>, Option<Box<Steps>>),
    Failed(EvalError),
}

impl Expanded {
    /// Successor `j` and its row.
    fn get(&self, j: usize) -> Option<(&Succ, Option<&[u8]>)> {
        match self {
            Self::Successors(succs, rows, _) => {
                let s = succs.get(j)?;
                let row = s
                    .row
                    .and_then(|(start, end)| rows.get(start as usize..end as usize));
                Some((s, row))
            }
            Self::Failed(_) => None,
        }
    }
}

/// A successor that phase 2 kept, in TLC's order.
struct Kept {
    /// Its frontier state's place in the batch, and its own among that
    /// state's successors.
    i: usize,
    j: usize,
    /// Not seen before (or outside the model): its invariants are checked.
    unseen: bool,
    /// Its place in the trace log, when new and in the model.
    recorded: Option<Place>,
}

/// What stops a batch before phase 4 looks at invariants.
enum Early {
    /// Successor generation failed for frontier state `i`.
    Failed(usize, EvalError),
    /// Frontier state `i` has no successors.
    Deadlock(usize),
    /// Successor `j` of frontier state `i` could not be admitted.
    Admit(usize, EvalError),
    /// The kept successor at this place violates a property.
    Property(usize),
    /// Frontier state `i`'s expansion set `TLCSet("exit", TRUE)`.
    Exit(usize),
}

/// The first frontier state whose steps the behaviour graph does not
/// take: the one a stop is at, or an early stop's (after the state that
/// set the exit, which has its steps).
fn graph_cut(stop: Option<usize>, early: Option<&Early>) -> usize {
    stop.into_iter()
        .chain(match early {
            Some(Early::Failed(i, _) | Early::Deadlock(i) | Early::Admit(i, _)) => Some(*i),
            Some(Early::Exit(i)) => Some(i + 1),
            _ => None,
        })
        .min()
        .unwrap_or(usize::MAX)
}

/// What stops phase 2 after the kept successors, as a stop at frontier
/// state `i`; `None` for a property, which the kept ones stop at.
fn early_stop(early: Early, batch: &Block) -> Option<(usize, Stop)> {
    let at = |i: usize| Some(batch.parent(i));
    Some(match early {
        Early::Failed(i, e) | Early::Admit(i, e) => (i, Search::eval_error(e, at(i))),
        Early::Deadlock(i) => (
            i,
            Stop {
                verdict: Verdict::Deadlock,
                at: at(i),
                then: None,
            },
        ),
        Early::Exit(i) => (
            i,
            Stop {
                verdict: Verdict::Pass,
                at: None,
                then: None,
            },
        ),
        Early::Property(_) => return None,
    })
}

fn eval_value_error(e: &kripke_value::ValueError) -> EvalError {
    EvalError::Eval {
        message: e.to_string(),
        loc: None,
    }
}

/// Phase 1 for one frontier state: its successors, each with its
/// constraints, fingerprint and properties, and its invariants unless it
/// was seen before the batch. The set of states seen does not change
/// during phase 1, so a successor already in it is not new whatever the
/// order: its state is dropped here, on the thread that made it, unless
/// it violates a property (the counterexample ends in it). A successor
/// not in it may still be a duplicate of an earlier one in the batch; its
/// invariants then give the same result as that one's, which TLC's order
/// checks first, so checking them here changes no result.
fn expand<'a, 'h, 'v>(
    model: &'a Model,
    plan: &'a Plan<'a>,
    arena: &'v Bump,
    seen: &FpStore,
    tables: &Tables<'h>,
    row: &[u8],
    level: u64,
) -> Expanded
where
    'a: 'v,
    'h: 'v,
{
    // The parent's indices, and its variables' hashes for successors that
    // keep some variables unchanged (not used under symmetry), from the
    // queue's tables rather than encoded again.
    let (mut ids, mut parent_hashes) = (Vec::new(), Vec::new());
    let Ok(state) = tables.decode(row, &mut ids, &mut parent_hashes, arena) else {
        return Expanded::Failed(EvalError::Eval {
            message: "internal: a queued state does not decode".to_owned(),
            loc: None,
        });
    };
    let mut rows = Vec::new();
    let mut successors = Vec::new();
    // `TLCGet("level")` as TLC has it: the expanded state's depth in the
    // actions and action constraints, the successor's in its constraints
    // and invariants.
    set_level(level);
    let found = model.all_action_states(&plan.actions, state, arena, &mut |t| {
        successors.push(t);
        Ok(())
    });
    if let Err(e) = found {
        return Expanded::Failed(e);
    }
    let succs: Vec<Succ> = successors
        .iter()
        .map(|&t| {
            let mut succ = Succ {
                state: None,
                fp: 0,
                row: None,
                in_model: true,
                on_disk: false,
                rare: None,
                goals: 0,
            };
            let mut hashes = Vec::new();
            let admitted = (|| -> Result<(), EvalError> {
                set_level(level + 1);
                for c in &plan.constraints {
                    if !model.holds(c, t, arena)? {
                        succ.in_model = false;
                        return Ok(());
                    }
                }
                set_level(level);
                for c in &plan.action_constraints {
                    if !model.holds_on_step(c, state, t, arena)? {
                        succ.in_model = false;
                        return Ok(());
                    }
                }
                succ.fp = match plan.view {
                    Some(view) => view_fingerprint(model, plan, view, t, arena)?,
                    None => plan
                        .fingerprints
                        .of_successor(model, state, &parent_hashes, t, &mut hashes, arena)
                        .map_err(|e| eval_value_error(&e))?,
                };
                Ok(())
            })();
            if let Err(e) = admitted {
                succ.rare().admit_error = Some(e);
                return succ;
            }
            set_level(level);
            for (name, p) in &plan.properties {
                match p.holds_on_step(model, state, t, arena) {
                    Ok(true) => {}
                    Ok(false) => {
                        succ.rare().property = Some(Ok(name.clone()));
                        break;
                    }
                    Err(e) => {
                        succ.rare().property = Some(Err(e));
                        break;
                    }
                }
            }
            let known = succ.in_model
                && match seen.seen(succ.fp) {
                    Ok(Seen::No) => false,
                    Ok(Seen::Memory) => true,
                    Ok(Seen::Disk) => {
                        succ.on_disk = true;
                        true
                    }
                    Err(e) => {
                        succ.rare().store_error = Some(e);
                        return succ;
                    }
                };
            if !known {
                set_level(level + 1);
                if let Some(found) = invariants(model, plan, arena, t) {
                    succ.rare().invariant = Some(found);
                }
                if succ.in_model && !plan.goals.is_empty() {
                    match goal_bits(model, plan, arena, t) {
                        Ok(bits) => succ.goals = bits,
                        Err(e) => succ.rare().invariant = Some(Err(e)),
                    }
                }
                if succ.in_model {
                    let start = u32::try_from(rows.len()).unwrap_or(u32::MAX);
                    tables.encode(t, Some(&ids), &hashes, &mut rows);
                    let end = u32::try_from(rows.len()).unwrap_or(u32::MAX);
                    succ.row = Some((start, end));
                }
            }
            // Kept, in the model's arena, only to be reported: the
            // worker's arena is reset when this state is done.
            if succ.property().is_some() || (!known && succ.invariant().is_some()) {
                succ.state = Some(model.keep(t));
            }
            succ
        })
        .collect();
    // The behaviour graph's steps from this state, to its successors in
    // the model and stuttering.
    set_level(level);
    let steps = match &plan.live {
        None => None,
        Some(live) => {
            let to: Vec<(Fingerprint, &[Value<'_>])> = succs
                .iter()
                .zip(&successors)
                .filter(|(s, _)| s.in_model && s.rare.is_none())
                .map(|(s, &t)| (s.fp, t))
                .collect();
            match live.steps(model, state, &to, Some(&successors), arena) {
                Ok(steps) => Some(Box::new(steps)),
                Err(e) => return Expanded::Failed(e),
            }
        }
    };
    Expanded::Successors(succs, rows, steps)
}

/// The first invariant a state violates (`Ok`), or an error evaluating
/// one (`Err`).
fn invariants<'a, 'v>(
    model: &'a Model,
    plan: &Plan<'a>,
    arena: &'v Bump,
    state: &[Value<'v>],
) -> Option<Result<String, EvalError>>
where
    'a: 'v,
{
    for (name, inv) in &plan.invariants {
        match inv.holds(model, state, arena) {
            Ok(true) => {}
            Ok(false) => return Some(Ok(name.clone())),
            Err(e) => return Some(Err(e)),
        }
    }
    None
}

/// Phase 1 of a batch: its successors as [`expand`] finds them, and how
/// many runs of seen states there were when it looked.
struct Ahead {
    expanded: Vec<Expanded>,
    /// Each state whose expansion evaluated `TLCSet("exit", TRUE)`.
    exits: Vec<bool>,
    runs: usize,
}

/// Phase 1 of `batch`, on `pool`'s workers.
fn phase1(
    model: &Model,
    plan: &Plan<'_>,
    pool: &rayon::ThreadPool,
    seen: &FpStore,
    tables: &Tables<'_>,
    batch: &Block,
    level: u64,
) -> Ahead {
    let runs = seen.runs_len();
    let (expanded, exits) = pool.install(|| {
        (0..batch.len())
            .into_par_iter()
            .map_init(Bump::new, |arena, i| {
                // A state's values are freed together when it is done.
                arena.reset();
                // Cleared: an exit set before this state is not its own.
                let _ = take_exit();
                let ex = expand(model, plan, arena, seen, tables, batch.row(i), level);
                (ex, take_exit())
            })
            .unzip()
    });
    Ahead {
        expanded,
        exits,
        runs,
    }
}

/// What phases 2 and 3 write, in TLC's order, beside the next batch's
/// phase 1, which reads only the model, the plan, the queue's tables and
/// the set of seen states.
struct InOrder<'s, 'p> {
    plan: &'s Plan<'p>,
    seen: &'s FpStore,
    graph: &'s mut Graph,
    log: &'s mut TraceLog,
    next: &'s mut Level,
    out: &'s mut Outcome,
    goal_at: &'s mut Vec<Option<Place>>,
}

impl InOrder<'_, '_> {
    /// A new state into the trace log, its digest and the goals it
    /// reaches: its place in the log.
    fn record(&mut self, s: &Succ, parent: Place) -> Result<Place, Stop> {
        self.out.reached = self.out.reached.wrapping_add(s.fp);
        let place = self.log.push(s.fp, parent).map_err(Search::failed)?;
        if s.goals != 0 {
            reach(self.goal_at, self.plan, s.goals, place);
        }
        Ok(place)
    }

    /// Phases 2 and 3 of a batch whose phase 1 is `done`, `after` more
    /// frontier states behind it: in TLC's order, which successors are
    /// new; in TLC's order, the first violation, with the counts as of
    /// that moment. The batch is then freed, by `pool`'s workers if given.
    /// The result is that of one worker taking the states in turn.
    fn finish(
        &mut self,
        batch: &Block,
        done: Ahead,
        level: u64,
        after: usize,
        pool: Option<&rayon::ThreadPool>,
    ) -> Result<(), Stop> {
        let (plan, seen) = (self.plan, self.seen);
        let Ahead {
            expanded,
            exits,
            runs,
        } = done;

        let mut kept: Vec<Kept> = Vec::new();
        let mut early = None;
        'states: for (i, ex) in expanded.iter().enumerate() {
            let succs = match ex {
                Expanded::Failed(e) => {
                    early = Some(Early::Failed(i, e.clone()));
                    break;
                }
                Expanded::Successors(succs, ..) => succs,
            };
            if succs.is_empty() && plan.check_deadlock {
                early = Some(Early::Deadlock(i));
                break;
            }
            for (j, s) in succs.iter().enumerate() {
                if let Some(e) = s.admit_error() {
                    early = Some(Early::Admit(i, e.clone()));
                    break 'states;
                }
                if let Some(e) = s.store_error() {
                    return Err(Search::failed(e.clone()));
                }
                // On disk since phase 1 looked, if runs were written in
                // between: then not in memory, and not to be inserted.
                let later_on_disk = !s.on_disk
                    && s.in_model
                    && seen.on_disk_since(s.fp, runs).map_err(Search::failed)?;
                let unseen = !s.in_model || (!s.on_disk && !later_on_disk && seen.insert(s.fp));
                let recorded = if s.in_model && unseen {
                    Some(self.record(s, batch.parent(i))?)
                } else {
                    None
                };
                kept.push(Kept {
                    i,
                    j,
                    unseen,
                    recorded,
                });
                if s.property().is_some() {
                    early = Some(Early::Property(kept.len() - 1));
                    break 'states;
                }
            }
            // `TLCSet("exit", TRUE)` in this state's expansion: it is done,
            // and the search stops.
            if exits.get(i).copied().unwrap_or(false) {
                early = Some(Early::Exit(i));
                break;
            }
        }

        let succ = |k: &Kept| expanded[k.i].get(k.j).map(|(s, _)| s);

        // The first violation in TLC's order: an invariant of a kept
        // successor, then a property of the same one, then whatever
        // stopped phase 2 after the kept ones. `counted` kept successors
        // are counted; `skip`, violating an invariant, is not queued.
        let mut stop = None;
        let (mut counted, mut skip) = (kept.len(), None);
        for (k, item) in kept.iter().enumerate() {
            let parent = batch.parent(item.i);
            let s = succ(item);
            let state = || s.and_then(|s| s.state);
            if item.unseen
                && let Some(found) = s.and_then(Succ::invariant).cloned()
            {
                stop = Some((
                    item.i,
                    Stop {
                        verdict: match found {
                            Ok(name) => Verdict::InvariantViolated(name),
                            Err(e) => Verdict::Error(e),
                        },
                        at: item.recorded.or(Some(parent)),
                        then: if item.recorded.is_none() {
                            state()
                        } else {
                            None
                        },
                    },
                ));
                (counted, skip) = (k + 1, Some(k));
                break;
            }
            if let Some(Early::Property(at)) = early
                && at == k
            {
                let property = s.and_then(Succ::property).cloned();
                stop = Some((
                    item.i,
                    Stop {
                        verdict: match property {
                            Some(Ok(name)) => Verdict::ActionPropertyViolated(name),
                            Some(Err(e)) => Verdict::Error(e),
                            None => Verdict::Pass,
                        },
                        at: Some(parent),
                        then: state(),
                    },
                ));
                // TLC checks a successor's implied actions before queueing
                // it, and queues none that violates one.
                (counted, skip) = (k + 1, Some(k));
                break;
            }
        }
        // The behaviour graph's steps of each state expanded, in TLC's
        // order, with TLC's early liveness check: after the state's
        // successors' invariants and its deadlock, before the states after
        // it. A run that stops records no more.
        let mut expanded = expanded;
        let other = graph_cut(stop.as_ref().map(|(i, _)| *i), early.as_ref());
        if let Some((i, name)) = self.graph_steps(batch, &mut expanded, other) {
            stop = Some((
                i,
                Stop {
                    verdict: Verdict::TemporalPrefixViolated(name),
                    at: None,
                    then: None,
                },
            ));
            counted = kept.iter().take_while(|k| k.i <= i).count();
            skip = None;
        }
        self.count(&kept[..counted], &expanded, skip, level);
        if stop.is_none() {
            // The successor that failed to be admitted was generated, and
            // so was one not completely specified, as TLC counts them.
            if let Some(
                Early::Admit(..)
                | Early::Failed(
                    _,
                    EvalError::NotSpecified {
                        which: "Successor", ..
                    },
                ),
            ) = early
            {
                self.out.generated += 1;
            }
            stop = early.and_then(|e| early_stop(e, batch));
        }
        // The batch's successors, freed by the workers when they are not
        // busy with the next batch: one thread freeing them, and each
        // finished level, was more than a quarter of a 12-worker run of
        // `DrF_Vac_Leased` before E5 (BASELINE.md).
        match pool {
            Some(pool) => pool.install(|| {
                free(expanded);
                free(kept);
            }),
            None => drop((expanded, kept)),
        }
        match stop {
            Some((i, stop)) => {
                self.out.left = (batch.len() - i - 1 + after + self.next.len()) as u64;
                Err(stop)
            }
            None => Ok(()),
        }
    }

    /// Into the behaviour graph, the steps of the batch's states before
    /// `other` (the first to stop the run otherwise), with TLC's early
    /// liveness check: the first state whose steps settle a violation, and
    /// the property.
    fn graph_steps(
        &mut self,
        batch: &Block,
        expanded: &mut [Expanded],
        other: usize,
    ) -> Option<(usize, String)> {
        let live = self.plan.live.as_ref()?;
        let log = &*self.log;
        for (i, ex) in expanded.iter_mut().enumerate().take(other) {
            let Expanded::Successors(_, _, steps) = ex else {
                continue;
            };
            let Some(steps) = steps.take() else {
                continue;
            };
            let fp_of = |p: Place| log.get(p).map(|(fp, _)| fp);
            if let Some(name) =
                self.graph
                    .add_steps(batch.parent(i), *steps, live, log.len(), &fp_of)
            {
                return Some((i, name));
            }
        }
        None
    }

    /// Counts the kept successors as generated, the recorded ones as
    /// distinct, and queues the recorded ones except `skip`.
    fn count(&mut self, kept: &[Kept], expanded: &[Expanded], skip: Option<usize>, level: u64) {
        self.out.generated += kept.len() as u64;
        // Each expanded state's new successors, TLC's outdegree sample.
        let mut new = vec![0usize; expanded.len()];
        for (k, item) in kept.iter().enumerate() {
            let Some(idx) = item.recorded else { continue };
            if let Some(n) = new.get_mut(item.i) {
                *n += 1;
            }
            self.out.distinct += 1;
            self.out.depth = self.out.depth.max(level + 1);
            // A recorded state was not seen before the batch, so phase 1
            // wrote its row.
            if Some(k) != skip
                && let Some((_, Some(row))) = expanded[item.i].get(item.j)
            {
                self.next.push(idx, row);
            }
        }
        if let Some(buckets) = &mut self.out.outdegree {
            for n in new {
                buckets[n.min(OUTDEGREE_BUCKETS - 1)] += 1;
            }
        }
    }
}

struct Search<'m, 'a, 'h> {
    model: &'m Model,
    plan: &'m Plan<'a>,
    pool: &'m rayon::ThreadPool,
    seen: FpStore,
    log: TraceLog,
    /// Each variable's values, for the queue's rows.
    tables: Tables<'h>,
    /// The behaviour graph, when there are liveness properties.
    graph: Graph,
    /// The next level's states, in TLC's order.
    next: Level,
    out: Outcome,
    writer: Option<Writer>,
    /// Where each reachability goal was first reached, in TLC's order.
    goal_at: Vec<Option<Place>>,
}

/// Notes the goals in `bits` not reached before as reached at `at`.
fn reach(goal_at: &mut [Option<Place>], plan: &Plan<'_>, bits: u64, at: Place) {
    for (i, slot) in goal_at.iter_mut().enumerate() {
        if bits & (1 << i) != 0 && slot.is_none() {
            *slot = Some(at);
            plan.goals_left.fetch_and(!(1 << i), Ordering::Relaxed);
        }
    }
}

impl Search<'_, '_, '_> {
    /// Every goal reached, when there are any: the search stops.
    fn goals_done(&self) -> bool {
        !self.goal_at.is_empty() && self.goal_at.iter().all(Option::is_some)
    }

    /// The search cannot go on: the trace log could not be written.
    fn failed(error: StoreError) -> Stop {
        Stop {
            verdict: Verdict::Failed(error),
            at: None,
            then: None,
        }
    }

    fn eval_error(e: EvalError, at: Option<Place>) -> Stop {
        Stop {
            verdict: Verdict::Error(e),
            at,
            then: None,
        }
    }

    /// An initial state, in TLC's order; `Err` stops the search.
    fn admit_initial(&mut self, state: &[Value<'_>], arena: &Bump) -> Result<(), Stop> {
        let mut in_model = true;
        for c in &self.plan.constraints {
            if !self
                .model
                .holds(c, state, arena)
                .map_err(|e| Self::eval_error(e, None))?
            {
                in_model = false;
                break;
            }
        }
        let mut recorded = None;
        let unseen = if in_model {
            let fp = match self.plan.view {
                Some(view) => view_fingerprint(self.model, self.plan, view, state, arena)
                    .map_err(|e| Self::eval_error(e, None))?,
                None => self
                    .plan
                    .fingerprints
                    .of(self.model, state, arena)
                    .map_err(|e| Self::eval_error(eval_value_error(&e), None))?,
            };
            let new = self.seen.insert(fp);
            if new {
                recorded = Some(self.log.push(fp, ROOT).map_err(Self::failed)?);
                self.out.reached = self.out.reached.wrapping_add(fp);
                self.out.distinct += 1;
                self.out.depth = 1;
            }
            if let Some(place) = recorded
                && !self.plan.goals.is_empty()
            {
                let bits = goal_bits(self.model, self.plan, arena, state)
                    .map_err(|e| Self::eval_error(e, recorded))?;
                reach(&mut self.goal_at, self.plan, bits, place);
            }
            // Each new initial state into the behaviour graph, as TLC adds
            // them (not a duplicate under `SYMMETRY` or `VIEW`).
            if let Some(live) = &self.plan.live
                && new
            {
                let bits = live
                    .initial(self.model, state, arena)
                    .map_err(|e| Self::eval_error(e, recorded))?;
                let log = &self.log;
                self.graph
                    .add_initial(fp, bits, live, log.len(), &|p| log.get(p).map(|(fp, _)| fp));
            }
            new
        } else {
            true
        };
        let found = invariants(self.model, self.plan, arena, state)
            .map(|f| f.map(Verdict::InvariantViolatedInitial))
            .or_else(|| {
                self.plan.implied_inits.iter().find_map(|(name, e)| {
                    match e.holds(self.model, state, arena) {
                        Ok(true) => None,
                        Ok(false) => Some(Ok(Verdict::PropertyViolatedInitial(name.clone()))),
                        Err(e) => Some(Err(e)),
                    }
                })
            });
        if unseen && let Some(found) = found {
            return Err(Stop {
                verdict: found.unwrap_or_else(Verdict::Error),
                at: recorded,
                then: recorded.is_none().then(|| self.model.keep(state)),
            });
        }
        let hashes = if self.plan.fingerprints.symmetric() || self.plan.view.is_some() {
            Vec::new()
        } else {
            self.plan
                .fingerprints
                .variables(self.model, state, arena)
                .map_err(|e| Self::eval_error(eval_value_error(&e), None))?
        };
        if let Some(idx) = recorded {
            let tables = &self.tables;
            self.next
                .push_with(idx, |out| tables.encode(state, None, &hashes, out));
        }
        Ok(())
    }

    fn run(
        &mut self,
        options: &Options,
        recovered: Option<(u64, Vec<Block>)>,
        events: &mut dyn FnMut(Event),
    ) -> Result<(), Stop> {
        let progress_every = options.progress_every;
        let (mut level, mut frontier) = match recovered {
            Some(at) => at,
            None => {
                self.initial(events)?;
                if self.goals_done() {
                    self.out.left = self.next.len() as u64;
                    return Err(Stop {
                        verdict: Verdict::GoalsReached,
                        at: None,
                        then: None,
                    });
                }
                (1, self.next.take())
            }
        };

        let mut last_report = Instant::now();
        loop {
            let mut after: usize = frontier.iter().map(Block::len).sum();
            // Phase 1 of the batch after the one being finished: run on
            // the workers while the main thread finishes this one in TLC's
            // order (ROADMAP K2c), until the level's last batch.
            let mut ahead: Option<Ahead> = None;
            for b in 0..frontier.len() {
                after -= frontier[b].len();
                let Self {
                    model,
                    plan,
                    pool,
                    seen,
                    log,
                    tables,
                    graph,
                    next,
                    out,
                    goal_at,
                    ..
                } = self;
                let (model, plan, pool): (&Model, &Plan<'_>, &rayon::ThreadPool) =
                    (model, plan, pool);
                let (seen, tables): (&FpStore, &Tables<'_>) = (seen, tables);
                let this = match ahead.take() {
                    Some(done) => done,
                    None => phase1(model, plan, pool, seen, tables, &frontier[b], level),
                };
                let mut order = InOrder {
                    plan,
                    seen,
                    graph,
                    log,
                    next,
                    out,
                    goal_at,
                };
                let finished = match frontier.get(b + 1) {
                    Some(following) => pool.in_place_scope(|scope| {
                        scope.spawn(|_| {
                            ahead = Some(phase1(model, plan, pool, seen, tables, following, level));
                        });
                        order.finish(&frontier[b], this, level, after, None)
                    }),
                    None => order.finish(&frontier[b], this, level, after, Some(pool)),
                };
                finished?;
                self.seen.between_batches().map_err(Self::failed)?;
                set_stats(Stats {
                    initial: self.out.initial,
                    generated: self.out.generated,
                    distinct: self.out.distinct,
                    queue: (after + self.next.len()) as u64,
                    diameter: level,
                    ..Stats::default()
                });
                if last_report.elapsed() >= progress_every {
                    last_report = Instant::now();
                    events(Event::Progress(Progress {
                        level,
                        generated: self.out.generated,
                        distinct: self.out.distinct,
                        left: (after + self.next.len()) as u64,
                    }));
                }
                let stop_asked = || {
                    options
                        .stop
                        .as_ref()
                        .is_some_and(|s| s.load(Ordering::Relaxed))
                };
                let stopping = stop_asked();
                let written = self.checkpoint_if_due(level, &frontier[b + 1..], stopping, events);
                if self.goals_done() {
                    self.out.left = (after + self.next.len()) as u64;
                    return Err(Stop {
                        verdict: Verdict::GoalsReached,
                        at: None,
                        then: None,
                    });
                }
                // A stop asked for while the checkpoint was written stops
                // here too, with that checkpoint; one asked for since a
                // boundary without a checkpoint gets its own.
                if stopping || stop_asked() {
                    if !written {
                        self.checkpoint_if_due(level, &frontier[b + 1..], true, events);
                    }
                    self.out.left = (after + self.next.len()) as u64;
                    return Err(Stop {
                        verdict: Verdict::Stopped,
                        at: None,
                        then: None,
                    });
                }
            }
            if self.next.is_empty() {
                return Ok(());
            }
            frontier = self.next.take();
            level += 1;
        }
    }

    /// The initial states, in TLC's order.
    fn initial(&mut self, events: &mut dyn FnMut(Event)) -> Result<(), Stop> {
        let arena = Bump::new();
        let mut initial = Vec::new();
        set_level(0);
        self.model
            .init_states(&self.plan.init, &arena, &mut |s| {
                initial.push(s);
                Ok(())
            })
            .map_err(|e| Self::eval_error(e, None))?;
        set_level(1);
        for s in initial {
            // TLC's progress: the initial states generated so far, before
            // each one, when they are a power of two past 1.
            let so_far = self.out.generated;
            if so_far > 1 && so_far.is_power_of_two() {
                events(Event::ComputedInitialStates(so_far));
            }
            self.out.generated += 1;
            if let Err(stop) = self.admit_initial(s, &arena) {
                self.out.left = self.next.len() as u64;
                return Err(stop);
            }
        }
        self.out.initial = self.out.distinct;
        self.seen.between_batches().map_err(Self::failed)?;
        events(Event::InitialStates {
            generated: self.out.generated,
            distinct: self.out.initial,
        });
        Ok(())
    }

    /// A checkpoint, if one is due, with `rest` of level `level` still to
    /// expand.
    /// Writes a checkpoint at this batch boundary if one is due, or if
    /// the run is `stopping` there and writes checkpoints: a stopped run
    /// then goes on with `-recover` from where it stopped, not from its
    /// last checkpoint, up to an interval back. Whether one was tried.
    fn checkpoint_if_due(
        &mut self,
        level: u64,
        rest: &[Block],
        stopping: bool,
        events: &mut dyn FnMut(Event),
    ) -> bool {
        let Some(writer) = &mut self.writer else {
            return false;
        };
        if !(writer.due() || stopping && writer.writes()) {
            return false;
        }
        events(Event::CheckpointStarted);
        let at = At {
            level,
            initial: self.out.initial,
            generated: self.out.generated,
            distinct: self.out.distinct,
            depth: self.out.depth,
            seen_runs: self.seen.runs_record(),
            outdegree: self.out.outdegree,
        };
        match writer.write(
            self.model,
            at,
            &mut self.log,
            &self.tables,
            (rest, self.next.blocks()),
            self.plan.live.is_some().then_some(&self.graph),
        ) {
            Ok(()) => events(Event::CheckpointWritten),
            Err(e) => events(Event::CheckpointFailed(e)),
        }
        // Tried, written or not: a failure is not tried again at once.
        true
    }

    /// The states from an initial state to the recorded state `at`, then
    /// `then`, rebuilt by running the actions again and matching
    /// fingerprints, as TLC rebuilds a trace.
    fn trace(&self, at: Option<Place>, then: Option<State>) -> Vec<Step> {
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
    fn fingerprint_of(&self, s: &[Value<'_>]) -> Option<Fingerprint> {
        let scratch = Bump::new();
        match self.plan.view {
            Some(view) => view_fingerprint(self.model, self.plan, view, s, &scratch).ok(),
            None => self.plan.fingerprints.of(self.model, s, &scratch).ok(),
        }
    }

    /// The states whose fingerprints are `chain`, an initial state then a
    /// successor of each, rebuilt by running the actions again, as TLC
    /// rebuilds a trace; as far as they are found.
    fn steps_of(&self, chain: &[Fingerprint]) -> Vec<Step> {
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

    /// After a search that found nothing else: the liveness properties
    /// checked on the behaviour graph; a violation's verdict, its lasso as
    /// the trace and how the cycle closes.
    fn check_liveness(&mut self, events: &mut dyn FnMut(Event)) {
        if self.plan.live.is_none() {
            return;
        }
        let branches = self.plan.live.as_ref().map_or(1, Liveness::branches);
        events(Event::CheckingLiveness {
            depth: self.out.depth,
            generated: self.out.generated,
            distinct: self.out.distinct,
            branches,
        });
        let started = Instant::now();
        self.find_lasso();
        self.out.liveness = Some(started.elapsed());
    }

    /// The liveness check itself: a violation's verdict, lasso and trace
    /// into the outcome.
    fn find_lasso(&mut self) {
        let Some(live) = &self.plan.live else {
            return;
        };
        let places = usize::try_from(self.log.len()).unwrap_or(usize::MAX);
        let log = &self.log;
        let Some(lasso) = self
            .graph
            .check(live, places, &|p| log.get(p).map(|(fp, _)| fp))
        else {
            return;
        };
        let chain: Vec<Fingerprint> = lasso
            .path
            .iter()
            .filter_map(|&p| self.log.get(p).map(|(fp, _)| fp))
            .collect();
        let steps = self.steps_of(&chain);
        let end = match lasso.back {
            None => LassoEnd::Stuttering,
            Some(k) => {
                let want = chain.get(k).copied();
                let label = steps
                    .last()
                    .and_then(|last| self.successor(last.state, |s| self.fingerprint_of(s) == want))
                    .map_or_else(|| "<?>".to_owned(), |s| s.label);
                LassoEnd::Back { to: k + 1, label }
            }
        };
        self.out.verdict = Verdict::TemporalViolated(lasso.property);
        self.out.trace = steps;
        self.out.lasso = Some(end);
    }

    /// The first successor of `from`, by action, that `matches`.
    /// A successor not completely specified, as TLC reports it: with the
    /// label of the action that made it, the first in TLC's order that
    /// leaves a variable without a value from the trace's last state.
    fn label_unspecified(&self, verdict: &mut Verdict) {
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

    fn successor(&self, from: State, matches: impl Fn(&[Value<'_>]) -> bool) -> Option<Step> {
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
    // What `TLCGet("config")` reports, and the seed `RandomElement` takes.
    kripke_eval::set_run(kripke_eval::Run {
        simulate: options
            .simulate
            .as_ref()
            .map(|s| (s.depth, s.traces.unwrap_or(0))),
        deadlock: plan.check_deadlock,
        workers: options.workers.max(1) as u64,
        seed: options.simulate.as_ref().map_or(options.seed, |s| s.seed),
    });
    // TLC's order: its warnings, the liveness branches, the assumptions,
    // then the initial states.
    if let Some(warning) = &plan.unfair {
        events(Event::Warning(warning.clone()));
    }
    if plan.live.is_some() && config.symmetry.is_some() {
        events(Event::Warning(
            "Declaring symmetry during liveness checking is dangerous. It might cause TLC to miss \
             violations of the stated liveness properties. Please check liveness without symmetry \
             defined."
                .to_owned(),
        ));
    }
    if let Some(live) = &plan.live {
        events(Event::LivenessBranches(live.branches()));
    }
    let empty = Outcome {
        verdict: Verdict::Pass,
        initial: 0,
        generated: 0,
        distinct: 0,
        left: 0,
        depth: 0,
        trace: Vec::new(),
        lasso: None,
        liveness: None,
        collision: 0.0,
        reached: 0,
        goals: Vec::new(),
        simulation: None,
        outdegree: Some([0; OUTDEGREE_BUCKETS]),
        spilled: Spilled::default(),
    };
    for module in extended(model.spec()) {
        for assume in &module.assumes {
            let at = || {
                assume
                    .body
                    .loc
                    .as_ref()
                    .or(assume.loc.as_ref())
                    .map_or_else(|| "?".to_owned(), ToString::to_string)
            };
            let verdict = match model.constant(&assume.body, &Bump::new()) {
                Ok(Value::Bool(true)) => continue,
                Ok(_) => Verdict::AssumptionFalse(at()),
                // What kripke does not evaluate yet is a refusal, as
                // anywhere else, not TLC's report of a failed assumption.
                Err(e @ EvalError::Unsupported { .. }) => Verdict::Error(e),
                Err(e) => Verdict::AssumptionFailed(at(), e.to_string()),
            };
            return Ok(Outcome { verdict, ..empty });
        }
    }
    if let Some(sim) = &options.simulate {
        let mut out = simulate::simulate(model, &plan, options, sim, empty, events)?;
        if let Some(s) = &out.simulation {
            set_stats(Stats {
                generated: out.generated,
                traces: s.traces,
                level_mean: s.lengths.0,
                level_variance: s.lengths.1,
                ..Stats::default()
            });
        }
        if out.verdict == Verdict::Pass
            && let Some(verdict) = postconditions(model, &plan)
        {
            out.verdict = verdict;
        }
        if let Some(alias) = plan.alias {
            show_alias(model, alias, &mut out.trace);
        }
        return Ok(out);
    }
    if !options.recover {
        events(Event::ComputingInitialStates);
    }
    if plan.init.is_empty() {
        // Assumptions alone (`Model::behavior`): no initial state.
        events(Event::InitialStates {
            generated: 0,
            distinct: 0,
        });
        return Ok(empty);
    }
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(options.workers.max(1))
        // Evaluation recurses with the specification's expressions and
        // recursive definitions; 2 MB, the default, ran out on deep ones.
        // Reserved, not used, until a worker needs it.
        .stack_size(WORKER_STACK)
        .build()
        .map_err(|e| CheckError::Unsupported(format!("{} workers: {e}", options.workers)))?;
    // The run's directory: the checkpoints', or `-metadir`'s.
    let dir = options
        .checkpoint
        .as_ref()
        .map(|c| c.dir.clone())
        .or_else(|| options.metadir.clone());
    // The queue's tables' values, for the whole search.
    let herd = Herd::new();
    let mut search = Search {
        model,
        plan: &plan,
        pool: &pool,
        seen: FpStore::new(options.fp_bits, dir.clone()),
        log: TraceLog::new(dir.clone(), options.log_mem),
        tables: Tables::new(model.variables().len(), &herd),
        graph: plan.live.as_ref().map_or_else(Graph::default, Graph::new),
        next: Level::new(options.batch),
        out: empty,
        writer: None,
        goal_at: vec![None; options.goals.len()],
    };
    let recovered = match (&options.checkpoint, options.recover) {
        (Some(cfg), true) => {
            // The set of seen states, rebuilt from the log, its runs
            // written as it fills, as between batches.
            // The runs the checkpoint records, reopened, hold the log's
            // first fingerprints; only the rest go into the set again.
            let covered = search
                .seen
                .restore_runs(&checkpoint::seen_runs(&cfg.dir))
                .unwrap_or(0);
            let (seen, mut store_error, mut n) = (&mut search.seen, None, 0usize);
            let mut reached = 0u128;
            let mut read = 0u64;
            let r = checkpoint::recover(model, cfg.clone(), options.log_mem, &herd, &mut |fp| {
                reached = reached.wrapping_add(fp);
                read += 1;
                if read <= covered {
                    return;
                }
                seen.insert(fp);
                n += 1;
                if n.is_multiple_of(options.batch.max(1))
                    && store_error.is_none()
                    && let Err(e) = seen.between_batches()
                {
                    store_error = Some(e);
                }
            })
            .map_err(CheckError::Checkpoint)?;
            if let Some(e) = store_error.or_else(|| search.seen.between_batches().err()) {
                return Err(CheckError::Checkpoint(e));
            }
            search.log = r.log;
            let fingerprints = &plan.fingerprints;
            let hash = |v: &Value<'_>| -> Result<u128, CheckError> {
                if fingerprints.symmetric() {
                    return Ok(0);
                }
                let h = fingerprints
                    .variables(model, std::slice::from_ref(v), &Bump::new())
                    .map_err(|e| CheckError::Checkpoint(StoreError::Mismatch(e.to_string())))?;
                Ok(h.first().copied().unwrap_or(0))
            };
            search.tables = Tables::from_snapshot(r.values, &herd, &hash)?;
            search.next = Level::from_blocks(r.next, options.batch);
            search.out.initial = r.initial;
            search.out.generated = r.generated;
            search.out.distinct = r.distinct;
            search.out.depth = r.depth;
            search.out.reached = reached;
            search.out.outdegree = r.outdegree.as_slice().try_into().ok();
            // The behaviour graph so far, which a run with liveness
            // properties goes on with.
            if plan.live.is_some() {
                search.graph = r.graph.ok_or_else(|| {
                    CheckError::Checkpoint(StoreError::Mismatch(
                        "the checkpoint holds no behaviour graph (it was taken without liveness properties)"
                            .to_owned(),
                    ))
                })?;
            }
            search.writer = Some(r.writer);
            events(Event::Recovered {
                distinct: r.distinct,
                left: (r.rest.iter().map(Block::len).sum::<usize>() + search.next.len()) as u64,
            });
            Some((r.level, r.rest))
        }
        (None, true) => {
            return Err(CheckError::Checkpoint(StoreError::Mismatch(
                "no checkpoint directory given".to_owned(),
            )));
        }
        (Some(cfg), false) => {
            search.writer = Some(Writer::new(cfg.clone()));
            None
        }
        (None, false) => None,
    };
    match search.run(options, recovered, events) {
        Err(stop) => {
            search.out.trace = match (&stop.verdict, search.graph.prefix.take()) {
                (Verdict::TemporalPrefixViolated(_), Some(places)) => {
                    let chain: Vec<Fingerprint> = places
                        .iter()
                        .filter_map(|&p| search.log.get(p).map(|(fp, _)| fp))
                        .collect();
                    search.steps_of(&chain)
                }
                _ => search.trace(stop.at, stop.then),
            };
            let mut verdict = stop.verdict;
            search.label_unspecified(&mut verdict);
            search.out.verdict = verdict;
        }
        Ok(()) => search.check_liveness(events),
    }
    // `POSTCONDITION`, after a search (and liveness check) that found
    // nothing, with its final counts, as TLC.
    set_stats(Stats {
        initial: search.out.initial,
        generated: search.out.generated,
        distinct: search.out.distinct,
        queue: search.out.left,
        diameter: search.out.depth,
        ..Stats::default()
    });
    if search.out.verdict == Verdict::Pass
        && let Some(verdict) = postconditions(model, &plan)
    {
        search.out.verdict = verdict;
    }
    // Each goal's trace, to the first state in TLC's order where it holds.
    search.out.goals = plan
        .goals
        .iter()
        .zip(&search.goal_at)
        .map(|((name, _, _), at)| (name.clone(), at.map(|p| search.trace(Some(p), None))))
        .collect();
    if let Some(alias) = plan.alias {
        show_alias(model, alias, &mut search.out.trace);
        for (_, trace) in &mut search.out.goals {
            if let Some(t) = trace {
                show_alias(model, alias, t);
            }
        }
    }
    search.out.collision =
        Fingerprinter::collision_estimate(search.out.distinct, search.seen.bits_kept());
    search.out.spilled = Spilled {
        log_entries: search.log.on_disk(),
        runs: search.seen.runs_len(),
    };
    // The log and the runs closed before their files go, for Windows.
    let Search { out, log, seen, .. } = search;
    drop((log, seen));
    if out.verdict != Verdict::Stopped
        && let Some(dir) = &dir
    {
        checkpoint::remove_run_files(dir);
    }
    Ok(out)
}

/// The first `POSTCONDITION` that is false or fails, as its verdict;
/// evaluated after a search or simulation that found nothing, with
/// `TLCGet("stats")` set to its final counts, as TLC.
fn postconditions(model: &Model, plan: &Plan<'_>) -> Option<Verdict> {
    for (_, body) in &plan.postconditions {
        let at = body
            .loc
            .as_ref()
            .map_or_else(|| "?".to_owned(), ToString::to_string);
        match model.constant(body, &Bump::new()) {
            Ok(Value::Bool(true)) => {}
            Ok(_) => return Some(Verdict::PostconditionFalse(at)),
            Err(e @ EvalError::Unsupported { .. }) => return Some(Verdict::Error(e)),
            Err(e) => return Some(Verdict::PostconditionFailed(at, e.to_string())),
        }
    }
    None
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod search_tests;
