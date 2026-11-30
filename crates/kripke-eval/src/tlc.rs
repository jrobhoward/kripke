//! What TLC's `TLCGet` and `TLCSet` read and write, kept per thread: the
//! depth of the state being evaluated (`TLCGet("level")`), which the search
//! sets before evaluating each state, and the registers of `TLCSet(i, v)`,
//! which TLC keeps per worker.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use kripke_value::Value;

thread_local! {
    static LEVEL: Cell<u64> = const { Cell::new(0) };
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static ARGUMENT: Cell<bool> = const { Cell::new(false) };
    static ENABLED_MARK: Cell<u32> = const { Cell::new(0) };
    static EXIT: Cell<bool> = const { Cell::new(false) };
    static REGISTERS: RefCell<HashMap<i32, Value<'static>>> = RefCell::new(HashMap::new());
    static MIDDLES: Cell<u64> = const { Cell::new(0) };
    static COUNTS: Cell<Option<Counts>> = const { Cell::new(None) };
}

/// The search's counts as TLC has them where it evaluates something,
/// which this thread's `TLCGet("generated")`, `"distinct"`, `"queue"` and
/// `"stats"` read instead of the counts set between batches
/// ([`set_counts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    /// States generated.
    pub generated: u64,
    /// Distinct states found.
    pub distinct: u64,
    /// States on the queue.
    pub queue: u64,
}

/// Sets the counts this thread's evaluations read until the next call;
/// `None` returns them to those set between batches ([`set_stats`]).
pub fn set_counts(counts: Option<Counts>) {
    COUNTS.with(|c| c.set(counts));
}

/// Counts states made in the middle of `A \cdot B` (`A`'s successors), which
/// TLC counts among the states generated.
pub(crate) fn add_middles(n: u64) {
    MIDDLES.with(|m| m.set(m.get() + n));
}

/// The states made in the middle of `A \cdot B` on this thread since the
/// last call, and the count reset: TLC counts them among the states
/// generated, besides the successors.
#[must_use]
pub fn take_middles() -> u64 {
    MIDDLES.with(|m| m.replace(0))
}

/// Sets `TLCGet("level")` for what this thread evaluates next, as TLC has
/// it: 0 in the initial predicate, the depth of the state expanded in the
/// next-state action (an initial state's is 1), the depth of the state
/// checked in an invariant.
pub fn set_level(level: u64) {
    LEVEL.with(|l| l.set(level));
}

/// Whether `TLCSet("exit", TRUE)` was evaluated on this thread since the
/// last call, which clears it: the search stops after the state whose
/// expansion set it, as TLC's.
#[must_use]
pub fn take_exit() -> bool {
    EXIT.with(|e| e.replace(false))
}

/// Whether `TLCSet("exit", TRUE)` was evaluated on this thread since
/// [`take_exit`] last cleared it, leaving it set.
#[must_use]
pub fn exit_requested() -> bool {
    EXIT.with(Cell::get)
}

pub(crate) fn request_exit() {
    EXIT.with(|e| e.set(true));
}

/// `TLCGet("level")`: the level this thread's evaluations read.
pub fn level() -> u64 {
    LEVEL.with(Cell::get)
}

/// `TLCGet(i)`: the value this thread's register `i` was last set to.
pub(crate) fn register(i: i32) -> Option<Value<'static>> {
    REGISTERS.with(|r| r.borrow().get(&i).copied())
}

/// `TLCSet(i, v)`.
pub(crate) fn set_register(i: i32, v: Value<'static>) {
    REGISTERS.with(|r| {
        r.borrow_mut().insert(i, v);
    });
}

/// Whether this thread is walking an action for `ENABLED`, and sets it;
/// the previous setting.
pub(crate) fn set_enabled(on: bool) -> bool {
    ENABLED.with(|e| e.replace(on))
}

/// Whether this thread is walking an action for `ENABLED`.
pub(crate) fn in_enabled() -> bool {
    ENABLED.with(Cell::get)
}

/// How many frames the evaluation had where this thread's `ENABLED` walk
/// began, and sets it; the previous setting. A substitution in an older
/// frame was in effect around the `ENABLED`; one in a newer frame was
/// entered inside it.
pub(crate) fn set_enabled_mark(mark: u32) -> u32 {
    ENABLED_MARK.with(|m| m.replace(mark))
}

