#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::PathBuf;

use serde_json::json;

use super::{Args, Puzzle, grouped, parse_args, run_dir, solution, turns_of};
use crate::checker::Found;
use crate::cube::{Cube, Metric, Turn};
use crate::hanoi::Spec;
use crate::sudoku::Order;

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

fn defaults(file: Option<&str>) -> Args {
    Args {
        file: file.map(str::to_owned),
        kripke: PathBuf::from("kripke"),
        workers: "auto".to_owned(),
        keep: None,
        tui: false,
        unique: false,
        order: Order::Tightest,
        size: 2,
        metric: Metric::Face,
        count: false,
        print_spec: None,
        spec: Spec::Seq,
        pegs: 3,
        moves: false,
    }
}

#[test]
fn parse_args____a_file_alone____takes_the_defaults() {
    for puzzle in [Puzzle::Sudoku, Puzzle::Cube] {
        let got = parse_args(puzzle, &args(&["p.txt"]), None).unwrap();

        assert_eq!(got, Some(defaults(Some("p.txt"))));
    }
}

#[test]
fn parse_args____every_sudoku_option____is_read() {
    let words = [
        "--unique",
        "--order",
        "any",
        "--kripke",
        "/k",
        "--workers",
        "4",
        "--keep",
        "d",
        "-",
    ];

    let got = parse_args(Puzzle::Sudoku, &args(&words), Some("/env".to_owned()))
        .unwrap()
        .unwrap();

    assert_eq!(
        got,
        Args {
            unique: true,
            order: Order::AnyCell,
            kripke: PathBuf::from("/k"),
            workers: "4".to_owned(),
            keep: Some(PathBuf::from("d")),
            ..defaults(Some("-"))
        }
    );
}

#[test]
fn parse_args____every_cube_option____is_read() {
    let solve = parse_args(
        Puzzle::Cube,
        &args(&["--size", "3", "--quarter", "c.txt"]),
        None,
    )
    .unwrap()
    .unwrap();
    let count = parse_args(Puzzle::Cube, &args(&["--count"]), None)
        .unwrap()
        .unwrap();
    let print = parse_args(Puzzle::Cube, &args(&["--print-spec", "3"]), None)
        .unwrap()
        .unwrap();

    assert_eq!(
        solve,
        Args {
            size: 3,
            metric: Metric::Quarter,
            ..defaults(Some("c.txt"))
        }
    );
    assert_eq!(
        count,
        Args {
            count: true,
            ..defaults(None)
        }
    );
    assert_eq!(
        print,
        Args {
            print_spec: Some(3),
            ..defaults(None)
        }
    );
}

#[test]
fn parse_args____kripke_bin_in_the_environment____names_the_binary() {
    let got = parse_args(
        Puzzle::Sudoku,
        &args(&["p.txt"]),
        Some("/env/kripke".to_owned()),
    )
    .unwrap()
    .unwrap();

    assert_eq!(got.kripke, PathBuf::from("/env/kripke"));
}

#[test]
fn parse_args____help____is_none() {
    assert_eq!(
        parse_args(Puzzle::Cube, &args(&["--help"]), None).unwrap(),
        None
    );
}

#[test]
fn parse_args____mistakes____are_errors() {
    let cases: [(Puzzle, &[&str]); 9] = [
        (Puzzle::Sudoku, &[]),
        (Puzzle::Sudoku, &["--bogus", "p.txt"]),
        (Puzzle::Sudoku, &["a.txt", "b.txt"]),
        (Puzzle::Sudoku, &["p.txt", "--workers"]),
        (Puzzle::Sudoku, &["--order", "last", "p.txt"]),
        // Each puzzle has its own options.
        (Puzzle::Sudoku, &["--quarter", "p.txt"]),
        (Puzzle::Cube, &["--unique", "c.txt"]),
        (Puzzle::Cube, &["--size", "4", "c.txt"]),
        (Puzzle::Cube, &["--count", "c.txt"]),
    ];

    for (puzzle, words) in cases {
        assert!(parse_args(puzzle, &args(words), None).is_err(), "{words:?}");
    }
}

#[test]
fn parse_args____every_hanoi_option____is_read() {
    let words = [
        "--spec", "disks", "--pegs", "4", "--count", "--moves", "--tui", "9",
    ];

    let got = parse_args(Puzzle::Hanoi, &args(&words), None)
        .unwrap()
        .unwrap();

    assert_eq!(
        got,
        Args {
            spec: Spec::Disks,
            pegs: 4,
            count: true,
            moves: true,
            tui: true,
            ..defaults(Some("9"))
        }
    );
}

