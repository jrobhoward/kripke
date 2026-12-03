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

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use kripke_cfg::Config;
use kripke_eval::{
    Counts, EvalError, Model, State, Stats, output, set_counts, set_level, set_stats,
    set_thread_stack,
};
use kripke_ir::{Assume, ExprKind};
use kripke_value::{Bump, Herd, Value};
use rayon::prelude::*;

use crate::checkpoint::{self, At, Checkpointing, Writer};
use crate::dump::{Dump, DumpOptions};
use crate::error::{CheckError, StoreError};
use crate::fingerprint::{Fingerprint, Fingerprinter};
use crate::fpstore::FpStore;
use crate::fpstore::{FPMEM, table_bits};
use crate::liveness::{Graph, Liveness};
use crate::queue::{Block, Frontier, Level, OnDisk, Tables};
use crate::queue::{QUEUE_MEM, TABLE_LIMIT};
use crate::tracelog::{LOG_MEM, Place, ROOT, TraceLog};

mod expand;
mod in_order;
mod plan;
mod simulate;
mod trace;

use expand::{
    Ahead, Early, End, Expanded, Kept, Stop, Succ, early_stop, eval_value_error, free, graph_cut,
    invariant_error_in, invariants, phase1, property_error_in,
};
use in_order::InOrder;
use plan::{Plan, extended, goal_bits, plan};
#[cfg(fuzzing)]
pub(crate) use trace::chain;
use trace::{Printed, release, show, view_fingerprint};

/// Each worker's stack.
pub(crate) const WORKER_STACK: usize = 64 << 20;

/// How many frontier states each batch takes by default: enough that the
/// workers seldom wait at a batch's end (16,384 rather than 4,096 took a
/// 12-worker run of `DrF_Vac_Leased` from 9.5 s to 9.1 s), few enough
/// that a batch's successors fit in memory.
pub const BATCH: usize = 16_384;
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
    /// Bytes of a level's waiting states kept in memory before its blocks
    /// are written to the run's directory ([`QUEUE_MEM`]; `-queuemem`): the
    /// level being expanded and the next being filled each keep that many.
    pub queue_mem: usize,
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
    /// Write the states found, or the state graph, to a file (`-dump`).
    pub dump: Option<DumpOptions>,
    /// Write a counterexample found as a TLA+ module to each of these
    /// files (`-dumpTrace tla`).
    pub dump_trace: Vec<PathBuf>,
    /// Go on after an invariant's violation, reporting each violating
    /// state as it is found (`-continue`), rather than stop at the first.
    pub continue_after: bool,
    /// `-view` and `-difftrace`: how a counterexample's states are printed.
    pub shown: Shown,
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
            queue_mem: QUEUE_MEM,
            fp_bits: table_bits(0, FPMEM),
            goals: Vec::new(),
            simulate: None,
            seed: 0,
            continue_after: false,
            shown: Shown::default(),
            dump: None,
            dump_trace: Vec::new(),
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
    /// What `Print` printed while the state was found again in the
    /// trace's rebuild, which TLC prints before the state.
    pub printed: Vec<String>,
    /// Shown as a value, a `VIEW`'s under `-view`: TLC prints no blank
    /// line after it, as it does after a state.
    pub bare: bool,
}

/// How a counterexample's states are printed, as TLC's options ask.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shown {
    /// `-view`: each state as the configuration's `VIEW` gives it.
    pub view: bool,
    /// `-difftrace`: of each state after the first, only the variables
    /// that changed; a search's last state in full.
    pub diff: bool,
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
    /// How many of the trace's states TLC rebuilds before it prints the
    /// behavior's header (each state's `Print` output, [`Step::printed`],
    /// before the header for these, before the state for the rest): all
    /// but the last when the trace ends at a state, all but the last two
    /// when it ends at a step.
    pub trace_head: usize,
    /// What `Print` printed in TLC's runs after the trace is printed: the
    /// whole rebuild again after a violation, the last step's again after
    /// an invariant's or a successor's error, the failing action's for a
    /// successor not completely specified.
    pub trace_after: Vec<String>,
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
    /// Where an evaluation error ([`Verdict::Error`]) happened, when TLC
    /// frames it by where.
    pub error_in: Option<ErrorIn>,
    /// The files asked for (`-dump`, `-dumpTrace`) that could not be written
    /// at the end of the run.
    pub unwritten: Vec<StoreError>,
}