/// The frames the evaluation had where this thread's `ENABLED` walk began.
pub(crate) fn enabled_mark() -> u32 {
    ENABLED_MARK.with(Cell::get)
}

/// Whether the action this thread is walking came as an operator's
/// argument, and sets it; the previous setting.
pub(crate) fn set_argument(on: bool) -> bool {
    ARGUMENT.with(|a| a.replace(on))
}

/// Whether the action this thread is walking came as an operator's
/// argument (`B(d) == ENABLED d`, walking `d`).
pub(crate) fn in_argument() -> bool {
    ARGUMENT.with(Cell::get)
}

/// How the run checks, as `TLCGet("config")` reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// A simulation's depth and traces (`-simulate`); `None` for a
    /// breadth-first search.
    pub simulate: Option<(u64, u64)>,
    /// Whether deadlocks are reported.
    pub deadlock: bool,
    /// The workers.
    pub workers: u64,
    /// The seed (`-seed`), which `RandomElement` draws from too.
    pub seed: u64,
    /// A simulation's adjustment of the seed (`-aril`).
    pub aril: u64,
    /// The fingerprint index (`-fp`): which of TLC's polynomials its hash
    /// codes follow where a result depends on them (`CausalOrder`).
    pub fp: u64,
}

static RUN: RwLock<Run> = RwLock::new(Run {
    simulate: None,
    deadlock: true,
    workers: 1,
    seed: 0,
    aril: 0,
    fp: 0,
});

/// Sets how the run checks, before it starts, and starts its clock.
pub fn set_run(run: Run) {
    if let Ok(mut r) = RUN.write() {
        *r = run;
    }
    if let Ok(mut s) = STARTED.write() {
        *s = Some(Instant::now());
    }
    set_stats(Stats::default());
}

/// How the run checks.
pub(crate) fn run() -> Run {
    RUN.read().map_or(
        Run {
            simulate: None,
            deadlock: true,
            workers: 1,
            seed: 0,
            aril: 0,
            fp: 0,
        },
        |r| *r,
    )
}

/// The search's counts, as `TLCGet("stats")` and its keys report them:
/// set by the search between batches and when it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
    /// Initial states.
    pub initial: u64,
    /// States generated.
    pub generated: u64,
    /// Distinct states.
    pub distinct: u64,
    /// States on the queue.
    pub queue: u64,
    /// The depth reached (TLC's diameter).
    pub diameter: u64,
    /// A simulation's traces.
    pub traces: u64,
    /// A simulation's mean trace length, rounded down, as TLC's
    /// `levelmean`.
    pub level_mean: u64,
    /// The variance of its trace lengths, rounded down
    /// (`levelvariance`).
    pub level_variance: u64,
}

static STATS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static STARTED: RwLock<Option<Instant>> = RwLock::new(None);

/// Sets the search's counts.
pub fn set_stats(s: Stats) {
    for (slot, v) in STATS.iter().zip([
        s.initial,
        s.generated,
        s.distinct,
        s.queue,
        s.diameter,
        s.traces,
        s.level_mean,
        s.level_variance,
    ]) {
        slot.store(v, Ordering::Relaxed);
    }
}

/// The search's counts: those set between batches, or this thread's
/// [`Counts`] where [`set_counts`] gave them.
#[must_use]
pub fn stats() -> Stats {
    let v = |i: usize| STATS[i].load(Ordering::Relaxed);
    let mut s = Stats {
        initial: v(0),
        generated: v(1),
        distinct: v(2),
        queue: v(3),
        diameter: v(4),
        traces: v(5),
        level_mean: v(6),
        level_variance: v(7),
    };
    if let Some(c) = COUNTS.with(Cell::get) {
        s.generated = c.generated;
        s.distinct = c.distinct;
        s.queue = c.queue;
    }
    s
}

/// Seconds since the run started (`TLCGet("duration")`).
pub(crate) fn duration() -> u64 {
    STARTED
        .read()
        .ok()
        .and_then(|s| *s)
        .map_or(0, |t| t.elapsed().as_secs())
}
