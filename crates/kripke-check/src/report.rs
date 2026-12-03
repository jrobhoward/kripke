//! TLC's messages for a run, so scripts that read TLC's output read
//! kripke's (`tlc2.output.MP`), and TLC's exit statuses
//! (`tlc2.output.EC.ExitStatus`). Times are printed in the machine's time zone, as TLC prints them.

use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use jiff::tz::TimeZone;

use kripke_eval::{EvalError, JAVA_EXCEPTION, Model, Raised, partial_state};

use crate::error::CheckError;
use crate::search::{ErrorIn, LassoEnd, Outcome, Progress, SimProgress, Simulation, Verdict};

/// TLC's exit status for a search's outcome: its verdict's, and for an
/// evaluation error, where it happened.
#[must_use]
pub fn exit_status(outcome: &Outcome) -> u8 {
    match (&outcome.verdict, &outcome.error_in) {
        // Nothing violated, but a file asked for is missing.
        (Verdict::Pass | Verdict::GoalsReached, _) if !outcome.unwritten.is_empty() => 255,
        // TLC's `FAILURE_SAFETY_EVAL` for an invariant that fails to
        // evaluate past the initial states (a false `Assert` too), and for
        // an action property 255 where a standard module's operator fails,
        // a false `Assert` keeping its 14 and an error of TLC's evaluator
        // its 75 (TLC 2026.02.28, probed). TLC replays an invariant's
        // error; when the replay meets another, it exits with 75.
        (
            Verdict::Error(_),
            Some(ErrorIn::Invariant {
                initial: false,
                replay_fails,
                ..
            }),
        ) => {
            if *replay_fails {
                75
            } else {
                76
            }
        }
        (Verdict::Error(e), Some(ErrorIn::ActionProperty(_)))
            if !matches!(e, EvalError::AssertFailed { .. }) && !e.by_evaluator() =>
        {
            255
        }
        (Verdict::Error(_), Some(ErrorIn::Liveness)) => 255,
        // In the next-state action or a successor's constraints, a
        // standard module's operator failing (TLC's `EvalException`) ends
        // the run with 255, an error of its evaluator with 75 (TLC
        // 2026.02.28 and 2026.11.28, probed).
        (
            Verdict::Error(EvalError::Eval {
                by: Raised::Operator,
                ..
            }),
            Some(ErrorIn::Next { .. }),
        ) => 255,
        // The same error where the liveness check's evaluation of the state
        // fails too: TLC's worker sets the first error's code, its
        // evaluator's `GENERAL`, and skips the replay that gives 75 (TLC
        // 2026.02.28, probed).
        (
            Verdict::Error(e @ EvalError::Eval { .. }),
            Some(ErrorIn::Next {
                liveness_fails: true,
            }),
        ) if e.by_evaluator() => 255,
        (verdict, _) => verdict_status(verdict),
    }
}

/// TLC's exit status for a verdict wherever it happened.
fn verdict_status(verdict: &Verdict) -> u8 {
    match verdict {
        Verdict::Pass | Verdict::GoalsReached => 0,
        Verdict::AssumptionFalse(_)
        | Verdict::AssumptionFailed(..)
        | Verdict::PostconditionFalse(_)
        | Verdict::PostconditionFailed(..) => 10,
        Verdict::Deadlock => 11,
        Verdict::InvariantViolated(_) | Verdict::InvariantViolatedInitial(_) => 12,
        // TLC 2026.02.28 exits with 13 for an action property too.
        Verdict::ActionPropertyViolated(_)
        | Verdict::TemporalViolated(_)
        | Verdict::PropertyViolatedInitial(_) => 13,
        // TLC records it as a behavior violating an invariant.
        Verdict::TemporalPrefixViolated(_) => 12,
        // TLC's status for a false `Assert`.
        Verdict::Error(EvalError::AssertFailed { .. }) => 14,
        // TLC's refusal of a temporal formula in the specification.
        Verdict::Error(EvalError::CannotHandle { .. }) => 255,
        // TLC's "current state is not a legal state".
        Verdict::Error(EvalError::NotSpecified {
            which: "Initial", ..
        }) => 255,
        Verdict::Error(_) => 75,
        // TLC's status for a run that did not finish.
        Verdict::Stopped | Verdict::Failed(_) => 255,
    }
}

