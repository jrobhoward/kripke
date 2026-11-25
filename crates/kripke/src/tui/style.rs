//! The view's colours: the terminal's named colours only, so they follow
//! its theme, and none when `NO_COLOR` is set to anything
//! (<https://no-color.org>); bold and dim stay.

use std::env;

use ratatui::style::{Color, Style};

use super::estimate::Estimate;
use super::system::{Filesystem, Machine};
use crate::run::Ended;

/// Free memory below this share of the machine's is a warning.
const FREE_LOW: f64 = 0.2;
/// Free memory below this share of the machine's is a danger.
const FREE_VERY_LOW: f64 = 0.1;
/// Free disk below this share of the filesystem is a warning.
const DISK_LOW: f64 = 0.1;
/// Free disk below this share of the filesystem is a danger.
const DISK_VERY_LOW: f64 = 0.05;

/// The colours the view draws with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    color: bool,
}

impl Palette {
    /// Colours, unless `NO_COLOR` is set to a value that is not empty.
    pub fn from_env() -> Self {
        Self::new(env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()))
    }

    /// Colours when `color`, otherwise plain text.
    pub fn new(color: bool) -> Self {
        Self { color }
    }

    fn fg(self, color: Color) -> Style {
        if self.color {
            Style::default().fg(color)
        } else {
            Style::default()
        }
    }

    /// The search going on.
    pub fn active(self) -> Style {
        self.fg(Color::Cyan)
    }

    /// Something to watch: a checkpoint, a stop, levels still growing.
    pub fn warn(self) -> Style {
        self.fg(Color::Yellow)
    }

    /// No error, or levels shrinking.
    pub fn good(self) -> Style {
        self.fg(Color::Green)
    }

    /// A violation, an error, or memory nearly gone.
    pub fn bad(self) -> Style {
        self.fg(Color::Red)
    }

    /// How a run that `ended` is shown.
    pub fn ended(self, ended: Ended) -> Style {
        match ended {
            Ended::Passed => self.good(),
            Ended::Violated | Ended::Failed => self.bad(),
            Ended::Stopped => self.warn(),
        }
    }

    /// How `left` of `total` is shown: a danger below `very_low` of it, a
    /// warning below `low`.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a share of bytes; exact to 2^53"
    )]
    fn left(self, left: u64, total: u64, low: f64, very_low: f64) -> Style {
        if total == 0 {
            return Style::default();
        }
        let share = left as f64 / total as f64;
        if share < very_low {
            self.bad()
        } else if share < low {
            self.warn()
        } else {
            Style::default()
        }
    }

    /// How free memory `machine` is shown.
    pub fn free(self, machine: Machine) -> Style {
        self.left(machine.available, machine.total, FREE_LOW, FREE_VERY_LOW)
    }

    /// How the free space of `filesystem` is shown.
    pub fn disk_free(self, filesystem: Filesystem) -> Style {
        self.left(filesystem.free, filesystem.total, DISK_LOW, DISK_VERY_LOW)
    }

    /// How swap in use is shown: any is worth noticing on a long run.
    pub fn swap(self) -> Style {
        self.warn()
    }

    /// How the machine's `load` is shown on `cores`: a warning when more
    /// is runnable than there are cores, so something competes with the
    /// search.
    #[expect(clippy::cast_precision_loss, reason = "a core count far below 2^53")]
    pub fn load(self, load: f64, cores: usize) -> Style {
        if load > cores as f64 {
            self.warn()
        } else {
            Style::default()
        }
    }

    /// How the estimate of the time left is shown.
    pub fn estimate(self, estimate: &Estimate) -> Style {
        match estimate {
            Estimate::Unknown => Style::default(),
            Estimate::Growing { .. } => self.warn(),
            Estimate::Shrinking { .. } => self.good(),
        }
    }
}

#[cfg(test)]
#[path = "style_tests.rs"]
mod style_tests;
