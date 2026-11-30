//! Phases 2 and 3 of a batch, on one thread in TLC's order: the
//! successors phase 1 found, admitted, counted and queued as one worker
//! would, the batch's stop, and the behavior graph's steps.

use kripke_eval::EvalError;

use crate::fingerprint::Fingerprint;
use crate::fpstore::FpStore;
use crate::liveness::Graph;
use crate::queue::{Block, Level};
use crate::tracelog::{Place, TraceLog};

use super::expand::{Claims, FailedAfter, LiveToo};
use super::*;

/// What phases 2 and 3 write, in TLC's order, beside the next batch's
/// phase 1, which reads only the model, the plan, the queue's tables and
/// the set of seen states.
pub(super) struct InOrder<'s, 'p> {
    pub(super) plan: &'s Plan<'p>,
    pub(super) seen: &'s FpStore,
    pub(super) graph: &'s mut Graph,
    pub(super) log: &'s mut TraceLog,
    pub(super) next: &'s mut Level,
    pub(super) out: &'s mut Outcome,
    pub(super) goal_at: &'s mut Vec<Option<Place>>,
    pub(super) violations: &'s mut Vec<Violated>,
    /// `-dump`'s file, written in TLC's order.
    pub(super) dump: &'s mut Option<Dump>,
    pub(super) model: &'s Model,
}

/// A new state whose invariants no successor of its batch has: the batch
/// before claimed it and did not put it in the set of seen states. Not
/// expected; the search stops rather than go on with a state unchecked.
fn unchecked() -> Stop {
    Search::failed(StoreError::Mismatch(
        "internal: a new state's invariants were left to a batch that did not find it".to_owned(),
    ))
}

/// The successor of the batch whose invariants and goals are those of
/// `s`, the successor at `at`: itself, or, for one new in TLC's order that
/// left them to another of the batch, the one that claimed its
/// fingerprint.
fn checked_by(
    claims: &Claims,
    s: &Succ,
    unseen: bool,
    at: (usize, usize),
) -> Result<(usize, usize), Stop> {
    if unseen && s.elsewhere {
        claims.claimer(s.fp).ok_or_else(unchecked)
    } else {
        Ok(at)
    }
}

/// The reachability goals of the successor at `at`.
fn goals_of(expanded: &[Expanded], at: (usize, usize)) -> u64 {
    expanded
        .get(at.0)
        .and_then(|ex| ex.get(at.1))
        .map_or(0, |(by, _)| by.goals)
}

impl InOrder<'_, '_> {
    /// A new state into the trace log, its digest and the goals it
    /// reaches: its place in the log.
    fn record(&mut self, fp: Fingerprint, goals: u64, parent: Place) -> Result<Place, Stop> {
        self.out.reached = self.out.reached.wrapping_add(fp);
        let place = self.log.push(fp, parent).map_err(Search::failed)?;
        if goals != 0 {
            reach(self.goal_at, self.plan, goals, place);
        }
        Ok(place)
    }

    /// Phases 2 and 3 of a batch whose phase 1 is `done`, `after` more
    /// frontier states behind it: in TLC's order, which successors are
    /// new; in TLC's order, the first violation, with the counts as of
    /// that moment. The batch is then freed, by `pool`'s workers if given.
    /// The result is that of one worker taking the states in turn.
    /// With `-continue`, an invariant's violation kept to report, and true;
    /// false when the search stops at it.
    /// `item`, a successor of the batch's `parent`, is `state`, as a
    /// [`Stop`] places it: at its own record, or after its parent's.
    fn continued<E>(
        &mut self,
        found: &Result<String, E>,
        item: &Kept,
        parent: Place,
        state: Option<State>,
    ) -> bool {
        let (true, Ok(name)) = (self.plan.continue_after, found) else {
            return false;
        };
        self.violations.push(Violated {
            name: name.clone(),
            initial: false,
            at: item.recorded.or(Some(parent)),
            then: if item.recorded.is_none() { state } else { None },
        });
        true
    }

    /// `kept`'s steps into `-dump`'s file, in TLC's order: each step in
    /// the model an edge, a new state a node of level `level` (or a state
    /// of the list).
    fn dump_steps(
        &mut self,
        batch: &Block,
        kept: &[Kept],
        expanded: &[Expanded],
        level: u64,
    ) -> Result<(), Stop> {
        let Some(mut dump) = self.dump.take() else {
            return Ok(());
        };
        let written = self.dump_into(&mut dump, batch, kept, expanded, level);
        *self.dump = Some(dump);
        written
    }

