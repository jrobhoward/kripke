//! Phase 1 of a batch: each state expanded on the workers into its
//! successors, their fingerprints, invariants and constraints, and what
//! stops the batch early (a deadlock, an evaluation error).

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kripke_eval::{Counts, EvalError, Model, State, set_counts, set_level, stats, take_exit};
use kripke_value::{Bump, Value};

use crate::error::StoreError;
use crate::fingerprint::{Fingerprint, Folded};
use crate::fpstore::{FpStore, Seen};
use crate::liveness::Steps;
use crate::queue::{Block, Tables};
use crate::tracelog::Place;

use super::*;

/// How a search ended that found nothing to report on the way: every
/// state expanded (liveness is checked next), every goal reached, or
/// stopped when asked.
pub(super) enum End {
    Finished,
    GoalsReached,
    Stopped,
}

/// An error evaluating a named invariant or property (or a goal, unnamed).
pub(super) type Failed = (Option<String>, EvalError);

/// Where an invariant's result, if an error evaluating it, happened.
pub(super) fn invariant_error_in(
    found: &Result<String, Failed>,
    initial: bool,
    replay_fails: bool,
) -> Option<Box<ErrorIn>> {
    match found {
        Err((Some(name), _)) => Some(Box::new(ErrorIn::Invariant {
            name: name.clone(),
            initial,
            replay_fails,
        })),
        _ => None,
    }
}

/// Where an action property's result, if an error evaluating it, happened.
pub(super) fn property_error_in(found: Option<&Result<String, Failed>>) -> Option<Box<ErrorIn>> {
    match found {
        Some(Err((Some(name), _))) => Some(Box::new(ErrorIn::ActionProperty(name.clone()))),
        _ => None,
    }
}

/// Where the search stopped on a violation or an error, for the
/// counterexample: the recorded state to trace back from, and a last
/// state not in the log.
pub(super) struct Stop {
    /// Where an evaluation error happened, for its report (boxed: rare,
    /// and `Stop` is every search step's error).
    pub(super) error_in: Option<Box<ErrorIn>>,
    pub(super) verdict: Verdict,
    pub(super) at: Option<Place>,
    pub(super) then: Option<State>,
}

/// Drops `items` in parallel: freeing states allocated on other threads
/// is most of the cost.
pub(super) fn free<T: Send>(items: Vec<T>) {
    items.into_par_iter().with_min_len(64).for_each(drop);
}

/// What phase 1 finds for one successor: everything that does not depend
/// on which states have been seen. Phase 2 reads every successor of a
/// batch on one thread, so what is seldom set is boxed apart: 64 bytes a
/// successor, where 288 made reading them most of phase 2 (BASELINE.md,
/// "Phase 2 in TLC's order").
pub(super) struct Succ {
    /// The state; dropped in phase 1 when its fingerprint was already
    /// seen and nothing needs it again.
    pub(super) state: Option<State>,
    /// Its fingerprint, when in the model.
    pub(super) fp: Fingerprint,
    /// Its row for the queue, when it was not seen before this batch: a
    /// range of its frontier state's `rows`.
    pub(super) row: Option<(u32, u32)>,
    /// Every constraint and action constraint holds.
    pub(super) in_model: bool,
    /// In the set of seen states' runs on disk, which do not change
    /// during a batch, so phase 2 need not read them again.
    pub(super) on_disk: bool,
    /// Errors and violations, when there are any.
    pub(super) rare: Option<Box<Rare>>,
    /// The reachability goals not yet reached that hold in it, a bit
    /// each, when it was not seen before the batch.
    pub(super) goals: u64,
    /// Not seen before this batch, and another successor of the batch
    /// with its fingerprint has its invariants and goals ([`Claims`]):
    /// they were not evaluated of this one.
    pub(super) elsewhere: bool,
}

/// What phase 1 seldom finds for a successor.
#[derive(Default)]
pub(super) struct Rare {
    /// An error deciding the constraints or the fingerprint.
    pub(super) admit_error: Option<EvalError>,
    /// The first property the step violates (`Ok`), or an error
    /// evaluating one (`Err`).
    pub(super) property: Option<Result<String, Failed>>,
    /// The first invariant it violates, or an error evaluating one (or a
    /// goal), when it was not seen before this batch; phase 2 uses it only
    /// if the successor turns out new in TLC's order.
    pub(super) invariant: Option<Result<String, Failed>>,
    /// An error reading the set of seen states' runs on disk.
    pub(super) store_error: Option<StoreError>,
}

