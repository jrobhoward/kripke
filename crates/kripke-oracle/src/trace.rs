//! Reads the counterexample in a checker's output, step by step, so that
//! two checkers' counterexamples can be compared state by state and not
//! only by their length.
//!
//! A step starts with TLC's line for it: `State N: <label>`, `N: Back to
//! state K: <label>` or `N: Stuttering`. A state's variables follow, up to
//! the next blank line. Only the first counterexample of the output is
//! read; its values are kept with each run of white space made one space,
//! so that a value broken over lines in another place is the same value.

use std::fmt;

/// One step of a counterexample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// Its number, from 1.
    pub number: u64,
    /// What TLC prints after the number: `<Initial predicate>`, the
    /// action's name and place, `Back to state K: <...>` or `Stuttering`.
    pub label: String,
    /// The state's variables, as printed, white space made single spaces;
    /// empty for a step back or a stuttering step.
    pub state: String,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.number, self.label)?;
        if !self.state.is_empty() {
            write!(f, " {}", self.state)?;
        }
        Ok(())
    }
}

/// The step a line starts, if it starts one.
fn step_line(line: &str) -> Option<(u64, String)> {
    if let Some(rest) = line.strip_prefix("State ") {
        let (n, label) = rest.split_once(": ")?;
        return Some((n.parse().ok()?, label.trim().to_owned()));
    }
    let (n, rest) = line.split_once(": ")?;
    (rest.starts_with("Back to state") || rest.starts_with("Stuttering"))
        .then(|| Some((n.parse().ok()?, rest.trim().to_owned())))
        .flatten()
}

/// The first counterexample in `output`, empty if it has none.
#[must_use]
pub fn read(output: &str) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    // Inside a state's variables: until the blank line after them.
    let mut open = false;
    for raw in output.lines() {
        let line = raw.trim_end();
        if let Some((number, label)) = step_line(line) {
            // A step numbered 1 after others starts a second counterexample.
            if number == 1 && !steps.is_empty() {
                break;
            }
            open = !label.starts_with("Back to state") && !label.starts_with("Stuttering");
            steps.push(Step {
                number,
                label,
                state: String::new(),
            });
            continue;
        }
        if !open {
            continue;
        }
        if line.is_empty() {
            open = false;
            continue;
        }
        if let Some(step) = steps.last_mut() {
            for word in line.split_whitespace() {
                if !step.state.is_empty() {
                    step.state.push(' ');
                }
                step.state.push_str(word);
            }
        }
    }
    steps
}

/// The first step where two counterexamples differ, as `(reference,
/// candidate)`, a missing step as `None`; `None` when they are the same.
#[must_use]
pub fn first_difference<'a>(
    reference: &'a [Step],
    candidate: &'a [Step],
) -> Option<(Option<&'a Step>, Option<&'a Step>)> {
    let n = reference.len().max(candidate.len());
    (0..n)
        .map(|i| (reference.get(i), candidate.get(i)))
        .find(|(r, c)| r != c)
}

#[cfg(test)]
#[path = "trace_tests.rs"]
mod trace_tests;
