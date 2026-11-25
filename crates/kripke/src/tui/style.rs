//! The view's colours: the terminal's named colours only, so they follow
//! its theme, and none when `NO_COLOR` is set to anything
//! (<https://no-color.org>); bold and dim stay.

use std::env;

use ratatui::style::{Color, Style};

use super::estimate::Estimate;
use super::procfs::Machine;
use crate::run::Ended;

/// Free memory below this share of the machine's is a warning.
const FREE_LOW: f64 = 0.2;
/// Free memory below this share of the machine's is a danger.
const FREE_VERY_LOW: f64 = 0.1;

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

    /// How free memory `machine` is shown.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a share of memory; exact to 2^53 bytes"
    )]
    pub fn free(self, machine: Machine) -> Style {
        if machine.total == 0 {
            return Style::default();
        }
        let share = machine.available as f64 / machine.total as f64;
        if share < FREE_VERY_LOW {
            self.bad()
        } else if share < FREE_LOW {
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