#[test]
fn parse_args____hanoi_mistakes____are_errors() {
    let cases: [&[&str]; 6] = [
        &[],
        &["--count"],
        &["--pegs", "4", "5"],
        &["--pegs", "2", "--spec", "disks", "5"],
        &["--spec", "bits", "5"],
        &["--size", "3", "5"],
    ];

    for words in cases {
        assert!(
            parse_args(Puzzle::Hanoi, &args(words), None).is_err(),
            "{words:?}"
        );
    }
}

#[test]
fn grouped____a_number____has_its_thousands_apart() {
    for (n, text) in [
        (0, "0"),
        (999, "999"),
        (1_000, "1,000"),
        (14_348_907, "14,348,907"),
    ] {
        assert_eq!(grouped(n), text);
    }
}

fn walked(verdict: &str, actions: &[&str]) -> Found {
    let mut trace = vec![json!({"action": "Initial predicate"})];
    trace.extend(actions.iter().map(|a| json!({"action": a})));
    Found {
        verdict: verdict.to_owned(),
        distinct: 1,
        depth: 1,
        seconds: 0.0,
        trace,
    }
}

#[test]
fn turns_of____a_violation_whose_actions_solve_the_cube____is_those_turns() {
    let start = Cube::parse("R U2", 2).unwrap();

    let got = turns_of(
        &walked("invariant_violated", &["UpHalf", "RightCounter"]),
        &start,
    );

    let words: Vec<String> = got.unwrap().unwrap().iter().map(Turn::to_string).collect();
    assert_eq!(words, ["U2", "R'"]);
}

#[test]
fn turns_of____a_solved_start____is_no_turns() {
    let got = turns_of(&walked("invariant_violated_initial", &[]), &Cube::solved(2));

    assert_eq!(got.unwrap(), Some(Vec::new()));
}

#[test]
fn turns_of____a_pass____is_no_solution() {
    let start = Cube::parse("R", 2).unwrap();

    assert_eq!(turns_of(&walked("pass", &[]), &start).unwrap(), None);
}

#[test]
fn turns_of____actions_that_do_not_solve_it_or_are_no_turns____is_an_error() {
    let start = Cube::parse("R U2", 2).unwrap();

    assert!(turns_of(&walked("invariant_violated", &["UpHalf"]), &start).is_err());
    assert!(turns_of(&walked("invariant_violated", &["Next"]), &start).is_err());
    assert!(turns_of(&walked("deadlock", &[]), &start).is_err());
}

fn found(verdict: &str, grid: serde_json::Value) -> Found {
    Found {
        verdict: verdict.to_owned(),
        distinct: 1,
        depth: 1,
        seconds: 0.0,
        trace: vec![json!({"variables": [{"name": "grid", "json": grid}]})],
    }
}

/// A full grid by the rules: row r, column c holds (3r + r/3 + c) mod 9 + 1.
fn full() -> Vec<Vec<usize>> {
    (0..9)
        .map(|r| (0..9).map(|c| (3 * r + r / 3 + c) % 9 + 1).collect())
        .collect()
}

#[test]
fn solution____a_violation_ending_in_a_solved_grid____is_that_grid() {
    let got = solution(&found("invariant_violated", json!(full()))).unwrap();

    assert_eq!(got.unwrap().0[0], [1, 2, 3, 4, 5, 6, 7, 8, 9]);
}

#[test]
fn solution____a_pass____is_no_solution() {
    let got = solution(&Found {
        verdict: "pass".to_owned(),
        distinct: 1,
        depth: 1,
        seconds: 0.0,
        trace: Vec::new(),
    });

    assert_eq!(got.unwrap(), None);
}

#[test]
fn solution____a_grid_that_breaks_the_rules_or_another_verdict____is_an_error() {
    let mut twice = full();
    twice[0][0] = 2;
    let mut hole = full();
    hole[4][4] = 0;

    assert!(solution(&found("invariant_violated", json!(twice))).is_err());
    assert!(solution(&found("invariant_violated", json!(hole))).is_err());
    assert!(solution(&found("evaluation_error", json!(full()))).is_err());
}

#[test]
fn run_dir____the_cache_named____is_under_it_and_made() {
    let cache = tempfile::tempdir().unwrap();

    let got = run_dir("hanoi", Some(cache.path().into()), None).unwrap();

    assert!(
        got.starts_with(cache.path().join("kripke-puzzle")),
        "{}",
        got.display()
    );
    assert!(
        got.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("hanoi-")
    );
    assert!(got.is_dir());
}

#[test]
fn run_dir____home_alone____is_under_its_cache() {
    let home = tempfile::tempdir().unwrap();

    let got = run_dir("cube", Some("".into()), Some(home.path().into())).unwrap();

    assert!(
        got.starts_with(home.path().join(".cache/kripke-puzzle")),
        "{}",
        got.display()
    );
}

#[test]
fn run_dir____neither____is_an_error() {
    let got = run_dir("cube", None, None);

    assert!(got.is_err());
}