impl Succ {
    fn rare(&mut self) -> &mut Rare {
        self.rare.get_or_insert_with(Box::default)
    }

    pub(super) fn admit_error(&self) -> Option<&EvalError> {
        self.rare.as_ref()?.admit_error.as_ref()
    }

    pub(super) fn property(&self) -> Option<&Result<String, Failed>> {
        self.rare.as_ref()?.property.as_ref()
    }

    pub(super) fn invariant(&self) -> Option<&Result<String, Failed>> {
        self.rare.as_ref()?.invariant.as_ref()
    }

    pub(super) fn store_error(&self) -> Option<&StoreError> {
        self.rare.as_ref()?.store_error.as_ref()
    }
}

/// Which successor of a batch has each new state's invariants and goals.
///
/// Phase 1 cannot know which occurrence of a state is the first in TLC's
/// order to be new, so it used to check the invariants of every successor
/// not yet in the set of seen states: of each of a state's occurrences in
/// the batch, where TLC checks a new state once (on `MCBoulanger`, whose
/// states are each generated six times, invariants were three quarters of
/// one worker's time). A worker now claims a successor's fingerprint here
/// before checking it, and leaves it to the claimer when it is claimed
/// already; phase 2 takes the result from the claimer for whichever
/// occurrence is first in order, the invariants' value being the state's,
/// whoever evaluates it. A fingerprint claimed in the batch before, whose
/// phase 2 runs beside this one's phase 1, is in the set of seen states
/// by this batch's phase 2 and needs no check at all.
pub(super) struct Claims {
    shards: Vec<Mutex<Claimed>>,
}

/// Each claimed fingerprint's claimer: its state's place in the batch and
/// its own among that state's successors.
type Claimed = HashMap<Fingerprint, (u32, u32), Folded>;

/// Shards of a batch's claims.
const CLAIM_SHARDS: usize = 64;

impl Claims {
    fn new() -> Self {
        Self {
            shards: (0..CLAIM_SHARDS).map(|_| Mutex::default()).collect(),
        }
    }

    fn shard(&self, fp: Fingerprint) -> MutexGuard<'_, Claimed> {
        self.shards[(fp >> 122) as usize % CLAIM_SHARDS]
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Claims `fp` for the successor at `at` (its state's place in the
    /// batch and its own among the successors): whether it was unclaimed.
    fn claim(&self, fp: Fingerprint, at: (usize, usize)) -> bool {
        let at = (
            u32::try_from(at.0).unwrap_or(u32::MAX),
            u32::try_from(at.1).unwrap_or(u32::MAX),
        );
        match self.shard(fp).entry(fp) {
            Entry::Occupied(_) => false,
            Entry::Vacant(v) => {
                v.insert(at);
                true
            }
        }
    }

    fn contains(&self, fp: Fingerprint) -> bool {
        self.shard(fp).contains_key(&fp)
    }

    /// The successor that claimed `fp`.
    pub(super) fn claimer(&self, fp: Fingerprint) -> Option<(usize, usize)> {
        self.shard(fp)
            .get(&fp)
            .map(|&(i, j)| (i as usize, j as usize))
    }
}

/// A batch's claims, with those of the batch before when its phase 2
/// runs beside this one's phase 1.
pub(super) struct Batch<'c> {
    pub(super) own: &'c Claims,
    pub(super) before: Option<&'c Claims>,
}

impl Batch<'_> {
    /// Claims `fp` for the successor at `at`: whether its invariants are
    /// this successor's to check. Not when the batch before claimed it:
    /// that batch's phase 2 puts it in the set of seen states, or stops
    /// the search, before this batch's phase 2 asks.
    fn claim(&self, fp: Fingerprint, at: (usize, usize)) -> bool {
        !self.before.is_some_and(|b| b.contains(fp)) && self.own.claim(fp, at)
    }
}