    fn dump_into(
        &self,
        dump: &mut Dump,
        batch: &Block,
        kept: &[Kept],
        expanded: &[Expanded],
        level: u64,
    ) -> Result<(), Stop> {
        // The expanded states' level, from 0.
        let at = usize::try_from(level.saturating_sub(1)).unwrap_or(usize::MAX);
        for item in kept {
            let Some((s, _)) = expanded[item.i].get(item.j) else {
                continue;
            };
            let from = self.log.get(batch.parent(item.i)).map_or(0, |(fp, _)| fp);
            let action = expanded[item.i].action(item.j);
            if !s.in_model {
                if let Some((to, text, failed)) = self.outside(s.state, level) {
                    dump.outside((from, at), to, action, (&text, &failed))
                        .map_err(Search::failed)?;
                }
                continue;
            }
            let text = item.recorded.map(|_| {
                let shown = s.state.or_else(|| {
                    expanded[item.checked.0]
                        .get(item.checked.1)
                        .and_then(|(by, _)| by.state)
                });
                shown.map_or_else(String::new, |st| self.model.show_state(st))
            });
            dump.step((from, at), s.fp, action, text.as_deref())
                .map_err(Search::failed)?;
        }
        Ok(())
    }

    /// With `-dump dot,constrained`, a state outside the constraints: a
    /// name for its node, its text, and TLC's place of the first state
    /// constraint it fails (else of the first action constraint, which
    /// cannot be evaluated again here, without the step's first state).
    fn outside(&self, state: Option<State>, level: u64) -> Option<(Fingerprint, String, String)> {
        let state = state.filter(|_| self.plan.dump_constrained)?;
        let arena = Bump::new();
        set_level(level + 1);
        let failed = self
            .plan
            .constraints
            .iter()
            .find(|c| matches!(self.model.holds(c, state, &arena), Ok(false)))
            .or_else(|| self.plan.action_constraints.first())
            .and_then(|c| c.loc.as_ref())
            .map_or_else(String::new, ToString::to_string);
        set_level(level);
        let fp = self.plan.fingerprints.of(self.model, state, &arena).ok()?;
        Some((fp, self.model.show_state(state), failed))
    }

    pub(super) fn finish(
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
            claims,
        } = done;

