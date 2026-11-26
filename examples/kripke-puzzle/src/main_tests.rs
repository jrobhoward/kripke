#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::PathBuf;

use serde_json::json;

use super::{Args, parse_args, solution};
use crate::checker::Found;
use crate::sudoku::Order;

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

#[test]
fn parse_args____a_file_alone____takes_the_defaults() {
    let got = parse_args(&args(&["p.txt"]), None).unwrap();

    assert_eq!(
        got,
        Some(Args {
            file: "p.txt".to_owned(),
            unique: false,
            order: Order::Tightest,
            kripke: PathBuf::from("kripke"),
            workers: "auto".to_owned(),
            keep: None,
        })
    );
}

#[test]
fn parse_args____every_option____is_read() {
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

    let got = parse_args(&args(&words), Some("/env".to_owned()))
        .unwrap()
        .unwrap();

    assert_eq!(
        got,
        Args {
            file: "-".to_owned(),
            unique: true,
            order: Order::AnyCell,
            kripke: PathBuf::from("/k"),
            workers: "4".to_owned(),
            keep: Some(PathBuf::from("d")),
        }
    );
}

#[test]
fn parse_args____kripke_bin_in_the_environment____names_the_binary() {
    let got = parse_args(&args(&["p.txt"]), Some("/env/kripke".to_owned()))
        .unwrap()
        .unwrap();

    assert_eq!(got.kripke, PathBuf::from("/env/kripke"));
}

#[test]
fn parse_args____help____is_none() {
    assert_eq!(parse_args(&args(&["--help"]), None).unwrap(), None);
}

#[test]
fn parse_args____mistakes____are_errors() {
    for words in [
        &[][..],
        &["--bogus", "p.txt"],
        &["a.txt", "b.txt"],
        &["p.txt", "--workers"],
        &["--order", "last", "p.txt"],
    ] {
        assert!(parse_args(&args(words), None).is_err(), "{words:?}");
    }
}

fn found(verdict: &str, grid: serde_json::Value) -> Found {
    Found {
        verdict: verdict.to_owned(),
        distinct: 1,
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