/// Phase 1's result for one frontier state.
pub(super) enum Expanded {
    /// Its successors, their rows for the queue end to end, its steps in
    /// the behavior graph when there are liveness properties, and each
    /// successor's action when `-dump` labels or colors them (else none),
    /// and how many states `\cdot` made in the middle of its steps, which
    /// TLC counts among the states generated; and an error met after
    /// these successors were found, which stops the search after them,
    /// with whether the state's steps then fail too ([`LiveToo`]).
    Successors(
        Vec<Succ>,
        Vec<u8>,
        Option<Box<Steps>>,
        Vec<u16>,
        u64,
        FailedAfter,
    ),
    /// Its expansion failed before any successor was found.
    Failed(EvalError, LiveToo),
    /// Its steps in the behavior graph failed to evaluate: an error of
    /// the liveness check, which TLC reports apart, after its successors
    /// (and their rows) are counted and queued, as TLC's worker adds a
    /// state to the behavior graph once its successors are.
    LiveFailed(EvalError, Vec<Succ>, Vec<u8>),
}

impl Expanded {
    /// The index of successor `j`'s action, when phase 1 recorded it.
    pub(super) fn action(&self, j: usize) -> Option<usize> {
        match self {
            Self::Successors(_, _, _, actions, ..) => actions.get(j).map(|&a| usize::from(a)),
            _ => None,
        }
    }

    /// Successor `j` and its row.
    pub(super) fn get(&self, j: usize) -> Option<(&Succ, Option<&[u8]>)> {
        match self {
            Self::Successors(succs, rows, ..) => {
                let s = succs.get(j)?;
                let row = s
                    .row
                    .and_then(|(start, end)| rows.get(start as usize..end as usize));
                Some((s, row))
            }
            Self::LiveFailed(_, succs, rows) => {
                let s = succs.get(j)?;
                let row = s
                    .row
                    .and_then(|(start, end)| rows.get(start as usize..end as usize));
                Some((s, row))
            }
            Self::Failed(..) => None,
        }
    }
}

/// A successor that phase 2 kept, in TLC's order.
pub(super) struct Kept {
    /// Its frontier state's place in the batch, and its own among that
    /// state's successors.
    pub(super) i: usize,
    pub(super) j: usize,
    /// Not seen before (or outside the model): its invariants are checked.
    pub(super) unseen: bool,
    /// Its place in the trace log, when new and in the model.
    pub(super) recorded: Option<Place>,
    /// The successor of the batch whose invariants and goals are its own:
    /// itself, or the one that claimed its fingerprint ([`Claims`]).
    pub(super) checked: (usize, usize),
}

/// Whether a state whose expansion failed fails the liveness check's
/// evaluation of its steps too: TLC adds the state to the behavior graph
/// all the same, with the successors found before the error, and when
/// that fails (an action under fairness that fails at the state) exits
/// with the first error's code rather than its replay's.
pub(super) type LiveToo = bool;

/// An error met after a state's successors were found, and whether its
/// steps fail too.
pub(super) type FailedAfter = Option<Box<(EvalError, LiveToo)>>;

/// What stops a batch before phase 4 looks at invariants.
pub(super) enum Early {
    /// Successor generation failed for frontier state `i`.
    Failed(usize, EvalError, LiveToo),
    /// Frontier state `i`'s steps in the behavior graph failed.
    Live(usize, EvalError),
    /// Frontier state `i` has no successors.
    Deadlock(usize),
    /// A successor of frontier state `i` could not be admitted: the
    /// error, and the successor, the behavior's last state.
    Admit(usize, EvalError, Option<State>),
    /// The kept successor at this place violates a property.
    Property(usize),
    /// Frontier state `i`'s expansion set `TLCSet("exit", TRUE)`.
    Exit(usize),
}

/// The first frontier state whose steps the behavior graph does not
/// take: the one a stop is at, or an early stop's (after the state that
/// set the exit, which has its steps).
pub(super) fn graph_cut(stop: Option<usize>, early: Option<&Early>) -> usize {
    stop.into_iter()
        .chain(match early {
            Some(
                Early::Failed(i, ..) | Early::Live(i, _) | Early::Deadlock(i) | Early::Admit(i, ..),
            ) => Some(*i),
            Some(Early::Exit(i)) => Some(i + 1),
            _ => None,
        })
        .min()
        .unwrap_or(usize::MAX)
}

