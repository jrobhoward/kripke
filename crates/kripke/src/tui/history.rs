//! The run as the progress reports saw it: the levels, how many states each
//! found, and the pace over the last stretch of time.
//!
//! The search reports at batch boundaries, not at the end of each level, so
//! a level's start is the first report made while it was being expanded.
//! When several levels pass between two reports, the states found between
//! them are one [`Span`] covering all of those levels.

use std::collections::VecDeque;
use std::time::Duration;

use kripke_check::Progress;

/// One progress report, with the time since the run started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    /// Time since the run started.
    pub at: Duration,
    /// The report.
    pub progress: Progress,
}

impl Sample {
    /// States expanded so far: every distinct state enters the queue once,
    /// so those no longer on it have been expanded.
    pub fn expanded(&self) -> u64 {
        self.progress.distinct.saturating_sub(self.progress.left)
    }
}

/// The states found while the levels `from..to` were being expanded, which
/// are the states of depths `from + 1..=to`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The first level expanded.
    pub from: u64,
    /// The level after the last one expanded.
    pub to: u64,
    /// Distinct states found.
    pub found: u64,
    /// How long the levels took, from the first report in `from` to the
    /// first in `to`.
    pub took: Duration,
    /// States on the queue at the first report in `from`.
    pub queue: u64,
}

impl Span {
    /// How many levels the span covers.
    pub fn levels(&self) -> u64 {
        self.to - self.from
    }

    /// States found per level, on average over the span.
    #[expect(
        clippy::cast_precision_loss,
        reason = "an average for display and fitting; exact to 2^53 states"
    )]
    pub fn per_level(&self) -> f64 {
        self.found as f64 / self.levels() as f64
    }
}

/// The pace over a stretch of time, in states a minute.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    /// Distinct states found a minute.
    pub distinct: f64,
    /// States generated a minute.
    pub generated: f64,
    /// States expanded a minute.
    pub expanded: f64,
}

/// The first report seen in a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mark {
    level: u64,
    at: Duration,
    distinct: u64,
    queue: u64,
}

/// The reports of one run, as levels and a recent pace.
#[derive(Debug, Clone)]
pub struct History {
    window: Duration,
    marks: Vec<Mark>,
    recent: VecDeque<Sample>,
}

impl History {
    /// An empty history whose pace is measured over the last `window`.
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            marks: Vec::new(),
            recent: VecDeque::new(),
        }
    }

    /// Records a report. One earlier than the last, or from a lower level,
    /// is ignored: the search's reports only move forward.
    pub fn push(&mut self, sample: Sample) {
        if let Some(last) = self.recent.back()
            && (sample.at < last.at || sample.progress.level < last.progress.level)
        {
            return;
        }
        if self
            .marks
            .last()
            .is_none_or(|m| sample.progress.level > m.level)
        {
            self.marks.push(Mark {
                level: sample.progress.level,
                at: sample.at,
                distinct: sample.progress.distinct,
                queue: sample.progress.left,
            });
        }
        self.recent.push_back(sample);
        // Keep the newest sample at or before the window's start, so the
        // pace always covers the whole window once the run is that long.
        let start = sample.at.saturating_sub(self.window);
        while self.recent.len() > 2 && self.recent[1].at <= start {
            self.recent.pop_front();
        }
    }

    /// The latest report.
    pub fn latest(&self) -> Option<Sample> {
        self.recent.back().copied()
    }

    /// The levels finished since the first report, oldest first.
    pub fn spans(&self) -> Vec<Span> {
        self.marks
            .windows(2)
            .map(|w| Span {
                from: w[0].level,
                to: w[1].level,
                found: w[1].distinct.saturating_sub(w[0].distinct),
                took: w[1].at.saturating_sub(w[0].at),
                queue: w[0].queue,
            })
            .collect()
    }

    /// The level being expanded: its number, the states found in it so far
    /// and how long it has taken so far.
    pub fn current(&self) -> Option<(u64, u64, Duration)> {
        let mark = self.marks.last()?;
        let latest = self.recent.back()?;
        Some((
            mark.level,
            latest.progress.distinct.saturating_sub(mark.distinct),
            latest.at.saturating_sub(mark.at),
        ))
    }

    /// The pace between the oldest report kept and the latest; none until
    /// two reports are apart in time.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a pace for display; exact to 2^53 states"
    )]
    pub fn pace(&self) -> Option<Pace> {
        let (first, last) = (self.recent.front()?, self.recent.back()?);
        let minutes = last.at.saturating_sub(first.at).as_secs_f64() / 60.0;
        if minutes <= 0.0 {
            return None;
        }
        let per_minute = |a: u64, b: u64| b.saturating_sub(a) as f64 / minutes;
        Some(Pace {
            distinct: per_minute(first.progress.distinct, last.progress.distinct),
            generated: per_minute(first.progress.generated, last.progress.generated),
            expanded: per_minute(first.expanded(), last.expanded()),
        })
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod history_tests;
