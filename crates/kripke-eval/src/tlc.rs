//! What TLC's `TLCGet` and `TLCSet` read and write, kept per thread: the
//! depth of the state being evaluated (`TLCGet("level")`), which the search
//! sets before evaluating each state, and the registers of `TLCSet(i, v)`,
//! which TLC keeps per worker.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::RwLock;

use kripke_value::Value;

thread_local! {
    static LEVEL: Cell<u64> = const { Cell::new(0) };
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static REGISTERS: RefCell<HashMap<i32, Value<'static>>> = RefCell::new(HashMap::new());
}

/// Sets `TLCGet("level")` for what this thread evaluates next, as TLC has
/// it: 0 in the initial predicate, the depth of the state expanded in the
/// next-state action (an initial state's is 1), the depth of the state
/// checked in an invariant.
pub fn set_level(level: u64) {
    LEVEL.with(|l| l.set(level));
}

/// `TLCGet("level")`.
pub(crate) fn level() -> u64 {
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
}

static RUN: RwLock<Run> = RwLock::new(Run {
    simulate: None,
    deadlock: true,
    workers: 1,
    seed: 0,
});

/// Sets how the run checks, before it starts.
pub fn set_run(run: Run) {
    if let Ok(mut r) = RUN.write() {
        *r = run;
    }
}

/// How the run checks.
pub(crate) fn run() -> Run {
    RUN.read().map_or(
        Run {
            simulate: None,
            deadlock: true,
            workers: 1,
            seed: 0,
        },
        |r| *r,
    )
}