/// TLC's name for a run's directory, `yy-MM-dd-HH-mm-ss`, in local time.
#[must_use]
pub fn run_dir_name(at: SystemTime) -> String {
    timestamp(at)
        .get(2..)
        .unwrap_or_default()
        .replace([' ', ':'], "-")
}

/// `YYYY-MM-DD HH:MM:SS` in the machine's time zone, as TLC prints times
/// (UTC where the zone cannot be found).
#[must_use]
pub fn timestamp(at: SystemTime) -> String {
    timestamp_in(at, &TimeZone::system())
}

/// `YYYY-MM-DD HH:MM:SS` in `zone`.
#[must_use]
pub fn timestamp_in(at: SystemTime, zone: &TimeZone) -> String {
    zone.to_datetime(Timestamp::try_from(at).unwrap_or(Timestamp::UNIX_EPOCH))
        .strftime("%Y-%m-%d %H:%M:%S")
        .to_string()
}

/// TLC's form of a run's length: `00s`, `03min 12s`, `16h 02min`.
#[must_use]
pub fn elapsed(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 {
        format!("{s:02}s")
    } else if s < 3600 {
        format!("{:02}min {:02}s", s / 60, s % 60)
    } else {
        format!("{}h {:02}min", s / 3600, s % 3600 / 60)
    }
}

/// A count with thousands separators, as TLC's progress lines print.
#[must_use]
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A progress line: `Progress(L) at T: G states generated (R s/min), D
/// distinct states found (R ds/min), Q states left on queue.`
#[must_use]
pub fn progress_line(p: &Progress, previous: &Progress, minutes: f64, at: SystemTime) -> String {
    let rate = |now: u64, then: u64| {
        grouped(((now.saturating_sub(then)) as f64 / minutes.max(1e-9)) as u64)
    };
    format!(
        "Progress({}) at {}: {} states generated ({} s/min), {} distinct states found ({} ds/min), {} states left on queue.",
        p.level,
        timestamp(at),
        grouped(p.generated),
        rate(p.generated, previous.generated),
        grouped(p.distinct),
        rate(p.distinct, previous.distinct),
        grouped(p.left)
    )
}

/// `Finished computing initial states: N distinct states generated at T.`
#[must_use]
pub fn initial_line(generated: u64, distinct: u64, at: SystemTime) -> String {
    if generated > distinct {
        return format!(
            "Finished computing initial states: {generated} states generated, with {distinct} of them distinct at {}.",
            timestamp(at)
        );
    }
    let states = if distinct == 1 { "state" } else { "states" };
    format!(
        "Finished computing initial states: {distinct} distinct {states} generated at {}.",
        timestamp(at)
    )
}

/// The estimate TLC prints for a passing run, in TLC's words.
fn estimate_lines(collision: f64) -> Vec<String> {
    let value = if collision == 0.0 {
        "0.0".to_owned()
    } else if collision >= 0.1 {
        format!("{collision:.1}")
    } else {
        let s = format!("{collision:.1e}");
        s.replace('e', "E")
    };
    vec![
        "  Estimates of the probability that kripke did not check all reachable states".to_owned(),
        "  because two distinct states had the same fingerprint (128-bit):".to_owned(),
        format!("  calculated (optimistic):  val = {value}"),
    ]
}

/// A step's state as shown (through `ALIAS`, `VIEW` or `-difftrace`, or
/// as it is), then the blank line TLC prints after a state, not after a
/// value.
fn push_step(model: &Model, step: &crate::Step, out: &mut Vec<String>) {
    out.push(
        step.alias
            .clone()
            .unwrap_or_else(|| model.show_state(step.state)),
    );
    if !step.bare {
        out.push(String::new());
    }
}

