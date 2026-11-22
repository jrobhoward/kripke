//! What a run found: its verdict and the numbers TLC reports.

use std::fmt;

use serde::{Deserialize, Serialize};

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Verdict {
    /// "Model checking completed. No error has been found."
    Pass,
    /// "Invariant X is violated."
    InvariantViolated {
        /// The invariant.
        name: String,
    },
    /// "Invariant X is violated by the initial state".
    InvariantViolatedInitial {
        /// The invariant.
        name: String,
    },
    /// "Action property X is violated."
    ActionPropertyViolated {
        /// The property.
        name: String,
    },
    /// "Property X is violated by the initial state".
    PropertyViolatedInitial {
        /// The property.
        name: String,
    },
    /// "Temporal properties were violated." and its forms naming them.
    TemporalViolated {
        /// The properties named, if the message names them.
        names: Vec<String>,
    },
    /// "Deadlock reached."
    Deadlock,
    /// "Assumption ... is false."
    AssumptionFalse,
    /// An evaluation error (TLC's exit statuses 75 to 77).
    EvaluationError,
    /// The specification did not parse (exit 150).
    ParseError,
    /// The configuration did not parse (exit 151).
    ConfigError,
    /// Stopped by the harness after this many seconds.
    Timeout {
        /// The time limit.
        seconds: u64,
    },
    /// Ended without a verdict the reader recognizes.
    Failed {
        /// The exit status, if the process exited.
        exit_code: Option<i32>,
    },
}

impl Verdict {
    /// Whether the verdict is a safety violation, whose counterexample a
    /// breadth-first search with one worker makes a shortest one.
    #[must_use]
    pub fn is_safety_violation(&self) -> bool {
        matches!(
            self,
            Self::InvariantViolated { .. }
                | Self::InvariantViolatedInitial { .. }
                | Self::ActionPropertyViolated { .. }
                | Self::PropertyViolatedInitial { .. }
                | Self::Deadlock
        )
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pass => write!(f, "pass"),
            Self::InvariantViolated { name } => write!(f, "invariant {name} violated"),
            Self::InvariantViolatedInitial { name } => {
                write!(f, "invariant {name} violated initially")
            }
            Self::ActionPropertyViolated { name } => write!(f, "action property {name} violated"),
            Self::PropertyViolatedInitial { name } => {
                write!(f, "property {name} violated initially")
            }
            Self::TemporalViolated { names } if names.is_empty() => {
                write!(f, "temporal properties violated")
            }
            Self::TemporalViolated { names } => write!(f, "temporal {} violated", names.join(", ")),
            Self::Deadlock => write!(f, "deadlock"),
            Self::AssumptionFalse => write!(f, "assumption false"),
            Self::EvaluationError => write!(f, "evaluation error"),
            Self::ParseError => write!(f, "parse error"),
            Self::ConfigError => write!(f, "configuration error"),
            Self::Timeout { seconds } => write!(f, "timeout after {seconds} s"),
            Self::Failed {
                exit_code: Some(code),
            } => write!(f, "failed, exit {code}"),
            Self::Failed { exit_code: None } => write!(f, "failed, killed"),
        }
    }
}

/// A run's verdict and numbers. A number the output did not report is
/// `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    /// How the run ended.
    pub verdict: Verdict,
    /// States generated, from the final statistics line.
    pub generated: Option<u64>,
    /// Distinct states found.
    pub distinct: Option<u64>,
    /// States left on the queue.
    pub left_on_queue: Option<u64>,
    /// "The depth of the complete state graph search is D."
    pub depth: Option<u64>,
    /// The number of states in the printed counterexample.
    pub trace_length: Option<u64>,
    /// TLC's optimistic estimate of a fingerprint collision.
    pub collision_optimistic: Option<f64>,
    /// TLC's estimate from the actual fingerprints.
    pub collision_actual: Option<f64>,
    /// The checker's version line ("TLC2 Version ...").
    pub version: Option<String>,
}

impl Outcome {
    /// An outcome with this verdict and no numbers.
    #[must_use]
    pub fn bare(verdict: Verdict) -> Self {
        Self {
            verdict,
            generated: None,
            distinct: None,
            left_on_queue: None,
            depth: None,
            trace_length: None,
            collision_optimistic: None,
            collision_actual: None,
            version: None,
        }
    }
}
