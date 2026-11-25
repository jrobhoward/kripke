//! Reads TLC's plain output (not `-tool` mode) into an [`Outcome`].
//!
//! The messages are TLC's (`tlc2.output.MP`), printed by TLC and, by
//! design, by kripke. Progress lines are ignored; the final statistics
//! line, the search depth, the counterexample's states and the collision
//! estimates are read. The first verdict message decides the verdict; with
//! none, the exit status does (`tlc2.output.EC.ExitStatus`).

use crate::outcome::{Outcome, Verdict};

/// The verdict for an exit status when no message gave one.
fn verdict_from_exit(exit_code: Option<i32>) -> Verdict {
    match exit_code {
        Some(10) => Verdict::AssumptionFalse,
        Some(11) => Verdict::Deadlock,
        Some(75..=77) => Verdict::EvaluationError,
        Some(150) => Verdict::ParseError,
        Some(151) => Verdict::ConfigError,
        exit_code => Verdict::Failed { exit_code },
    }
}

/// The verdict a message line states, if it states one. `line` has no
/// `Error: ` prefix.
fn verdict_from_line(line: &str) -> Option<Verdict> {
    if line.starts_with("Model checking completed. No error has been found.") {
        return Some(Verdict::Pass);
    }
    if line == "Deadlock reached." {
        return Some(Verdict::Deadlock);
    }
    if line.starts_with("Assumption ") && line.ends_with(" is false.") {
        return Some(Verdict::AssumptionFalse);
    }
    if let Some(name) = between(line, "Invariant ", " is violated by the initial state") {
        return Some(Verdict::InvariantViolatedInitial { name });
    }
    if let Some(name) = between(line, "Invariant ", " is violated.") {
        return Some(Verdict::InvariantViolated { name });
    }
    // A property that is a part of a definition is named by its place:
    // "Action property line 28, col 17 to line 28, col 29 of module M".
    if let Some(name) = between_text(line, "Action property ", " is violated.") {
        return Some(Verdict::ActionPropertyViolated { name });
    }
    if let Some(name) = between_text(line, "Property ", " is violated by the initial state") {
        return Some(Verdict::PropertyViolatedInitial { name });
    }
    temporal(line)
}

/// "Temporal properties were violated.", "Temporal property P was
/// violated.", "Temporal properties P and Q were violated.", "Temporal
/// properties P, Q, and R were violated."
fn temporal(line: &str) -> Option<Verdict> {
    if line.starts_with("Temporal properties were violated") {
        return Some(Verdict::TemporalViolated { names: Vec::new() });
    }
    if let Some(name) = between(line, "Temporal property ", " was violated.") {
        return Some(Verdict::TemporalViolated { names: vec![name] });
    }
    let list = between_text(line, "Temporal properties ", " were violated.")?;
    let names = list
        .split(", ")
        .flat_map(|part| part.split(" and "))
        .map(|name| name.trim_start_matches("and ").trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect();
    Some(Verdict::TemporalViolated { names })
}

/// The single word of `line` between a leading `prefix` and the first
/// `suffix` after it.
fn between(line: &str, prefix: &str, suffix: &str) -> Option<String> {
    between_text(line, prefix, suffix).filter(|name| !name.contains(' '))
}

/// The text of `line` between a leading `prefix` and the first `suffix`
/// after it, if not empty.
fn between_text(line: &str, prefix: &str, suffix: &str) -> Option<String> {
    let rest = line.strip_prefix(prefix)?;
    let end = rest.find(suffix)?;
    let text = &rest[..end];
    (!text.is_empty()).then(|| text.to_owned())
}

/// A count as TLC prints it, with or without thousands separators.
fn count(text: &str) -> Option<u64> {
    text.replace(',', "").parse().ok()
}

/// "G states generated, D distinct states found, L states left on queue."
fn statistics(line: &str) -> Option<(u64, u64, u64)> {
    let (generated, rest) = line.split_once(" states generated, ")?;
    let (distinct, rest) = rest.split_once(" distinct states found, ")?;
    let left = rest.strip_suffix(" states left on queue.")?;
    Some((count(generated)?, count(distinct)?, count(left)?))
}

/// The state number of a counterexample line: "State 3: <Next ...>",
/// "3: Back to state 2" or "4: Stuttering".
fn trace_state(line: &str) -> Option<u64> {
    if let Some(rest) = line.strip_prefix("State ") {
        return count(rest.split_once(':')?.0);
    }
    let (n, rest) = line.split_once(": ")?;
    (rest.starts_with("Back to state") || rest.starts_with("Stuttering"))
        .then(|| count(n))
        .flatten()
}

/// The number after `val = ` in a collision estimate line.
fn estimate(line: &str) -> Option<f64> {
    line.split_once("val = ")?.1.trim().parse().ok()
}

/// Reads a run's whole output and its exit status.
#[must_use]
pub fn read(output: &str, exit_code: Option<i32>) -> Outcome {
    let mut outcome = Outcome::bare(Verdict::Failed { exit_code });
    let mut verdict = None;
    for raw in output.lines() {
        let line = raw.trim_end();
        let message = line.strip_prefix("Error: ").unwrap_or(line);
        if verdict.is_none() {
            verdict = verdict_from_line(message);
        }
        if line.starts_with("Progress(") {
            continue;
        }
        if outcome.version.is_none()
            && let Some(version) = line.strip_prefix("TLC2 Version ")
        {
            outcome.version = Some(format!("TLC2 {version}"));
        }
        if let Some((generated, distinct, left)) = statistics(line) {
            outcome.generated = Some(generated);
            outcome.distinct = Some(distinct);
            outcome.left_on_queue = Some(left);
        }
        if let Some(depth) = between(
            line,
            "The depth of the complete state graph search is ",
            ".",
        ) {
            outcome.depth = count(&depth);
        }
        if let Some(n) = trace_state(line) {
            outcome.trace_length = Some(outcome.trace_length.map_or(n, |m| m.max(n)));
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("calculated (optimistic):") {
            outcome.collision_optimistic = estimate(trimmed);
        } else if trimmed.starts_with("based on the actual fingerprints:") {
            outcome.collision_actual = estimate(trimmed);
        }
    }
    outcome.verdict = verdict.unwrap_or_else(|| verdict_from_exit(exit_code));
    outcome
}

#[cfg(test)]
#[path = "tlc_output_tests.rs"]
mod tlc_output_tests;