/// The counterexample, TLC's way: `State n: <label>` then the state.
fn trace_lines(model: &Model, outcome: &Outcome, out: &mut Vec<String>) {
    for (i, step) in outcome.trace.iter().enumerate() {
        // The rebuild's output of a state found after the header, before
        // the state, as TLC prints it; TLC finds the initial state again
        // only before the header.
        if i >= outcome.trace_head && i > 0 {
            out.extend(step.printed.iter().cloned());
        }
        out.push(format!("State {}: {}", i + 1, step.label));
        push_step(model, step, out);
    }
}

/// An invariant's violation that `-continue` goes on after, as TLC prints
/// it during the search: by an initial state (the trace its one state), or
/// by a state found later, with its behavior.
#[must_use]
pub fn violation_lines(model: &Model, verdict: &Verdict, trace: &[crate::Step]) -> Vec<String> {
    let mut out = Vec::new();
    match verdict {
        Verdict::InvariantViolatedInitial(name) => {
            out.push(format!(
                "Error: Invariant {name} is violated by the initial state:"
            ));
            if let Some(step) = trace.last() {
                push_step(model, step, &mut out);
            }
        }
        Verdict::InvariantViolated(name) => {
            out.push(format!("Error: Invariant {name} is violated."));
            out.push("Error: The behavior up to this point is:".to_owned());
            for (i, step) in trace.iter().enumerate() {
                out.extend(step.printed.iter().cloned());
                out.push(format!("State {}: {}", i + 1, step.label));
                push_step(model, step, &mut out);
            }
        }
        _ => {}
    }
    out
}

/// The reachability goals (`-reach`, not TLC's): each reached one with
/// its trace, TLC's way, and each one not reached.
fn goal_lines(model: &Model, outcome: &Outcome, out: &mut Vec<String>) {
    for (name, trace) in &outcome.goals {
        match trace {
            Some(steps) => {
                out.push(format!("Goal {name} is reached by this behavior:"));
                for (i, step) in steps.iter().enumerate() {
                    out.push(format!("State {}: {}", i + 1, step.label));
                    push_step(model, step, out);
                }
            }
            None => out.push(format!("Goal {name} is not reached.")),
        }
    }
}

/// TLC's progress line of a simulation.
#[must_use]
pub fn simulation_progress_line(p: &SimProgress) -> String {
    let (mean, var, sd) = p.lengths;
    format!(
        "Progress: {} states checked, {} traces generated (trace length: mean={mean}, var(x)={var}, sd={sd})",
        p.checked, p.traces
    )
}

/// An error for each file the run was asked for and could not write.
#[must_use]
pub fn unwritten_lines(outcome: &Outcome) -> Vec<String> {
    outcome
        .unwritten
        .iter()
        .map(|e| format!("Error: {}", CheckError::Dump(e.clone())))
        .collect()
}

