//! Compares a candidate's outcome with a reference's.
//!
//! The verdict (with the violated name) must be equal. Distinct states
//! must be equal for a complete search, and for any search with one
//! worker; after a violation with several workers TLC's own counts and
//! depth are racy (tlx's `docs/compat.md`, D-3), so a difference there is a
//! note. Depth must be equal with one worker only: TLC's with several is
//! not exact even for a complete search (a model of 95 states, 2026-11-26:
//! 11 with one worker, 12 with twelve), so there a difference is a note. The counterexample's length must be equal for a safety violation
//! found with one worker, where breadth-first search makes it a shortest
//! one, and so must its states, step by step ([`with_traces`]); elsewhere
//! a difference in the states is a note. Generated states are always a
//! note: checkers count re-evaluated successors differently. A run that
//! timed out is not compared.

use std::fmt;

use crate::examples::{Expected, ExpectedResult};
use crate::outcome::{Outcome, Verdict};
use crate::trace::{Step, first_difference};

/// A field of an outcome that can differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The verdict and the violated name.
    Verdict,
    /// Distinct states.
    Distinct,
    /// Search depth.
    Depth,
    /// Counterexample length.
    TraceLength,
    /// A counterexample's states, step by step.
    Trace,
    /// States generated.
    Generated,
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Verdict => "verdict",
            Self::Distinct => "distinct",
            Self::Depth => "depth",
            Self::TraceLength => "trace length",
            Self::Trace => "trace",
            Self::Generated => "generated",
        })
    }
}

/// One field that differs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// Which field.
    pub field: Field,
    /// The reference's value.
    pub reference: String,
    /// The candidate's value.
    pub candidate: String,
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} against {}",
            self.field, self.candidate, self.reference
        )
    }
}

/// The result of a comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comparison {
    /// Every compared field agrees; the notes list fields that differ but
    /// are not compared strictly.
    Same {
        /// Differences that do not count.
        notes: Vec<Difference>,
    },
    /// Some compared field differs.
    Different {
        /// Differences that count.
        differences: Vec<Difference>,
        /// Differences that do not count.
        notes: Vec<Difference>,
    },
    /// The two cannot be compared, and why.
    Incomparable(String),
}

fn show(value: Option<u64>) -> String {
    value.map_or_else(|| "none".to_owned(), |v| v.to_string())
}

fn number(field: Field, reference: Option<u64>, candidate: Option<u64>) -> Option<Difference> {
    (reference != candidate).then(|| Difference {
        field,
        reference: show(reference),
        candidate: show(candidate),
    })
}

/// Compares `candidate` with `reference`, both run with `workers` threads.
#[must_use]
pub fn compare(reference: &Outcome, candidate: &Outcome, workers: usize) -> Comparison {
    for (who, outcome) in [("reference", reference), ("candidate", candidate)] {
        if let Verdict::Timeout { seconds } = outcome.verdict {
            return Comparison::Incomparable(format!("the {who} timed out after {seconds} s"));
        }
    }

    let mut differences = Vec::new();
    let mut notes = Vec::new();
    if !same_verdict(&reference.verdict, &candidate.verdict) {
        differences.push(Difference {
            field: Field::Verdict,
            reference: reference.verdict.to_string(),
            candidate: candidate.verdict.to_string(),
        });
    }
    // Counts and depth are exact for a complete search, and for any search
    // with one worker; after an early stop with several, they are racy.
    let exact_counts = workers == 1 || reference.verdict == Verdict::Pass;
    let exact_depth = workers == 1;
    let shortest_trace = exact_trace(reference, workers);
    for (field, strict, r, c) in [
        (
            Field::Distinct,
            exact_counts,
            reference.distinct,
            candidate.distinct,
        ),
        (Field::Depth, exact_depth, reference.depth, candidate.depth),
        (
            Field::TraceLength,
            shortest_trace,
            reference.trace_length,
            candidate.trace_length,
        ),
        (
            Field::Generated,
            false,
            reference.generated,
            candidate.generated,
        ),
    ] {
        let target = if strict { &mut differences } else { &mut notes };
        target.extend(number(field, r, c));
    }

    if differences.is_empty() {
        Comparison::Same { notes }
    } else {
        Comparison::Different { differences, notes }
    }
}

/// Whether a counterexample must be the reference's exactly: for a
/// safety violation found with one worker, where breadth-first search in
/// TLC's order makes it one shortest counterexample.
#[must_use]
pub fn exact_trace(reference: &Outcome, workers: usize) -> bool {
    workers == 1 && reference.verdict.is_safety_violation()
}

