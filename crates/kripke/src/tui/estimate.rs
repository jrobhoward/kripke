//! An estimate of the time left, fitted to the levels so far.
//!
//! The states each level finds are fitted, over the last few levels, to
//! `a·r^level` by least squares on their logarithms. While `r` is 1 or more
//! the state space is still growing and nothing is estimated. Below 1, the
//! levels still to come are taken to shrink by `r` each, so the states still
//! to be found are the rest of that geometric series; the time left is
//! those and the queue, at the recent pace of expansion. A state space
//! whose levels grow again after shrinking (several peaks) makes the
//! estimate wrong until the fit window has passed the turn, which is why
//! it is shown as an estimate.

use std::time::Duration;

use super::history::Span;

/// How many of the latest levels the fit uses.
pub const FIT_LEVELS: u64 = 8;

/// The fewest levels a fit needs.
const LEAST_LEVELS: u64 = 3;

/// What the fit says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Estimate {
    /// Too few levels, or too little pace, to fit.
    Unknown,
    /// The levels are not shrinking: each finds `ratio` times the states of
    /// the one before.
    Growing {
        /// The fitted ratio between levels, 1 or more.
        ratio: f64,
    },
    /// The levels are shrinking.
    Shrinking {
        /// The fitted ratio between levels, below 1.
        ratio: f64,
        /// Distinct states still to be found, by the fit.
        to_find: u64,
        /// The time left, by the fit and the pace.
        left: Duration,
    },
}

/// The fit of `a·r^level` to the latest [`FIT_LEVELS`] levels of `spans`:
/// `(ln a, ln r)`. Each span's average per level stands at its middle,
/// weighted by the levels it covers. `None` with fewer than
/// [`LEAST_LEVELS`] levels, fewer than two spans, or a span that found
/// nothing (the next level is empty, so the search is about to end).
#[expect(
    clippy::cast_precision_loss,
    reason = "level numbers and weights far below 2^53"
)]
pub fn fit(spans: &[Span]) -> Option<(f64, f64)> {
    let mut chosen = Vec::new();
    let mut levels = 0;
    for span in spans.iter().rev() {
        if levels >= FIT_LEVELS {
            break;
        }
        if span.found == 0 {
            return None;
        }
        levels += span.levels();
        chosen.push(span);
    }
    if levels < LEAST_LEVELS || chosen.len() < 2 {
        return None;
    }
    let points: Vec<(f64, f64, f64)> = chosen
        .iter()
        .map(|s| {
            let middle = (s.from + s.to - 1) as f64 / 2.0;
            (middle, s.per_level().ln(), s.levels() as f64)
        })
        .collect();
    let weight: f64 = points.iter().map(|p| p.2).sum();
    let mean_x = points.iter().map(|p| p.0 * p.2).sum::<f64>() / weight;
    let mean_y = points.iter().map(|p| p.1 * p.2).sum::<f64>() / weight;
    let sxx: f64 = points.iter().map(|p| p.2 * (p.0 - mean_x).powi(2)).sum();
    if sxx <= 0.0 {
        return None;
    }
    let sxy: f64 = points
        .iter()
        .map(|p| p.2 * (p.0 - mean_x) * (p.1 - mean_y))
        .sum();
    let slope = sxy / sxx;
    Some((mean_y - slope * mean_x, slope))
}

/// The estimate from the finished `spans`, the level being expanded and
/// the states found in it so far, the states on the queue, and the states
/// expanded a minute.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "an estimate: counts far below 2^53, and the result clamped to u64's range"
)]
pub fn estimate(
    spans: &[Span],
    level: u64,
    found_in_level: u64,
    queue: u64,
    expanded_per_minute: f64,
) -> Estimate {
    let Some((ln_a, ln_r)) = fit(spans) else {
        return Estimate::Unknown;
    };
    let ratio = ln_r.exp();
    if ratio >= 1.0 {
        return Estimate::Growing { ratio };
    }
    if expanded_per_minute <= 0.0 {
        return Estimate::Unknown;
    }
    // The states the level being expanded and every later one find: the
    // series a·r^level + a·r^(level+1) + ... = a·r^level / (1 - r).
    let series = (ln_a + ln_r * level as f64).exp() / (1.0 - ratio);
    let to_find = (series - found_in_level as f64).max(0.0).round();
    let minutes = (to_find + queue as f64) / expanded_per_minute;
    let left = Duration::try_from_secs_f64(minutes * 60.0).unwrap_or(Duration::MAX);
    Estimate::Shrinking {
        ratio,
        to_find: to_find.min(u64::MAX as f64) as u64,
        left,
    }
}

#[cfg(test)]
#[path = "estimate_tests.rs"]
mod estimate_tests;