/// Everything TLC prints from the verdict to the end of the run.
#[must_use]
pub fn result_lines(
    model: &Model,
    outcome: &Outcome,
    took: Duration,
    at: SystemTime,
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(sim) = &outcome.simulation {
        return simulation_lines(model, outcome, sim, took, at);
    }
    // TLC's line after the liveness check: before the verdict of a pass,
    // after a violation's counterexample.
    let liveness = outcome.liveness.map(|d| {
        format!(
            "Finished checking temporal properties in {} at {}",
            elapsed(d),
            timestamp(at)
        )
    });
    // The trace's rebuild prints its first states' output before the
    // header, the others' before each state, then TLC's runs after it.
    let behavior = |out: &mut Vec<String>| {
        let head = outcome.trace_head.min(outcome.trace.len());
        for step in &outcome.trace[..head] {
            out.extend(step.printed.iter().cloned());
        }
        out.push("Error: The behavior up to this point is:".to_owned());
        trace_lines(model, outcome, out);
        out.extend(outcome.trace_after.iter().cloned());
    };
    match &outcome.verdict {
        Verdict::Pass => {
            out.extend(liveness);
            out.push("Model checking completed. No error has been found.".to_owned());
            out.extend(estimate_lines(outcome.collision));
        }
        Verdict::AssumptionFalse(loc) => out.push(format!("Error: Assumption {loc} is false.")),
        Verdict::InvariantViolatedInitial(name) | Verdict::PropertyViolatedInitial(name) => {
            let kind = if matches!(outcome.verdict, Verdict::InvariantViolatedInitial(_)) {
                "Invariant"
            } else {
                "Property"
            };
            out.push(format!(
                "Error: {kind} {name} is violated by the initial state:"
            ));
            if let Some(step) = outcome.trace.last() {
                push_step(model, step, &mut out);
            }
        }
        Verdict::InvariantViolated(name) => {
            out.push(format!("Error: Invariant {name} is violated."));
            behavior(&mut out);
        }
        Verdict::ActionPropertyViolated(name) => {
            out.push(format!("Error: Action property {name} is violated."));
            behavior(&mut out);
        }
        Verdict::TemporalViolated(_) => {
            out.push("Error: Temporal properties were violated.".to_owned());
            out.push(String::new());
            out.push("Error: The following behavior constitutes a counter-example:".to_owned());
            out.push(String::new());
            trace_lines(model, outcome, &mut out);
            // TLC's blank line after the one, not after the other.
            match &outcome.lasso {
                Some(LassoEnd::Back { to, label }) => {
                    out.push(format!("Back to state {to}: {label}"));
                    out.push(String::new());
                }
                Some(LassoEnd::Stuttering) => {
                    out.push(format!("State {}: Stuttering", outcome.trace.len() + 1));
                }
                None => out.push(String::new()),
            }
            out.extend(liveness);
        }
        Verdict::TemporalPrefixViolated(_) => {
            out.push("Error: Temporal properties were violated.".to_owned());
            out.push(String::new());
            out.push("Error: The following behavior constitutes a counter-example:".to_owned());
            out.push(String::new());
            trace_lines(model, outcome, &mut out);
        }
        Verdict::Deadlock => {
            out.push("Error: Deadlock reached.".to_owned());
            behavior(&mut out);
        }
        Verdict::Error(
            e @ EvalError::NotSpecified {
                which: "Successor",
                state,
                action,
            },
        ) => {
            // TLC's blank line, and the successor after the trace, its
            // variables without a value as `null`.
            out.push(format!("Error: {e}"));
            out.push(String::new());
            behavior(&mut out);
            out.push(format!(
                "State {}: {}",
                outcome.trace.len() + 1,
                action.as_deref().unwrap_or("<?>")
            ));
            out.push(partial_state(state));
            out.push(String::new());
        }
        Verdict::Error(
            e @ EvalError::NotSpecified {
                which: "Initial", ..
            },
        ) => {
            out.push(format!("Error: {e}"));
            out.push(String::new());
        }
        // TLC's frame by where: a header naming the invariant or action
        // property, and no behavior for an initial state's invariant.
        Verdict::Error(e) => match &outcome.error_in {
            // At an initial state: no behavior; an error of TLC's
            // evaluator followed by the state.
            Some(ErrorIn::Invariant { initial: true, .. } | ErrorIn::InitialConstraint) => {
                out.push(format!("Error: {e}"));
                if e.by_evaluator()
                    && let Some(step) = outcome.trace.last()
                {
                    out.push("While working on the initial state:".to_owned());
                    out.push(model.show_state(step.state));
                    out.push(String::new());
                }
            }
            // In the liveness check: a standard module's error as TLC's
            // report of its Java exception, with nothing after it.
            Some(ErrorIn::Liveness) if !e.by_evaluator() => {
                let java =
                    JAVA_EXCEPTION.replace("java.lang.RuntimeException", "tlc2.tool.EvalException");
                out.push(format!("Error: {java}{e}"));
            }
            // In the next-state action or a successor's constraints, or the
            // liveness check: an error of TLC's evaluator as TLC's report of
            // a Java exception.
            Some(ErrorIn::Next { .. } | ErrorIn::Liveness) => {
                let java = if e.by_evaluator() { JAVA_EXCEPTION } else { "" };
                out.push(format!("Error: {java}{e}"));
                if !outcome.trace.is_empty() {
                    behavior(&mut out);
                }
            }
            Some(ErrorIn::Invariant { name, .. }) => {
                out.push(format!("Error: Evaluating invariant {name} failed."));
                out.push(e.to_string());
                behavior(&mut out);
            }
            Some(ErrorIn::ActionProperty(name)) => {
                out.push(format!("Error: Evaluating action property {name} failed."));
                out.push(e.to_string());
                behavior(&mut out);
            }
            _ => {
                out.push(format!("Error: {e}"));
                if !outcome.trace.is_empty() {
                    behavior(&mut out);
                }
            }
        },
        Verdict::Stopped => out.push("The search was stopped before it finished.".to_owned()),
        Verdict::GoalsReached => {
            out.push("Every reachability goal is reached; the search stops there.".to_owned());
        }
        Verdict::PostconditionFalse(at) => out.push(format!("Error: Assumption {at} is false.")),
        Verdict::AssumptionFailed(at, message) | Verdict::PostconditionFailed(at, message) => {
            out.push(format!("Error: Evaluating assumption {at} failed."));
            out.push(message.clone());
        }
        Verdict::Failed(message) => {
            out.push(format!("Error: {message}"));
            out.push("The search could not go on.".to_owned());
        }
    }
    goal_lines(model, outcome, &mut out);
    out.extend(unwritten_lines(outcome));
    // TLC prints no counts after a failed assumption, an initial state
    // that violates an invariant or property, or an initial predicate
    // that does not give every variable a value.
    let java_only = matches!(
        (&outcome.verdict, &outcome.error_in),
        (Verdict::Error(e), Some(ErrorIn::Liveness)) if !e.by_evaluator()
    );
    if !java_only
        && !matches!(
            outcome.verdict,
            Verdict::AssumptionFalse(_)
                | Verdict::AssumptionFailed(..)
                | Verdict::InvariantViolatedInitial(_)
                | Verdict::PropertyViolatedInitial(_)
                | Verdict::Error(EvalError::NotSpecified {
                    which: "Initial",
                    ..
                })
        )
    {
        out.push(format!(
            "{} states generated, {} distinct states found, {} states left on queue.",
            outcome.generated, outcome.distinct, outcome.left
        ));
        out.push(format!(
            "The depth of the complete state graph search is {}.",
            outcome.depth
        ));
        if outcome.verdict == Verdict::Pass
            && let Some(buckets) = &outcome.outdegree
            && let Some(line) = outdegree_line(buckets)
        {
            out.push(line);
        }
    }
    out.push(format!(
        "Finished in {} at ({})",
        elapsed(took),
        timestamp(at)
    ));
    out
}