/// What stops phase 2 after the kept successors, as a stop at frontier
/// state `i`; `None` for a property, which the kept ones stop at.
pub(super) fn early_stop(early: Early, batch: &Block) -> Option<(usize, Stop)> {
    let at = |i: usize| Some(batch.parent(i));
    Some(match early {
        Early::Failed(i, e, live) => (i, next_error(e, at(i), None, live)),
        Early::Live(i, e) => (
            i,
            Stop {
                error_in: Some(Box::new(ErrorIn::Liveness)),
                verdict: Verdict::Error(e),
                at: at(i),
                then: None,
            },
        ),
        Early::Admit(i, e, then) => (i, next_error(e, at(i), then, false)),
        Early::Deadlock(i) => (
            i,
            Stop {
                error_in: None,
                verdict: Verdict::Deadlock,
                at: at(i),
                then: None,
            },
        ),
        Early::Exit(i) => (
            i,
            Stop {
                error_in: None,
                verdict: Verdict::Pass,
                at: None,
                then: None,
            },
        ),
        Early::Property(_) => return None,
    })
}

/// A stop at an error in the next-state action or a successor's
/// constraints, after `at`, and at the successor `then` if there is one.
fn next_error(e: EvalError, at: Option<Place>, then: Option<State>, live: LiveToo) -> Stop {
    Stop {
        error_in: Some(Box::new(ErrorIn::Next {
            liveness_fails: live,
        })),
        verdict: Verdict::Error(e),
        at,
        then,
    }
}

pub(super) fn eval_value_error(e: &kripke_value::ValueError) -> EvalError {
    EvalError::Eval {
        message: e.to_string(),
        loc: None,
        by: kripke_eval::Raised::Evaluator,
    }
}

