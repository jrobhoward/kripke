//! What can be wrong with a puzzle's text.

use thiserror::Error;

/// A signal that stopped the run: `kripke` was sent it too and has ended.
/// Unix only, where signals are forwarded (`forward`).
#[cfg(unix)]
#[derive(Debug, Error, PartialEq, Eq)]
#[error("stopped by signal {0}")]
pub struct Interrupted(pub i32);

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
    /// A word of a scramble that is not a turn.
    #[error("{0:?} is not a turn (a face U, D, F, B, L or R, then nothing, 2 or ')")]
    Turn(String),
    /// A label that is not a face's letter.
    #[error("{0:?} is not a face (U:, D:, F:, B:, L: or R: comes before its stickers)")]
    FaceLabel(String),
    /// A face given twice.
    #[error("face {0} is given twice")]
    FaceTwice(char),
    /// A face not given.
    #[error("face {0} is missing")]
    FaceMissing(char),
    /// A face that is neither 2 × 2 nor 3 × 3, or not the size of the others.
    #[error(
        "face {0} has {1} stickers (4 a face for a 2 x 2 x 2 cube, 9 for a 3 x 3 x 3, every face alike)"
    )]
    FaceSize(char, usize),
    /// A sticker that is not a letter or a digit.
    #[error("a color is a letter or a digit, not {0:?}")]
    Colour(char),
    /// Colors that are not six of as many stickers each.
    #[error("a cube has six colors with {0} stickers of each")]
    Colours(usize),
    /// A trace whose turns do not solve the cube.
    #[error("kripke's counterexample does not solve the cube: {0}")]
    NotASolution(String),
    /// A step of a trace that is not a state of the towers.
    #[error("not a state of the towers: {0}")]
    NotAState(String),
    /// A trace that is not a solution of the towers.
    #[error("kripke's counterexample does not solve the towers: {0}")]
    NotHanoi(String),
    /// A value of kripke's that is not a grid.
    #[error("not a grid of 9 rows of 9 digits: {0}")]
    NotAGrid(String),
}