/// `comparison` with the counterexamples' states compared too: the first
/// step where they differ is a difference when `exact` ([`exact_trace`])
/// and a note otherwise. A comparison that is not made stays as it is.
#[must_use]
pub fn with_traces(
    comparison: Comparison,
    reference: &[Step],
    candidate: &[Step],
    exact: bool,
) -> Comparison {
    let Some((r, c)) = first_difference(reference, candidate) else {
        return comparison;
    };
    let (reference, candidate) = described(r, c);
    let difference = Difference {
        field: Field::Trace,
        reference,
        candidate,
    };
    match comparison {
        Comparison::Same { mut notes } if !exact => {
            notes.push(difference);
            Comparison::Same { notes }
        }
        Comparison::Same { notes } => Comparison::Different {
            differences: vec![difference],
            notes,
        },
        Comparison::Different {
            mut differences,
            mut notes,
        } => {
            if exact {
                differences.push(difference);
            } else {
                notes.push(difference);
            }
            Comparison::Different { differences, notes }
        }
        incomparable @ Comparison::Incomparable(_) => incomparable,
    }
}

/// Two differing steps, shortly: the step's number with its label where
/// the labels differ, else with the first variable that differs.
fn described(r: Option<&Step>, c: Option<&Step>) -> (String, String) {
    const WIDTH: usize = 160;
    let short = |text: &str| {
        let mut s: String = text.chars().take(WIDTH).collect();
        if text.chars().count() > WIDTH {
            s.push_str("...");
        }
        s
    };
    match (r, c) {
        (Some(r), Some(c)) if r.label != c.label => (
            format!("state {} {}", r.number, short(&r.label)),
            format!("state {} {}", c.number, short(&c.label)),
        ),
        (Some(r), Some(c)) => {
            // Variables as TLC prints several: `/\ x = 1 /\ y = 2`.
            let parts =
                |s: &Step| -> Vec<String> { s.state.split(" /\\ ").map(str::to_owned).collect() };
            let (rp, cp) = (parts(r), parts(c));
            let n = rp.len().max(cp.len());
            let i = (0..n).find(|&i| rp.get(i) != cp.get(i)).unwrap_or(0);
            let part = |p: &[String]| p.get(i).map_or_else(String::new, |v| short(v));
            (
                format!("state {}: {}", r.number, part(&rp)),
                format!("state {}: {}", c.number, part(&cp)),
            )
        }
        (r, c) => {
            let one = |s: Option<&Step>| {
                s.map_or_else(
                    || "no such step".to_owned(),
                    |s| format!("state {} {}", s.number, short(&s.label)),
                )
            };
            (one(r), one(c))
        }
    }
}

/// Whether two verdicts are one. A violated temporal property is named by
/// TLC since 2026 ("Temporal property P was violated.") and not before
/// ("Temporal properties were violated."), nor by kripke, which follows
/// TLC 2026.02.28: a verdict without names is that of any names.
fn same_verdict(a: &Verdict, b: &Verdict) -> bool {
    match (a, b) {
        (Verdict::TemporalViolated { names: x }, Verdict::TemporalViolated { names: y }) => {
            x.is_empty() || y.is_empty() || x == y
        }
        _ => a == b,
    }
}

/// The kind of result `verdict` is, as a corpus's record names it;
/// `None` for an error, a timeout or a failure. The records follow TLC's
/// exit statuses: 12 is a safety failure, 13 a liveness failure, which
/// is also TLC's status for a property (`PROPERTY`) violated by a step
/// or by the initial state.
fn kind(verdict: &Verdict) -> Option<ExpectedResult> {
    Some(match verdict {
        Verdict::Pass => ExpectedResult::Pass,
        Verdict::InvariantViolated { .. } | Verdict::InvariantViolatedInitial { .. } => {
            ExpectedResult::SafetyViolation
        }
        Verdict::Deadlock => ExpectedResult::Deadlock,
        Verdict::AssumptionFalse => ExpectedResult::AssumptionFalse,
        Verdict::TemporalViolated { .. }
        | Verdict::ActionPropertyViolated { .. }
        | Verdict::PropertyViolatedInitial { .. } => ExpectedResult::LivenessViolation,
        _ => return None,
    })
}

/// Compares `candidate` with what a corpus records TLC found
/// (`expected`): the kind of result, then distinct states and depth where
/// the record gives them (complete searches), generated states as a note.
#[must_use]
pub fn compare_expected(expected: &Expected, candidate: &Outcome) -> Comparison {
    if let Verdict::Timeout { seconds } = candidate.verdict {
        return Comparison::Incomparable(format!("the candidate timed out after {seconds} s"));
    }
    let mut differences = Vec::new();
    let mut notes = Vec::new();
    if kind(&candidate.verdict) != Some(expected.result) {
        differences.push(Difference {
            field: Field::Verdict,
            reference: expected.result.to_string(),
            candidate: candidate.verdict.to_string(),
        });
    }
    for (field, r, c) in [
        (Field::Distinct, expected.distinct, candidate.distinct),
        (Field::Depth, expected.depth, candidate.depth),
    ] {
        if r.is_some() {
            differences.extend(number(field, r, c));
        }
    }
    if expected.generated.is_some() {
        notes.extend(number(
            Field::Generated,
            expected.generated,
            candidate.generated,
        ));
    }
    if differences.is_empty() {
        Comparison::Same { notes }
    } else {
        Comparison::Different { differences, notes }
    }
}

#[cfg(test)]
#[path = "compare_tests.rs"]
mod compare_tests;
