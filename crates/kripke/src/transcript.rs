//! TLC's messages during the search, made from the search's events.

use std::time::{Duration, Instant, SystemTime};

use kripke_check::{Event, Progress, report};

/// TLC's time between progress lines.
pub(crate) const TLC_PROGRESS_EVERY: Duration = Duration::from_secs(60);

/// The lines TLC prints while it searches, one event at a time.
#[derive(Debug)]
pub(crate) struct Transcript {
    run_dir: String,
    every: Duration,
    previous: Progress,
    last: Instant,
    warnings: Warnings,
}

/// TLC's warnings so far: its hint to turn them off follows the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Warnings {
    None,
    Some,
    Off,
}

impl Transcript {
    /// A transcript of the run in `run_dir`, starting at `now`, with a
    /// progress line for a report at least `every` after the line before
    /// (zero: every report has its line).
    pub(crate) fn new(run_dir: String, every: Duration, now: Instant) -> Self {
        Self {
            run_dir,
            every,
            previous: Progress {
                level: 0,
                generated: 0,
                distinct: 0,
                left: 0,
            },
            last: now,
            warnings: Warnings::None,
        }
    }

    /// The same, printing no warnings (`-nowarning`) when `off`.
    pub(crate) fn warnings_off(mut self, off: bool) -> Self {
        if off {
            self.warnings = Warnings::Off;
        }
        self
    }

    /// The line `event` prints when it happens at `now`, wall-clock time
    /// `at`, if any.
    pub(crate) fn line(&mut self, event: &Event, now: Instant, at: SystemTime) -> Option<String> {
        match event {
            Event::InitialStates {
                generated,
                distinct,
            } => {
                self.last = now;
                Some(report::initial_line(*generated, *distinct, at))
            }
            Event::Progress(p) => {
                let since = now.saturating_duration_since(self.last);
                if since < self.every {
                    return None;
                }
                let line = report::progress_line(p, &self.previous, since.as_secs_f64() / 60.0, at);
                self.previous = *p;
                self.last = now;
                Some(line)
            }
            Event::CheckpointStarted => Some(format!("Checkpointing of run {}", self.run_dir)),
            Event::CheckpointWritten => Some(format!(
                "Checkpointing completed at ({})",
                report::timestamp(at)
            )),
            Event::CheckpointFailed(e) => Some(format!(
                "Warning: the checkpoint could not be written, and the search goes on: {e}"
            )),
            Event::Recovered { distinct, left } => {
                self.last = now;
                Some(format!(
                    "Recovery completed. {distinct} states examined. {left} states on queue."
                ))
            }
            // TLC's hint follows its first warning.
            Event::Warning(w) => match self.warnings {
                Warnings::Off => None,
                Warnings::Some => Some(format!("Warning: {w}")),
                Warnings::None => {
                    self.warnings = Warnings::Some;
                    // The evaluator's later warnings print no second hint.
                    kripke_eval::output::hinted();
                    Some(format!(
                        "Warning: {w}\n(Use the -nowarning option to disable this warning.)"
                    ))
                }
            },
            Event::LivenessBranches(n) => Some(format!(
                "Implied-temporal checking--satisfiability problem has {n} branches."
            )),
            Event::ComputingInitialStates => Some("Computing initial states...".to_owned()),
            Event::Violation(lines) => Some(lines.join("\n")),
            Event::ComputedInitialStates(n) => Some(format!("Computed {n} initial states...")),
            Event::SimulationProgress(p) => Some(report::simulation_progress_line(p)),
            // TLC's last progress line, in a form of its own, then the
            // check's first line.
            Event::CheckingLiveness {
                depth,
                generated,
                distinct,
                branches,
            } => Some(format!(
                "Progress({depth}) at {at}: {} states generated, {} distinct \
                 states found, 0 states left on queue.\nChecking {}temporal properties for the \
                 complete state space with {} total distinct states at ({at})",
                // TLC groups the counts' digits on this line, not the next.
                report::grouped(*generated),
                report::grouped(*distinct),
                // TLC names the branches when there are several.
                if *branches > 1 {
                    format!("{branches} branches of ")
                } else {
                    String::new()
                },
                // TLC counts each branch's states: the distinct states
                // times the branches.
                distinct.saturating_mul(*branches as u64),
                at = report::timestamp(at)
            )),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod transcript_tests;