        let mut kept: Vec<Kept> = Vec::new();
        let mut early = None;
        'states: for (i, ex) in expanded.iter().enumerate() {
            let (succs, failed_after) = match successors_of(ex, i) {
                Ok(found) => found,
                Err(stop) => {
                    early = Some(stop);
                    break;
                }
            };
            if succs.is_empty() && plan.check_deadlock {
                early = Some(Early::Deadlock(i));
                break;
            }
            for (j, s) in succs.iter().enumerate() {
                if let Some(e) = s.admit_error() {
                    early = Some(Early::Admit(i, e.clone(), s.state));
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
                let checked = checked_by(&claims, s, unseen, (i, j))?;
                let recorded = if s.in_model && unseen {
                    let goals = goals_of(&expanded, checked);
                    Some(self.record(s.fp, goals, batch.parent(i))?)
                } else {
                    None
                };
                kept.push(Kept {
                    i,
                    j,
                    unseen,
                    recorded,
                    checked,
                });
                if s.property().is_some() {
                    early = Some(Early::Property(kept.len() - 1));
                    break 'states;
                }
            }
            if let Some(stop) = stop_after(i, ex, failed_after.as_deref(), &exits) {
                early = Some(stop);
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
        let mut replayed = Replay::default();
        for (k, item) in kept.iter().enumerate() {
            let parent = batch.parent(item.i);
            let s = succ(item);
            let state = || s.and_then(|s| s.state);
            let checked = expanded[item.checked.0]
                .get(item.checked.1)
                .map(|(by, _)| by);
            // `-continue`: a violation reported at the batch's end, and the
            // state counted and queued like any other.
            if item.unseen
                && let Some(found) = checked.and_then(Succ::invariant).cloned()
                && !self.continued(&found, item, parent, state())
            {
                replayed = replayed_after(found.is_err(), &kept[k..], &expanded);
                stop = Some((
                    item.i,
                    Stop {
                        error_in: invariant_error_in(&found, false, replayed.fails),
                        verdict: match found {
                            Ok(name) => Verdict::InvariantViolated(name),
                            Err((_, e)) => Verdict::Error(e),
                        },
                        // The state as the search found it, after the
                        // behavior to its parent, as TLC prints the state
                        // violating an invariant: under a `VIEW` another
                        // state can have its fingerprint.
                        at: if state().is_some() {
                            Some(parent)
                        } else {
                            item.recorded.or(Some(parent))
                        },
                        then: state(),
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
                        error_in: property_error_in(property.as_ref()),
                        verdict: match property {
                            Some(Ok(name)) => Verdict::ActionPropertyViolated(name),
                            Some(Err((_, e))) => Verdict::Error(e),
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
        // The behavior graph's steps of each state expanded, in TLC's
        // order, with TLC's early liveness check: after the state's
        // successors' invariants and its deadlock, before the states after
        // it. A run that stops records no more.
        let mut expanded = expanded;
        let other = graph_cut(stop.as_ref().map(|(i, _)| *i), early.as_ref());
        if let Some((i, name)) = self.graph_steps(batch, &mut expanded, other) {
            stop = Some((
                i,
                Stop {
                    error_in: None,
                    verdict: Verdict::TemporalPrefixViolated(name),
                    at: None,
                    then: None,
                },
            ));
            counted = kept.iter().take_while(|k| k.i <= i).count();
            skip = None;
        }
        self.count(&kept[..counted], &expanded, skip, level);
        self.out.distinct += replayed.states;
        self.dump_steps(batch, &kept[..counted], &expanded, level)?;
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
                    _,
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
                self.out.left =
                    (batch.len() - i - 1 + after + self.next.len()) as u64 + replayed.queued;
                Err(stop)
            }
            None => Ok(()),
        }
    }

    /// Into the behavior graph, the steps of the batch's states before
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
            let Expanded::Successors(_, _, steps, ..) = ex else {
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
        // The states `\cdot` made in the middle of the steps, which TLC
        // counts too.
        self.out.generated += expanded
            .iter()
            .map(|e| match e {
                Expanded::Successors(_, _, _, _, middles, _) => *middles,
                _ => 0,
            })
            .sum::<u64>();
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

/// What TLC's replay of an invariant's evaluation error (`ModelChecker`'s
/// `doNext` again, for the error's positions) adds to the run's counts.
#[derive(Debug, Clone, Copy, Default)]
struct Replay {
    /// The new states it adds to the set of states: distinct states, not
    /// generated ones (the replay's worker has its own count).
    states: u64,
    /// Those of them it queues, every one that passes its checks.
    queued: u64,
    /// Whether it ends on an error, which TLC reports as the nested
    /// positions of its evaluation, exiting with 75 instead of 76.
    fails: bool,
}

/// TLC's replay of an invariant's evaluation error: the expanded state's
/// successors after the failing one, each new one in the model, as long as
/// no violation stops it. It checks each successor's action properties,
/// seen or not, the failing one's first (whose invariants it skips, the
/// state being seen), and the invariants of each new one and each one
/// outside the model; a violation or an error of either ends it, after
/// the state that has it. `from` starts at
/// the failing successor; nothing where the invariant did not fail to
/// evaluate (`failed`), which TLC does not replay.
fn replayed_after(failed: bool, from: &[Kept], expanded: &[Expanded]) -> Replay {
    let mut r = Replay::default();
    let Some((first, later)) = from.split_first() else {
        return r;
    };
    let property = |k: &Kept| {
        expanded[k.i]
            .get(k.j)
            .and_then(|(s, _)| s.property())
            .map(Result::is_err)
    };
    if !failed {
        return r;
    }
    if let Some(fails) = property(first) {
        return Replay { fails, ..r };
    }
    for item in later.iter().take_while(|k| k.i == first.i) {
        let new = item.recorded.is_some();
        r.states += u64::from(new);
        if item.unseen {
            let invariant = expanded[item.checked.0]
                .get(item.checked.1)
                .and_then(|(by, _)| by.invariant());
            if let Some(found) = invariant {
                return Replay {
                    fails: found.is_err(),
                    ..r
                };
            }
        }
        if let Some(fails) = property(item) {
            return Replay { fails, ..r };
        }
        r.queued += u64::from(new);
    }
    r
}

/// State `i`'s successors and the error met after them, or why the search
/// stops at it.
fn successors_of(ex: &Expanded, i: usize) -> Result<(&[Succ], &FailedAfter), Early> {
    match ex {
        Expanded::Failed(e, live) => Err(Early::Failed(i, e.clone(), *live)),
        Expanded::LiveFailed(_, succs, _) => Ok((succs, &None)),
        Expanded::Successors(succs, .., failed_after) => Ok((succs, failed_after)),
    }
}

/// What stops the search after state `i`'s successors: an error met after
/// them, its steps failing in the behavior graph, or `TLCSet("exit",
/// TRUE)` in its expansion.
fn stop_after(
    i: usize,
    ex: &Expanded,
    failed_after: Option<&(EvalError, LiveToo)>,
    exits: &[bool],
) -> Option<Early> {
    match failed_after {
        Some((e, live)) => Some(Early::Failed(i, e.clone(), *live)),
        // The state's steps failed in the behavior graph: after its
        // successors, as TLC's worker meets it.
        None if let Expanded::LiveFailed(e, ..) = ex => Some(Early::Live(i, e.clone())),
        None => exits
            .get(i)
            .copied()
            .unwrap_or(false)
            .then_some(Early::Exit(i)),
    }
}
