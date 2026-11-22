//! Levels and source locations.

use std::fmt;
use std::sync::Arc;

/// The level of an expression, as SANY computes it: what it may depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Constants only.
    Constant,
    /// Unprimed variables: a state predicate or state function.
    State,
    /// Primed variables: an action.
    Action,
    /// Temporal operators: a temporal formula.
    Temporal,
}

impl Level {
    /// The level SANY numbers `n` (0 to 3).
    #[must_use]
    pub fn from_number(n: u32) -> Option<Self> {
        Some(match n {
            0 => Self::Constant,
            1 => Self::State,
            2 => Self::Action,
            3 => Self::Temporal,
            _ => return None,
        })
    }
}

/// Where a node is in the source: a range of lines and columns of a module.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Loc {
    /// The module's name (SANY's file name without `.tla`).
    pub module: Arc<str>,
    /// First line, from 1.
    pub begin_line: u32,
    /// First column, from 1.
    pub begin_column: u32,
    /// Last line.
    pub end_line: u32,
    /// Last column.
    pub end_column: u32,
}

impl fmt::Display for Loc {
    /// TLC's form: `line 399, col 5 to line 404, col 40 of module M`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, col {} to line {}, col {} of module {}",
            self.begin_line, self.begin_column, self.end_line, self.end_column, self.module
        )
    }
}