/// Where an evaluation error happened, for TLC's frame of its report.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorIn {
    /// Evaluating an invariant: TLC heads the error with `Evaluating
    /// invariant Name failed.`, or, at an initial state, prints no
    /// behavior and counts the state as left on the queue.
    Invariant {
        /// The invariant.
        name: String,
        /// Whether at an initial state.
        initial: bool,
        /// Whether TLC's replay of the error, the expanded state's later
        /// successors, meets another error: TLC then exits with 75, not
        /// 76.
        replay_fails: bool,
    },
    /// Evaluating an action property: `Evaluating action property Name
    /// failed.`
    ActionProperty(String),
    /// The next-state action, or a successor's constraints: TLC reports an
    /// error of its evaluator ([`EvalError::by_evaluator`]) as a Java
    /// exception, and the behavior up to the successor.
    Next {
        /// Whether the liveness check's evaluation of the state whose
        /// expansion failed, with the successors found before the error,
        /// fails too (an action under fairness that fails there): TLC then
        /// exits with 255 for an error of its evaluator, not 75.
        liveness_fails: bool,
    },
    /// A constraint at an initial state: TLC follows an error of its
    /// evaluator with the state.
    InitialConstraint,
    /// The liveness check's evaluation of a state or step past the initial
    /// states: TLC reports a standard module's error as a Java exception
    /// (`tlc2.tool.EvalException`) with no behavior and no counts, and
    /// exits with 255.
    Liveness,
}

/// What a search wrote to its directory for `-recover`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spilled {
    /// Trace log entries in `log.bin`.
    pub log_entries: u64,
    /// Runs of the set of seen states (`fp-N.bin`).
    pub runs: usize,
    /// Blocks of the queue written to its files (`queue-N.bin`) during the
    /// search, which are removed as their levels are expanded.
    pub queue_blocks: u64,
}

/// How a liveness counterexample's cycle closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LassoEnd {
    /// The last state steps back to the state at this place in the trace
    /// (from 1), by the action labeled.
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
    /// A level is expanded: its number, the counts at its end, and the
    /// states queued for the next level (`left`). Not sent for a level the
    /// search stops in; TLC prints nothing for it.
    LevelDone(Progress),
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
    /// An invariant violated with `-continue`: TLC's lines for it, its
    /// behavior rebuilt; the search goes on.
    Violation(Vec<String>),
    /// The search is done, and the liveness properties are being checked
    /// on its behavior graph.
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

struct Search<'m, 'a, 'h> {
    model: &'m Model,
    plan: &'m Plan<'a>,
    pool: &'m rayon::ThreadPool,
    seen: FpStore,
    log: TraceLog,
    /// Each variable's values, for the queue's rows.
    tables: Tables<'h>,
    /// The behavior graph, when there are liveness properties.
    graph: Graph,
    /// The next level's states, in TLC's order.
    next: Level,
    out: Outcome,
    writer: Option<Writer>,
    /// Where each reachability goal was first reached, in TLC's order.
    goal_at: Vec<Option<Place>>,
    /// The widest level so far: its states and its blocks' bytes.
    widest: (usize, usize),
    /// Violations found with `-continue`, to report at the batch's end.
    violations: Vec<Violated>,
    /// `-dump`'s file, being written.
    dump: Option<Dump>,
}

/// An invariant's violation with `-continue`: the invariant, and where
/// the violating state is, as a [`Stop`] says it.
pub(super) struct Violated {
    name: String,
    initial: bool,
    at: Option<Place>,
    then: Option<State>,
}