/// TLC's line of the outdegree histogram, after a search that found
/// nothing: the least, the mean and the 95th percentile rounded as Java's
/// `Math.round`, the most; `None` with no state expanded.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "counts far below 2^53, as TLC's doubles"
)]
fn outdegree_line(buckets: &[u64]) -> Option<String> {
    let n: u64 = buckets.iter().sum();
    if n == 0 {
        return None;
    }
    let present = || buckets.iter().enumerate().filter(|(_, c)| **c > 0);
    let min = present().next()?.0;
    let max = present().next_back()?.0;
    let sum: u64 = present().map(|(i, c)| i as u64 * c).sum();
    let mean = (sum as f64 / n as f64 + 0.5).floor() as u64;
    // TLC's percentile: the first value whose running count passes
    // floor(n * 0.95).
    let pos = (n as f64 * 0.95) as u64;
    let mut running = 0;
    let mut p95 = max;
    for (i, c) in present() {
        running += c;
        if running > pos {
            p95 = i;
            break;
        }
    }
    Some(format!(
        "The average outdegree of the complete state graph is {mean} (minimum is {min}, the maximum {max} and the 95th percentile is {p95})."
    ))
}

/// The end of a simulation, TLC's way: the violation and its trace if
/// any, the states generated, the seed and the progress (before them when
/// nothing was violated, after otherwise).
fn simulation_lines(
    model: &Model,
    outcome: &Outcome,
    sim: &Simulation,
    took: Duration,
    at: SystemTime,
) -> Vec<String> {
    let mut out = Vec::new();
    let progress = simulation_progress_line(&SimProgress {
        checked: outcome.generated,
        traces: sim.traces,
        lengths: sim.lengths,
    });
    let behavior = |out: &mut Vec<String>| {
        out.push("Error: The behavior up to this point is:".to_owned());
        trace_lines(model, outcome, out);
    };
    // A postcondition, after the traces: TLC prints the error and the
    // progress, without the states generated or the seed.
    let post = match &outcome.verdict {
        Verdict::PostconditionFalse(at) => Some(vec![format!("Error: Assumption {at} is false.")]),
        Verdict::PostconditionFailed(at, message) => Some(vec![
            format!("Error: Evaluating assumption {at} failed."),
            message.clone(),
        ]),
        _ => None,
    };
    if let Some(lines) = post {
        out.extend(lines);
        out.push(progress);
        out.push(format!(
            "Finished in {} at ({})",
            elapsed(took),
            timestamp(at)
        ));
        return out;
    }
    let violated = match &outcome.verdict {
        Verdict::Pass | Verdict::GoalsReached => false,
        Verdict::InvariantViolated(name) => {
            out.push(format!("Error: Invariant {name} is violated."));
            behavior(&mut out);
            true
        }
        Verdict::ActionPropertyViolated(name) => {
            out.push(format!("Error: Action property {name} is violated."));
            behavior(&mut out);
            true
        }
        Verdict::InvariantViolatedInitial(name) | Verdict::PropertyViolatedInitial(name) => {
            out.push(format!(
                "Error: Invariant {name} is violated by the initial state:"
            ));
            if let Some(step) = outcome.trace.last() {
                push_step(model, step, &mut out);
            }
            true
        }
        Verdict::Deadlock => {
            out.push("Error: Deadlock reached.".to_owned());
            behavior(&mut out);
            true
        }
        Verdict::TemporalViolated(_) => {
            out.push("Error: Temporal properties were violated.".to_owned());
            out.push(String::new());
            out.push("Error: The following behavior constitutes a counter-example:".to_owned());
            out.push(String::new());
            trace_lines(model, outcome, &mut out);
            match &outcome.lasso {
                // TLC's blank line after the one, not after the other.
                Some(LassoEnd::Back { to, label }) => {
                    out.push(format!("Back to state {to}: {label}"));
                    out.push(String::new());
                }
                Some(LassoEnd::Stuttering) => {
                    out.push(format!("State {}: Stuttering", outcome.trace.len() + 1));
                }
                None => {}
            }
            true
        }
        Verdict::Error(e) => {
            out.push(format!("Error: {e}"));
            if !outcome.trace.is_empty() {
                behavior(&mut out);
            }
            true
        }
        Verdict::Stopped => {
            out.push("The simulation was stopped.".to_owned());
            false
        }
        other => {
            out.push(format!("Error: {other:?}"));
            true
        }
    };
    if !violated {
        out.push(progress.clone());
    }
    out.push(format!(
        "The number of states generated: {}",
        outcome.generated
    ));
    out.push(format!(
        "Simulation using seed {} and aril {}",
        sim.seed as i64, sim.aril as i64
    ));
    if violated {
        out.push(progress);
    }
    out.push(format!(
        "Finished in {} at ({})",
        elapsed(took),
        timestamp(at)
    ));
    out
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod report_tests;