/// Phase 1 for one frontier state: its successors, each with its
/// constraints, fingerprint and properties, and its invariants unless it
/// was seen before the batch. The set of states seen does not change
/// during phase 1, so a successor already in it is not new whatever the
/// order: its state is dropped here, on the thread that made it, unless
/// it violates a property (the counterexample ends in it). A successor
/// not in it may still be a duplicate of another in the batch, or of one
/// in the batch before: its invariants are then that one's, checked once
/// ([`Claims`]), and phase 2 takes them for whichever is first in TLC's
/// order.
pub(super) fn expand<'a, 'h, 'v>(
    model: &'a Model,
    plan: &'a Plan<'a>,
    arena: &'v Bump,
    (seen, claims): (&FpStore, &Batch<'_>),
    tables: &Tables<'h>,
    (i, row): (usize, &[u8]),
    level: u64,
) -> Expanded
where
    'a: 'v,
    'h: 'v,
{
    // The parent's indices, and its variables' hashes for successors that
    // keep some variables unchanged, from the queue's tables rather than
    // encoded again (under symmetry, its images' hashes, below).
    let (mut ids, mut parent_hashes) = (Vec::new(), Vec::new());
    let Ok(state) = tables.decode(row, &mut ids, &mut parent_hashes, arena) else {
        return Expanded::Failed(
            EvalError::Eval {
                message: "internal: a queued state does not decode".to_owned(),
                loc: None,
                by: kripke_eval::Raised::Operator,
            },
            false,
        );
    };
    let mut rows = Vec::new();
    let mut successors = Vec::new();
    // `TLCGet("level")` as TLC has it: the expanded state's depth in the
    // actions and action constraints, the successor's in its constraints
    // and invariants.
    set_level(level);
    // Each successor's action, for `-dump`'s labels and colors: the
    // actions walked one by one, as `all_action_states` walks them.
    let mut actions: Vec<u16> = Vec::new();
    let _ = kripke_eval::take_middles();
    // An error in an action: the successors found before it are checked
    // and queued, as TLC hands each successor on as it finds it.
    let found = if plan.dump_actions {
        plan.actions.iter().enumerate().try_for_each(|(k, action)| {
            let k = u16::try_from(k).unwrap_or(u16::MAX);
            model.action_states(action, state, arena, &mut |t| {
                successors.push(t);
                actions.push(k);
                Ok(())
            })
        })
    } else {
        model.all_action_states(&plan.actions, state, arena, &mut |t| {
            successors.push(t);
            Ok(())
        })
    };
    let mut failed_after = match found {
        Ok(()) => None,
        Err(e) if successors.is_empty() => {
            let live = live_too(model, plan, &e, state, &[], arena);
            return Expanded::Failed(e, live);
        }
        Err(e) => Some(Box::new((e, false))),
    };
    let middles = kripke_eval::take_middles();
    // Under symmetry, the parent's images, from the queue's tables or
    // hashed once for all its successors, which take the hashes of their
    // unchanged variables from them; if they fail, each successor is
    // hashed whole and reports it.
    if plan.view.is_none() && plan.fingerprints.symmetric() && !successors.is_empty() {
        parent_hashes = tables.images(&ids).unwrap_or_else(|| {
            plan.fingerprints
                .images(model, state, None, arena)
                .unwrap_or_default()
        });
    }
    let succs: Vec<Succ> = successors
        .iter()
        .enumerate()
        .map(|(j, &t)| {
            let mut succ = Succ {
                state: None,
                fp: 0,
                row: None,
                in_model: true,
                on_disk: false,
                rare: None,
                goals: 0,
                elsewhere: false,
            };
            let mut hashes = Vec::new();
            // Past the constraints: an error is then the fingerprint's.
            let mut fingerprinting = false;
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
                fingerprinting = true;
                succ.fp = match plan.view {
                    Some(view) => view_fingerprint(model, plan, view, t, level + 1, arena)?,
                    None => plan
                        .fingerprints
                        .of_successor(model, state, &parent_hashes, t, &mut hashes, arena)
                        .map_err(|e| eval_value_error(&e))?,
                };
                Ok(())
            })();
            if let Err(e) = admitted {
                succ.rare().admit_error = Some(e);
                // A constraint's error ends the behavior at the successor,
                // as TLC reports it; a fingerprint's at its parent.
                if !fingerprinting {
                    succ.state = Some(model.keep(t));
                }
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
                        succ.rare().property = Some(Err((Some(name.clone()), e)));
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
            // Its invariants and goals, unless another successor of the
            // batch with its fingerprint has them, or will.
            succ.elsewhere = !known && succ.in_model && !claims.claim(succ.fp, (i, j));
            if !known && !succ.elsewhere {
                set_level(level + 1);
                if let Some(found) = invariants(model, plan, arena, t) {
                    succ.rare().invariant = Some(found);
                }
                if succ.in_model && !plan.goals.is_empty() {
                    match goal_bits(model, plan, arena, t) {
                        Ok(bits) => succ.goals = bits,
                        Err(e) => succ.rare().invariant = Some(Err((None, e))),
                    }
                }
            }
            if !known && succ.in_model {
                let start = u32::try_from(rows.len()).unwrap_or(u32::MAX);
                if plan.view.is_none() && plan.fingerprints.symmetric() {
                    tables.encode_with_images(t, Some(&ids), &hashes, &mut rows);
                } else {
                    tables.encode(t, Some(&ids), &hashes, &mut rows);
                }
                let end = u32::try_from(rows.len()).unwrap_or(u32::MAX);
                succ.row = Some((start, end));
            }
            // Kept, in the model's arena, only to be reported: the
            // worker's arena is reset when this state is done.
            // With `-dump`, every state not seen before, to be written.
            if succ.property().is_some()
                || (!known && (succ.invariant().is_some() || plan.dump_states))
            {
                succ.state = Some(model.keep(t));
            }
            succ
        })
        .collect();
    // The behavior graph's steps from this state, to its successors in
    // the model and stuttering.
    set_level(level);
    // A state whose expansion failed has no steps: the error stops the
    // search after its successors.
    let to = || -> Vec<(Fingerprint, &[Value<'_>])> {
        succs
            .iter()
            .zip(&successors)
            .filter(|(s, _)| s.in_model && s.rare.is_none())
            .map(|(s, &t)| (s.fp, t))
            .collect()
    };
    let steps = match &plan.live {
        _ if failed_after.is_some() => {
            if let Some(failed) = failed_after.as_mut() {
                failed.1 = live_too(model, plan, &failed.0, state, &to(), arena);
            }
            None
        }
        None => None,
        Some(live) => {
            let to = to();
            // TLC adds a state to the behavior graph once its successors
            // are queued: the counts it reads there are those of the last
            // batch boundary, which a batch of this one state makes exact,
            // with its successors and those new in TLC's order added, and
            // the state itself off the queue.
            if plan.counts_in_liveness {
                let base = stats();
                let new = succs
                    .iter()
                    .filter(|s| s.row.is_some() && !s.elsewhere)
                    .count() as u64;
                set_counts(Some(Counts {
                    generated: base.generated + succs.len() as u64,
                    distinct: base.distinct + new,
                    queue: (base.queue + new).saturating_sub(1),
                }));
            }
            let steps = live.steps(model, state, &to, Some(&successors), arena);
            set_counts(None);
            match steps {
                Ok(steps) => Some(Box::new(steps)),
                Err(e) => return Expanded::LiveFailed(e, succs, rows),
            }
        }
    };
    Expanded::Successors(succs, rows, steps, actions, middles, failed_after)
}