/// The files a search writes at its end: `-dump`'s finished, and with
/// `-dumpTrace tla` the counterexample of a violation, as TLC writes it. One
/// that cannot be written is recorded in [`Outcome::unwritten`]: what the
/// search found is reported all the same.
fn write_files(search: &mut Search<'_, '_, '_>, options: &Options, model: &Model, plan: &Plan<'_>) {
    if let Some(dump) = search.dump.take()
        && let Err(e) = dump.finish()
    {
        search.out.unwritten.push(e);
    }
    if !matches!(
        search.out.verdict,
        Verdict::InvariantViolated(_)
            | Verdict::InvariantViolatedInitial(_)
            | Verdict::PropertyViolatedInitial(_)
            | Verdict::ActionPropertyViolated(_)
            | Verdict::Deadlock
            | Verdict::TemporalViolated(_)
    ) {
        return;
    }
    for path in &options.dump_trace {
        let name = path
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let text = crate::dump::trace_module(
            &name,
            model,
            &plan.actions,
            &search.out.trace,
            search.out.lasso.as_ref(),
        );
        if let Err(e) = std::fs::write(path, text) {
            search.out.unwritten.push(StoreError::io(path, &e));
        }
    }
}

/// The empty set of seen states of a run with `options`, its runs in `dir`:
/// with checkpoints written, runs merged away stay until the next names
/// the merged one.
fn seen_store(options: &Options, dir: Option<PathBuf>) -> FpStore {
    let mut seen = FpStore::new(options.fp_bits, dir);
    if options
        .checkpoint
        .as_ref()
        .is_some_and(|c| c.every != Duration::MAX)
    {
        seen.keep_for_checkpoints();
    }
    seen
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
            error_in: None,
            verdict: Verdict::Failed(error),
            at: None,
            then: None,
        }
    }

    fn eval_error(e: EvalError, at: Option<Place>) -> Stop {
        Stop {
            error_in: None,
            verdict: Verdict::Error(e),
            at,
            then: None,
        }
    }

    /// An initial state, in TLC's order; `Err` stops the search.
    fn admit_initial(&mut self, state: &[Value<'_>], arena: &Bump) -> Result<(), Stop> {
        // TLC's depth is 1 once an initial state is generated, kept by the
        // constraints or not.
        self.out.depth = self.out.depth.max(1);
        let mut in_model = true;
        for c in &self.plan.constraints {
            let holds = self.model.holds(c, state, arena).map_err(|e| Stop {
                error_in: Some(Box::new(ErrorIn::InitialConstraint)),
                verdict: Verdict::Error(e),
                at: None,
                then: Some(self.model.keep(state)),
            })?;
            if !holds {
                in_model = false;
                break;
            }
        }
        let mut recorded = None;
        let unseen = if in_model {
            let fp = match self.plan.view {
                Some(view) => view_fingerprint(self.model, self.plan, view, state, 1, arena)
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
                if let Some(dump) = &mut self.dump {
                    dump.initial(fp, &self.model.show_state(state))
                        .map_err(Self::failed)?;
                }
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
            // Each new initial state into the behavior graph, as TLC adds
            // them (not a duplicate under `SYMMETRY` or `VIEW`).
            if let Some(live) = &self.plan.live
                && new
            {
                // TLC reports its evaluator's error here as at an initial
                // state's constraint (and exits with 0, which kripke does
                // not copy), a standard module's as the liveness check's.
                // Queued, as TLC adds it to the behavior graph: the
                // counts it reads there.
                if self.plan.counts_in_liveness {
                    set_counts(Some(Counts {
                        generated: self.out.generated,
                        distinct: self.out.distinct,
                        queue: self.out.distinct,
                    }));
                }
                let bits = live.initial(self.model, state, arena);
                set_counts(None);
                let bits = bits.map_err(|e| Stop {
                    error_in: Some(Box::new(if e.by_evaluator() {
                        ErrorIn::InitialConstraint
                    } else {
                        ErrorIn::Liveness
                    })),
                    verdict: Verdict::Error(e),
                    at: recorded,
                    then: None,
                })?;
                let log = &self.log;
                self.graph
                    .add_initial(fp, bits, live, log.len(), &|p| log.get(p).map(|(fp, _)| fp));
            }
            new
        } else {
            true
        };
        let found = invariants(self.model, self.plan, arena, state)
            .map(|f| {
                let at = invariant_error_in(&f, true, false);
                f.map(Verdict::InvariantViolatedInitial)
                    .map_err(|(_, e)| (at, e))
            })
            .or_else(|| {
                self.plan.implied_inits.iter().find_map(|(name, e)| {
                    match e.holds(self.model, state, arena) {
                        Ok(true) => None,
                        Ok(false) => Some(Ok(Verdict::PropertyViolatedInitial(name.clone()))),
                        Err(e) => Some(Err((None, e))),
                    }
                })
            });
        if unseen && let Some(found) = found {
            // With `-continue` a violated invariant is reported and the
            // state queued like any other.
            if let (true, Ok(Verdict::InvariantViolatedInitial(name))) =
                (self.plan.continue_after, &found)
            {
                self.violations.push(Violated {
                    name: name.clone(),
                    initial: true,
                    at: recorded,
                    then: Some(self.model.keep(state)),
                });
            } else {
                let (error_in, verdict) = match found {
                    Ok(v) => (None, v),
                    Err((at, e)) => (at, Verdict::Error(e)),
                };
                return Err(Stop {
                    error_in,
                    verdict,
                    at: recorded,
                    then: recorded.is_none().then(|| self.model.keep(state)),
                });
            }
        }
        let symmetric = self.plan.fingerprints.symmetric() && self.plan.view.is_none();
        let hashes = if self.plan.view.is_some() {
            Vec::new()
        } else if symmetric {
            self.plan
                .fingerprints
                .images(self.model, state, None, arena)
                .map_err(|e| Self::eval_error(eval_value_error(&e), None))?
        } else {
            self.plan
                .fingerprints
                .variables(self.model, state, arena)
                .map_err(|e| Self::eval_error(eval_value_error(&e), None))?
        };
        if let Some(idx) = recorded {
            let tables = &self.tables;
            self.next.push_with(idx, |out| {
                if symmetric {
                    tables.encode_with_images(state, None, &hashes, out);
                } else {
                    tables.encode(state, None, &hashes, out);
                }
            });
        }
        Ok(())
    }

    fn run(
        &mut self,
        options: &Options,
        recovered: Option<(u64, Frontier)>,
        events: &mut dyn FnMut(Event),
    ) -> Result<End, Stop> {
        let progress_every = options.progress_every;
        let (mut level, mut frontier) = match recovered {
            Some(at) => at,
            None => {
                self.initial(events)?;
                self.tables_full()?;
                if self.goals_done() {
                    self.out.left = self.next.len() as u64;
                    return Ok(End::GoalsReached);
                }
                (1, self.next.take())
            }
        };

        let mut last_report = Instant::now();
        loop {
            let mut after: usize = frontier.states_from(0);
            // Phase 1 of the batch after the one being finished: run on
            // the workers while the main thread finishes this one in TLC's
            // order (ROADMAP K2c), until the level's last batch.
            let mut ahead: Option<Ahead> = None;
            // A block an earlier error left out of memory is expanded as
            // an empty one would be; the error stops the search first.
            let none = Block::default();
            for b in 0..frontier.blocks() {
                after -= frontier.states(b);
                // This block and the next, read back from the queue's
                // file if they were written there (ROADMAP K3b).
                frontier.load(b).map_err(Self::failed)?;
                frontier.load(b + 1).map_err(Self::failed)?;
                // Without the next batch's phase 1 beside this one's phase
                // 2 where liveness reads the counts: its lookups must see
                // every state this one adds.
                let (batch, following) = (
                    frontier.block(b).unwrap_or(&none),
                    frontier
                        .block(b + 1)
                        .filter(|_| !self.plan.counts_in_liveness),
                );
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
                    violations,
                    dump,
                    ..
                } = self;
                let (model, plan, pool): (&Model, &Plan<'_>, &rayon::ThreadPool) =
                    (model, plan, pool);
                let (seen, tables): (&FpStore, &Tables<'_>) = (seen, tables);
                let this = match ahead.take() {
                    Some(done) => done,
                    None => phase1(model, plan, pool, (seen, None), tables, batch, level),
                };
                // The next batch's phase 1 leaves to this one the states
                // this one has claimed.
                let before = this.claims.clone();
                let mut order = InOrder {
                    plan,
                    seen,
                    graph,
                    log,
                    next,
                    out,
                    goal_at,
                    violations,
                    dump,
                    model,
                };
                let finished = match following {
                    Some(following) => pool.in_place_scope(|scope| {
                        scope.spawn(|_| {
                            ahead = Some(phase1(
                                model,
                                plan,
                                pool,
                                (seen, Some(&before)),
                                tables,
                                following,
                                level,
                            ));
                        });
                        order.finish(batch, this, level, after, None)
                    }),
                    None => order.finish(batch, this, level, after, Some(pool)),
                };
                finished?;
                self.report_violations(events);
                self.between_batches()?;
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
                let written = self.checkpoint_if_due(level, (&frontier, b + 1), stopping, events);
                if self.goals_done() {
                    self.out.left = (after + self.next.len()) as u64;
                    return Ok(End::GoalsReached);
                }
                // A stop asked for while the checkpoint was written stops
                // here too, with that checkpoint; one asked for since a
                // boundary without a checkpoint gets its own.
                if stopping || stop_asked() {
                    if !written {
                        self.checkpoint_if_due(level, (&frontier, b + 1), true, events);
                    }
                    self.out.left = (after + self.next.len()) as u64;
                    return Ok(End::Stopped);
                }
                // Expanded: its rows are freed.
                frontier.release(b);
            }
            events(Event::LevelDone(Progress {
                level,
                generated: self.out.generated,
                distinct: self.out.distinct,
                left: self.next.len() as u64,
            }));
            if self.next.is_empty() {
                return Ok(End::Finished);
            }
            if self.next.len() > self.widest.0 {
                self.widest = (self.next.len(), self.next.bytes());
            }
            frontier = self.next.take();
            level += 1;
        }
    }

    /// With `KRIPKE_MEMORY_REPORT` set: what the search held at its end,
    /// as a note, for finding where a wide run's memory is (ROADMAP K3b).
    fn memory_report(&self) {
        if std::env::var_os("KRIPKE_MEMORY_REPORT").is_none() {
            return;
        }
        let sizes = self.tables.sizes();
        let total: usize = sizes.iter().sum();
        let mut largest: Vec<(usize, &str)> = sizes
            .iter()
            .zip(self.model.variables())
            .map(|(n, &v)| (*n, self.model.spec().decl(v).name.as_str()))
            .collect();
        largest.sort_unstable_by(|a, b| b.cmp(a));
        let largest: Vec<String> = largest
            .iter()
            .take(8)
            .map(|(n, name)| format!("{name} {n}"))
            .collect();
        kripke_eval::output::note(&format!(
            "kripke: memory: {} distinct states; the queue's tables hold {total} values \
             ({}); the widest level {} \
             states in {} bytes of rows in memory; {} blocks of the queue written to disk, {} \
             bytes as {}; {} fingerprint runs on disk.",
            self.out.distinct,
            largest.join(", "),
            self.widest.0,
            self.widest.1,
            self.next.written(),
            self.next.packed().0,
            self.next.packed().1,
            self.seen.runs_len(),
        ));
    }

    /// The set of seen states at a batch boundary: moved into its table,
    /// or written as a run, on the workers' threads.
    /// Each violation `-continue` went on after, its behavior rebuilt and
    /// sent as TLC's lines.
    fn report_violations(&mut self, events: &mut dyn FnMut(Event)) {
        for v in std::mem::take(&mut self.violations) {
            let (verdict, mut trace) = if v.initial {
                let steps = v
                    .then
                    .map(|state| Step {
                        label: "<Initial predicate>".to_owned(),
                        state,
                        alias: None,
                        printed: Vec::new(),
                        bare: false,
                    })
                    .into_iter()
                    .collect();
                (Verdict::InvariantViolatedInitial(v.name), steps)
            } else {
                (Verdict::InvariantViolated(v.name), self.trace(v.at, v.then))
            };
            show(self.model, self.plan, &mut trace, Printed::Search);
            events(Event::Violation(crate::report::violation_lines(
                self.model, &verdict, &trace,
            )));
        }
    }

    /// Fails the run when a variable's table has no index left for a new
    /// value: the rows written since hold another value's.
    fn tables_full(&self) -> Result<(), Stop> {
        let Some(var) = self.tables.full() else {
            return Ok(());
        };
        let variable = self
            .model
            .variables()
            .get(var)
            .map_or_else(String::new, |&v| self.model.spec().decl(v).name.clone());
        Err(Self::failed(StoreError::TableFull {
            variable,
            limit: u64::from(TABLE_LIMIT),
        }))
    }

    fn between_batches(&mut self) -> Result<(), Stop> {
        self.tables_full()?;
        if let Some(e) = self.next.take_error() {
            return Err(Self::failed(e));
        }
        let (pool, seen) = (self.pool, &mut self.seen);
        pool.install(|| seen.between_batches())
            .map_err(Self::failed)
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
        // What checking a state makes (its constraints, fingerprint and
        // invariants) is not kept past it: without this arena, reset after
        // each state, it stayed until the last initial state was checked,
        // 9 GB on tlaplus/Examples' MCBakery (3.4 million initial states).
        let mut scratch = Bump::new();
        for s in initial {
            // TLC's progress: the initial states generated so far, before
            // each one, when they are a power of two past 1.
            let so_far = self.out.generated;
            if so_far > 1 && so_far.is_power_of_two() {
                events(Event::ComputedInitialStates(so_far));
            }
            self.out.generated += 1;
            let admitted = self.admit_initial(s, &scratch);
            scratch.reset();
            if let Err(stop) = admitted {
                // TLC counts the state whose invariant failed to evaluate
                // as queued; one that violates it, not.
                let queued = matches!(stop.error_in.as_deref(), Some(ErrorIn::Invariant { .. }));
                self.out.left = self.next.len() as u64 + u64::from(queued);
                return Err(stop);
            }
            self.report_violations(events);
        }
        self.out.initial = self.out.distinct;
        self.between_batches()?;
        // The counts the first level's states read, as TLC has them once
        // the initial states are queued.
        set_stats(Stats {
            initial: self.out.initial,
            generated: self.out.generated,
            distinct: self.out.distinct,
            queue: self.next.len() as u64,
            ..Stats::default()
        });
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
        rest: (&Frontier, usize),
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
            (rest, &self.next),
            self.plan.live.is_some().then_some(&self.graph),
        ) {
            Ok(()) => {
                self.seen.checkpoint_written();
                events(Event::CheckpointWritten);
            }
            Err(e) => events(Event::CheckpointFailed(e)),
        }
        // Tried, written or not: a failure is not tried again at once.
        true
    }

    /// After a search that found nothing else: the liveness properties
    /// checked on the behavior graph; a violation's verdict, its lasso as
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
        let mut steps = self.steps_of(&chain);
        release(&mut steps);
        let depth = steps.len() as u64 + 1;
        let end = match lasso.back {
            None => LassoEnd::Stuttering,
            Some(k) => {
                let want = chain.get(k).copied();
                let label = steps
                    .last()
                    .and_then(|last| {
                        self.successor(last.state, |s| self.fingerprint_of(s, depth) == want)
                    })
                    .map_or_else(|| "<?>".to_owned(), |s| s.label);
                LassoEnd::Back { to: k + 1, label }
            }
        };
        self.out.verdict = Verdict::TemporalViolated(lasso.property);
        self.out.trace = steps;
        self.out.lasso = Some(end);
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
        aril: options.simulate.as_ref().map_or(0, |s| s.aril),
        fp: options.fp_seed,
    });
    // TLC's order: its warnings, the liveness branches, the assumptions,
    // then the initial states.
    for warning in &plan.level_warnings {
        events(Event::Warning(warning.clone()));
    }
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
        trace_head: 0,
        trace_after: Vec::new(),
        lasso: None,
        liveness: None,
        collision: 0.0,
        reached: 0,
        goals: Vec::new(),
        simulation: None,
        outdegree: Some([0; OUTDEGREE_BUCKETS]),
        spilled: Spilled::default(),
        error_in: None,
        unwritten: Vec::new(),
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
            let Some(verdict) = assumption_verdict(model, assume, at) else {
                continue;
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
        show(model, &plan, &mut out.trace, Printed::Simulation);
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
        // So that a recursion too deep for it is an error, not an overflow.
        .start_handler(|_| set_thread_stack(WORKER_STACK))
        .build()
        .map_err(|e| CheckError::Workers {
            workers: options.workers,
            why: e.to_string(),
        })?;
    // The run's directory: the checkpoints', or `-metadir`'s.
    let dir = options
        .checkpoint
        .as_ref()
        .map(|c| c.dir.clone())
        .or_else(|| options.metadir.clone());
    // Where the queue's blocks go past its budget.
    let queue_disk = dir.clone().map(|dir| OnDisk::new(dir, options.queue_mem));
    // The queue's tables' values, for the whole search.
    let herd = Herd::new();
    // A state a batch where liveness reads the search's counts, so that
    // each state's are TLC's (`Plan::counts_in_liveness`).
    let batch = if plan.counts_in_liveness {
        1
    } else {
        options.batch
    };
    let mut search = Search {
        model,
        plan: &plan,
        pool: &pool,
        seen: seen_store(options, dir.clone()),
        log: TraceLog::new(dir.clone(), options.log_mem),
        tables: Tables::new(model.variables().len(), &herd).whole_states(model.symbols()),
        graph: plan.live.as_ref().map_or_else(Graph::default, Graph::new),
        next: Level::on_disk(batch, queue_disk.clone()),
        out: empty,
        writer: None,
        goal_at: vec![None; options.goals.len()],
        widest: (0, 0),
        violations: Vec::new(),
        dump: options
            .dump
            .as_ref()
            .map(|d| Dump::open(d, plan.actions.iter().map(|a| a.label.clone()).collect()))
            .transpose()
            .map_err(CheckError::Dump)?,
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
            // The states to expand, a block at a time into the level being
            // expanded and the next, which keep what fits in memory and
            // write the rest to the queue's files again.
            let mut rest = Level::on_disk(batch, queue_disk.clone());
            let mut levels = [&mut rest, &mut search.next];
            let r = checkpoint::recover(
                model,
                cfg.clone(),
                options.log_mem,
                &herd,
                &mut |fp| {
                    reached = reached.wrapping_add(fp);
                    read += 1;
                    if read <= covered {
                        return;
                    }
                    seen.insert(fp);
                    n += 1;
                    if n.is_multiple_of(batch.max(1))
                        && store_error.is_none()
                        && let Err(e) = pool.install(|| seen.between_batches())
                    {
                        store_error = Some(e);
                    }
                },
                &mut |next, block| levels[usize::from(next)].extend(std::slice::from_ref(&block)),
            )
            .map_err(CheckError::Checkpoint)?;
            let last = || pool.install(|| search.seen.between_batches()).err();
            let queued = |rest: &mut Level| rest.take_error();
            if let Some(e) = store_error.or_else(last).or_else(|| queued(&mut rest)) {
                return Err(CheckError::Checkpoint(e));
            }
            let frontier = rest.take();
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
            search.tables =
                Tables::from_snapshot(r.values, &herd, &hash)?.whole_states(model.symbols());
            search.out.initial = r.initial;
            search.out.generated = r.generated;
            search.out.distinct = r.distinct;
            search.out.depth = r.depth;
            search.out.reached = reached;
            search.out.outdegree = r.outdegree.as_slice().try_into().ok();
            // The behavior graph so far, which a run with liveness
            // properties goes on with.
            if plan.live.is_some() {
                search.graph = r.graph.ok_or_else(|| {
                    CheckError::Checkpoint(StoreError::Mismatch(
                        "the checkpoint holds no behavior graph (it was taken without liveness properties)"
                            .to_owned(),
                    ))
                })?;
            }
            search.writer = Some(r.writer);
            events(Event::Recovered {
                distinct: r.distinct,
                left: (frontier.states_from(0) + search.next.len()) as u64,
            });
            Some((r.level, frontier))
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
                    let mut steps = search.steps_of(&chain);
                    release(&mut steps);
                    steps
                }
                _ => search.trace(stop.at, stop.then),
            };
            let mut verdict = stop.verdict;
            let unspecified = search.label_unspecified(&mut verdict);
            search.out.verdict = verdict;
            search.out.error_in = stop.error_in.map(|b| *b);
            search.rebuild_order(stop.then.is_some(), unspecified);
        }
        Ok(End::Finished) => search.check_liveness(events),
        Ok(End::GoalsReached) => search.out.verdict = Verdict::GoalsReached,
        Ok(End::Stopped) => search.out.verdict = Verdict::Stopped,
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
        .map(|((name, _, _), at)| {
            let trace = at.map(|p| {
                let mut steps = search.trace(Some(p), None);
                release(&mut steps);
                steps
            });
            (name.clone(), trace)
        })
        .collect();
    let printed = if search.out.lasso.is_some() {
        Printed::Lasso
    } else {
        Printed::Search
    };
    show(model, &plan, &mut search.out.trace, printed);
    if output::to_user_sink() {
        output::print_all(&std::mem::take(&mut search.out.trace_after));
    }
    for (_, trace) in &mut search.out.goals {
        if let Some(t) = trace {
            show(model, &plan, t, Printed::Search);
        }
    }
    write_files(&mut search, options, model, &plan);
    search.out.collision =
        Fingerprinter::collision_estimate(search.out.distinct, search.seen.bits_kept());
    search.memory_report();
    search.out.spilled = Spilled {
        log_entries: search.log.on_disk(),
        runs: search.seen.runs_len(),
        queue_blocks: search.next.written(),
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

/// The verdict of an `ASSUME` that does not hold, `None` when it holds; `at`
/// names its place.
fn assumption_verdict(model: &Model, assume: &Assume, at: impl Fn() -> String) -> Option<Verdict> {
    let verdict = match model.constant(&assume.body, &Bump::new()) {
        Ok(Value::Bool(true)) => return None,
        Ok(Value::Bool(false)) => Verdict::AssumptionFalse(at()),
        // A value that is no boolean: TLC's error, naming the
        // assumption by its semantic node, a numeral as itself.
        Ok(_) => {
            let node = match assume.body.kind {
                ExprKind::Num(n) => n.to_string(),
                _ => at(),
            };
            Verdict::AssumptionFailed(
                node.clone(),
                format!("TLC expected a boolean value, but did not find one. {node}"),
            )
        }
        // What kripke does not evaluate yet is a refusal, as
        // anywhere else, not TLC's report of a failed assumption.
        Err(e @ EvalError::Unsupported { .. }) => Verdict::Error(e),
        Err(e) => Verdict::AssumptionFailed(at(), e.to_string()),
    };
    Some(verdict)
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
