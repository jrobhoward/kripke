#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use serde_json::json;

use super::{Grid, MODULE, Order, Question, SPEC, config, module};
use crate::error::PuzzleError;

const EASY: &str = include_str!("../../sudoku/puzzles/easy.txt");

const EASY_SOLVED: &str = "\
5 3 4 | 6 7 8 | 9 1 2
6 7 2 | 1 9 5 | 3 4 8
1 9 8 | 3 4 2 | 5 6 7
------+-------+------
8 5 9 | 7 6 1 | 4 2 3
4 2 6 | 8 5 3 | 7 9 1
7 1 3 | 9 2 4 | 8 5 6
------+-------+------
9 6 1 | 5 3 7 | 2 8 4
2 8 7 | 4 1 9 | 6 3 5
3 4 5 | 2 8 6 | 1 7 9
";

#[test]
fn parse____a_drawn_grid_with_a_comment____reads_81_cells_by_rows() {
    let grid = Grid::parse(EASY).unwrap();

    assert_eq!(grid.0[0], [5, 3, 0, 0, 7, 0, 0, 0, 0]);
    assert_eq!(grid.0[8], [0, 0, 0, 0, 8, 0, 0, 7, 9]);
    assert_eq!(grid.empty(), 51);
    assert!(!grid.is_full());
}

#[test]
fn parse____one_line_of_81_characters____is_the_same_grid() {
    let line = "53..7....6..195....98....6.8...6...34..8.3..17...2...6.6....28....419..5....8..79";

    let grid = Grid::parse(line).unwrap();

    assert_eq!(grid, Grid::parse(EASY).unwrap());
}

#[test]
fn parse____zero_and_underscore____are_empty_cells() {
    let text = format!("0_.{}", ".".repeat(78));

    let grid = Grid::parse(&text).unwrap();

    assert_eq!(grid.empty(), 81);
}

#[test]
fn parse____a_letter____is_refused_with_its_line() {
    let text = format!("# a comment\n{}\n..x", ".".repeat(9));

    let got = Grid::parse(&text);

    assert_eq!(
        got,
        Err(PuzzleError::Character {
            line: 3,
            found: 'x'
        })
    );
}

#[test]
fn parse____too_few_cells____is_refused_with_their_number() {
    let got = Grid::parse("123456789");

    assert_eq!(got, Err(PuzzleError::Cells(9)));
}

#[test]
fn parse____a_digit_twice_in_a_row_column_or_box____is_refused_at_the_first() {
    let empty = ".".repeat(81);
    let in_row = format!("5.......5{}", &empty[9..]);
    let in_column = format!("5{}5{}", &empty[1..27], &empty[28..]);
    let in_box = format!("5{}5{}", &empty[1..10], &empty[11..]);

    for text in [in_row, in_column, in_box] {
        let got = Grid::parse(&text);

        assert_eq!(
            got,
            Err(PuzzleError::Conflict {
                digit: 5,
                row: 1,
                column: 1
            }),
            "{text}"
        );
    }
}

#[test]
fn display____a_grid____is_drawn_in_the_form_parse_reads() {
    let solved = Grid::parse(EASY_SOLVED).unwrap();
    let puzzle = Grid::parse(EASY).unwrap();

    assert_eq!(solved.to_string(), EASY_SOLVED);
    assert_eq!(Grid::parse(&puzzle.to_string()).unwrap(), puzzle);
    assert!(puzzle.to_string().starts_with("5 3 . | . 7 . | . . .\n"));
    assert!(solved.is_full());
    assert_eq!(solved.conflict(), None);
}

#[test]
fn tla____a_grid____is_a_tuple_of_nine_rows() {
    let grid = Grid::parse(EASY).unwrap();

    let tla = grid.tla();

    assert!(
        tla.starts_with("<<\n    <<5, 3, 0, 0, 7, 0, 0, 0, 0>>,\n"),
        "{tla}"
    );
    assert!(
        tla.ends_with("    <<0, 0, 0, 0, 8, 0, 0, 7, 9>>\n>>"),
        "{tla}"
    );
    assert_eq!(tla.lines().count(), 11);
}

#[test]
fn from_json____kripkes_form_of_the_grid____is_the_grid() {
    let solved = Grid::parse(EASY_SOLVED).unwrap();
    let value = json!(solved.0);

    let got = Grid::from_json(&value);

    assert_eq!(got, Ok(solved));
}

#[test]
fn from_json____another_shape____is_refused() {
    let short = json!([[1, 2, 3]]);
    let wide = json!(vec![vec![10; 9]; 9]);
    let set = json!({"#set": [1]});

    for value in [short, wide, set] {
        let got = Grid::from_json(&value);

        assert!(matches!(got, Err(PuzzleError::NotAGrid(_))), "{value}");
    }
}

#[test]
fn module____a_puzzle____extends_the_specification_and_defines_the_grid() {
    let puzzle = Grid::parse(EASY).unwrap();

    let text = module(&puzzle, Question::Solve);

    assert!(text.starts_with(&format!("---- MODULE {MODULE} ----\n")));
    assert!(text.contains("EXTENDS Sudoku\n"));
    assert!(text.contains(&format!("PuzzleGiven == {}", puzzle.tla())));
    // No solution yet: any grid stands in for it.
    assert!(text.contains(&format!("PuzzleFound == {}", puzzle.tla())));
    assert!(text.ends_with("====\n"));
}

#[test]
fn module____asked_for_another_solution____defines_the_one_found() {
    let puzzle = Grid::parse(EASY).unwrap();
    let solved = Grid::parse(EASY_SOLVED).unwrap();

    let text = module(&puzzle, Question::Other(solved));

    assert!(text.contains(&format!("PuzzleFound == {}", solved.tla())));
}

#[test]
fn config____each_order_and_question____names_its_action_and_invariant() {
    let solved = Grid::parse(EASY_SOLVED).unwrap();

    let first = config(Order::FirstCell, Question::Solve);
    let any = config(Order::AnyCell, Question::Other(solved));

    let tightest = config(Order::Tightest, Question::Solve);
    assert!(tightest.contains("NEXT NextTightest\n"), "{tightest}");
    assert!(first.contains("NEXT Next\nINVARIANT Unsolved\n"), "{first}");
    assert!(any.contains("NEXT NextAny\nINVARIANT NoOther\n"), "{any}");
    assert!(first.contains("Given <- PuzzleGiven"));
    assert!(first.contains("CHECK_DEADLOCK FALSE"));
}

#[test]
fn spec____the_embedded_specification____defines_what_the_model_names() {
    for name in [
        "MODULE Sudoku ",
        "Given,",
        "Found ",
        "\nInit ==",
        "\nNext ==",
        "\nNextAny ==",
        "\nNextTightest ==",
        "\nUnsolved ==",
        "\nNoOther ==",
    ] {
        assert!(SPEC.contains(name), "{name}");
    }
}
