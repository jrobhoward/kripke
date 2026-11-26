//! What can be wrong with a puzzle's text.

use thiserror::Error;

/// A puzzle that cannot be read, or that breaks the rules as given.
#[derive(Debug, Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum PuzzleError {
    /// A character that is neither a cell nor decoration.
    #[error(
        "line {line}: unexpected character {found:?} (a cell is a digit 1 to 9, or `.`, `0` or `_` when empty)"
    )]
    Character {
        /// The line, from 1.
        line: usize,
        /// The character.
        found: char,
    },
    /// Not 81 cells.
    #[error("a Sudoku has 81 cells, and this has {0}")]
    Cells(usize),
    /// Two givens that the rules do not allow together.
    #[error("the {digit} in row {row}, column {column} is twice in its row, column or box")]
    Conflict {
        /// The digit.
        digit: u8,
        /// Its row, from 1.
        row: usize,
        /// Its column, from 1.
        column: usize,
    },
    /// A value of kripke's that is not a grid.
    #[error("not a grid of 9 rows of 9 digits: {0}")]
    NotAGrid(String),
}