/// Whether the liveness check's evaluation of `state`'s steps to `to`,
/// and stuttering, fails, where its expansion failed with `e`, an error
/// of TLC's evaluator: TLC exits with 255 then, and with its replay's 75
/// otherwise ([`LiveToo`]). Its other errors keep their status either way.
fn live_too<'a, 'v>(
    model: &'a Model,
    plan: &Plan<'a>,
    e: &EvalError,
    state: &[Value<'v>],
    to: &[(Fingerprint, &[Value<'v>])],
    arena: &'v Bump,
) -> LiveToo
where
    'a: 'v,
{
    matches!(e, EvalError::Eval { .. })
        && e.by_evaluator()
        && plan
            .live
            .as_ref()
            .is_some_and(|live| live.steps(model, state, to, None, arena).is_err())
}

/// The first invariant a state violates (`Ok`), or an error evaluating
/// one (`Err`).
pub(super) fn invariants<'a, 'v>(
    model: &'a Model,
    plan: &Plan<'a>,
    arena: &'v Bump,
    state: &[Value<'v>],
) -> Option<Result<String, Failed>>
where
    'a: 'v,
{
    for (name, inv) in &plan.invariants {
        match inv.holds(model, state, arena) {
            Ok(true) => {}
            Ok(false) => return Some(Ok(name.clone())),
            Err(e) => return Some(Err((Some(name.clone()), e))),
        }
    }
    None
}

/// Phase 1 of a batch: its successors as [`expand`] finds them, and how
/// many runs of seen states there were when it looked.
pub(super) struct Ahead {
    pub(super) expanded: Vec<Expanded>,
    /// Each state whose expansion evaluated `TLCSet("exit", TRUE)`.
    pub(super) exits: Vec<bool>,
    pub(super) runs: usize,
    /// Which successor has each new state's invariants and goals; read by
    /// the next batch's phase 1 while this one's phase 2 runs.
    pub(super) claims: Arc<Claims>,
}

/// Phase 1 of `batch`, on `pool`'s workers.
pub(super) fn phase1(
    model: &Model,
    plan: &Plan<'_>,
    pool: &rayon::ThreadPool,
    (seen, before): (&FpStore, Option<&Claims>),
    tables: &Tables<'_>,
    batch: &Block,
    level: u64,
) -> Ahead {
    let runs = seen.runs_written();
    let claims = Arc::new(Claims::new());
    let claimed = Batch {
        own: &claims,
        before,
    };
    let (expanded, exits) = pool.install(|| {
        (0..batch.len())
            .into_par_iter()
            .map_init(Bump::new, |arena, i| {
                // A state's values are freed together when it is done.
                arena.reset();
                // Cleared: an exit set before this state is not its own.
                let _ = take_exit();
                let ex = expand(
                    model,
                    plan,
                    arena,
                    (seen, &claimed),
                    tables,
                    (i, batch.row(i)),
                    level,
                );
                (ex, take_exit())
            })
            .unzip()
    });
    Ahead {
        expanded,
        exits,
        runs,
        claims,
    }
}

#[cfg(test)]
#[path = "expand_tests.rs"]
mod expand_tests;
