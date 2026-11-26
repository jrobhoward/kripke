//! Sudoku: a puzzle's text into the model `Sudoku.tla` checks, and the
//! counterexample's last state back into a grid.
//!
//! The specification (`examples/sudoku/Sudoku.tla`) takes the puzzle as a
//! constant, a tuple of rows. A `.cfg` file cannot hold a tuple, so the
//! puzzle goes into a generated module that extends the specification and
//! defines the grid, and the configuration replaces the constant with that
//! definition (`Given <- PuzzleGiven`), as models written for TLC do.

use std::fmt;

use serde_json::Value as Json;

use crate::error::PuzzleError;

/// The specification, written beside the generated module.
pub const SPEC: &str = include_str!("../../sudoku/Sudoku.tla");

/// The generated module's name.
pub const MODULE: &str = "SudokuPuzzle";

/// A grid: rows of digits, 0 an empty cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid(pub [[u8; 9]; 9]);

impl Grid {
    /// Reads a puzzle: 81 cells in rows, a digit each, or `.`, `0` or `_`
    /// for an empty one. Spaces, `|`, `-` and `+` are decoration, and a
    /// line that starts with `#` is a comment, so a grid may be drawn or
    /// written as one line of 81 characters.
    ///
    /// # Errors
    ///
    /// Another character, a number of cells other than 81, or a given
    /// that is twice in its row, column or box.
    pub fn parse(text: &str) -> Result<Self, PuzzleError> {
        let mut cells = Vec::with_capacity(81);
        for (n, line) in text.lines().enumerate() {
            if line.trim_start().starts_with('#') {
                continue;
            }
            for c in line.chars() {
                match c {
                    '1'..='9' => cells.push(c as u8 - b'0'),
                    '.' | '0' | '_' => cells.push(0),
                    '|' | '-' | '+' => {}
                    c if c.is_whitespace() => {}
                    found => return Err(PuzzleError::Character { line: n + 1, found }),
                }
            }
        }
        if cells.len() != 81 {
            return Err(PuzzleError::Cells(cells.len()));
        }
        let mut grid = Self([[0; 9]; 9]);
        for (i, digit) in cells.into_iter().enumerate() {
            grid.0[i / 9][i % 9] = digit;
        }
        match grid.conflict() {
            Some((row, column)) => Err(PuzzleError::Conflict {
                digit: grid.0[row][column],
                row: row + 1,
                column: column + 1,
            }),
            None => Ok(grid),
        }
    }

    /// The first cell, by rows, whose digit is also elsewhere in its row,
    /// column or box.
    #[must_use]
    pub fn conflict(&self) -> Option<(usize, usize)> {
        let cells = || (0..9).flat_map(|r| (0..9).map(move |c| (r, c)));
        cells().find(|&(r, c)| {
            let digit = self.0[r][c];
            digit != 0
                && cells().any(|(i, j)| {
                    (i, j) != (r, c)
                        && self.0[i][j] == digit
                        && (i == r || j == c || (i / 3 == r / 3 && j / 3 == c / 3))
                })
        })
    }

    /// Whether every cell has a digit.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.0.iter().flatten().all(|&d| d != 0)
    }

    /// Empty cells.
    #[must_use]
    pub fn empty(&self) -> usize {
        self.0.iter().flatten().filter(|&&d| d == 0).count()
    }

    /// The grid as a TLA+ tuple of rows.
    #[must_use]
    pub fn tla(&self) -> String {
        let rows: Vec<String> = self
            .0
            .iter()
            .map(|row| {
                let digits: Vec<String> = row.iter().map(u8::to_string).collect();
                format!("    <<{}>>", digits.join(", "))
            })
            .collect();
        format!("<<\n{}\n>>", rows.join(",\n"))
    }

    /// The grid from the `json` form of the variable `grid` in kripke's
    /// result: an array of 9 arrays of 9 numbers.
    ///
    /// # Errors
    ///
    /// A value of another shape.
    pub fn from_json(value: &Json) -> Result<Self, PuzzleError> {
        let bad = || PuzzleError::NotAGrid(value.to_string());
        let rows = value.as_array().filter(|r| r.len() == 9).ok_or_else(bad)?;
        let mut grid = Self([[0; 9]; 9]);
        for (r, row) in rows.iter().enumerate() {
            let row = row.as_array().filter(|r| r.len() == 9).ok_or_else(bad)?;
            for (c, cell) in row.iter().enumerate() {
                let digit = cell.as_u64().filter(|d| *d <= 9).ok_or_else(bad)?;
                grid.0[r][c] = u8::try_from(digit).map_err(|_| bad())?;
            }
        }
        Ok(grid)
    }
}

impl fmt::Display for Grid {
    /// The grid drawn with its boxes, `.` an empty cell: the form
    /// [`Grid::parse`] reads.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (r, row) in self.0.iter().enumerate() {
            if r == 3 || r == 6 {
                writeln!(f, "------+-------+------")?;
            }
            let cell = |c: usize| match row[c] {
                0 => '.',
                d => char::from(b'0' + d),
            };
            let third = |c: usize| format!("{} {} {}", cell(c), cell(c + 1), cell(c + 2));
            writeln!(f, "{} | {} | {}", third(0), third(3), third(6))?;
        }
        Ok(())
    }
}

/// Which next-state action the model uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// `NextTightest`: a step fills an empty cell with the fewest digits
    /// that fit.
    Tightest,
    /// `Next`: a step fills the first empty cell.
    FirstCell,
    /// `NextAny`: a step fills any empty cell (the tutorial's slow one).
    AnyCell,
}

impl Order {
    /// The order `--order` names.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "tightest" => Some(Self::Tightest),
            "first" => Some(Self::FirstCell),
            "any" => Some(Self::AnyCell),
            _ => None,
        }
    }
}

/// What the model asks kripke to refute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Question {
    /// `Unsolved`: its counterexample ends in a solution.
    Solve,
    /// `NoOther`: its counterexample ends in a solution other than this
    /// one.
    Other(Grid),
}

/// The generated module: the puzzle, and the solution found before when
/// the question is whether there is another.
#[must_use]
pub fn module(given: &Grid, question: Question) -> String {
    let found = match question {
        Question::Solve => *given,
        Question::Other(found) => found,
    };
    format!(
        "---- MODULE {MODULE} ----\n\
         \\* Generated by kripke-puzzle from a puzzle's text.\n\
         EXTENDS Sudoku\n\n\
         PuzzleGiven == {}\n\n\
         PuzzleFound == {}\n\
         ====\n",
        given.tla(),
        found.tla()
    )
}

/// The model's configuration. Deadlocks are not errors: a grid where no
/// digit fits the next cell is a dead end of the search, not a fault.
#[must_use]
pub fn config(order: Order, question: Question) -> String {
    let next = match order {
        Order::Tightest => "NextTightest",
        Order::FirstCell => "Next",
        Order::AnyCell => "NextAny",
    };
    let invariant = match question {
        Question::Solve => "Unsolved",
        Question::Other(_) => "NoOther",
    };
    format!(
        "CONSTANTS\n    Given <- PuzzleGiven\n    Found <- PuzzleFound\n\
         INIT Init\nNEXT {next}\nINVARIANT {invariant}\nCHECK_DEADLOCK FALSE\n"
    )
}

#[cfg(test)]
#[path = "sudoku_tests.rs"]
mod sudoku_tests;
