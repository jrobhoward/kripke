#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::PathBuf;

use serde_json::json;

use super::{Checker, Found};

fn result() -> String {
    json!({
        "verdict": "invariant_violated",
        "distinct": 7,
        "depth": 2,
        "seconds": 0.5,
        "trace": [
            {"number": 1, "action": "Initial predicate",
             "variables": [{"name": "x", "tla": "0", "json": 0}]},
            {"number": 2, "action": "Next",
             "variables": [{"name": "x", "tla": "1", "json": 1},
                           {"name": "y", "tla": "<<2>>", "json": [2]}]},
        ],
    })
    .to_string()
}

#[test]
fn from_result____a_violation____has_the_verdict_counts_and_trace() {
    let found = Found::from_result(&result()).unwrap();

    assert_eq!(found.verdict, "invariant_violated");
    assert_eq!(found.distinct, 7);
    assert_eq!(found.depth, 2);
    assert_eq!(found.actions(), ["Next"]);
    assert!((found.seconds - 0.5).abs() < 1e-9);
    assert_eq!(found.trace.len(), 2);
}

#[test]
fn last____a_variable_of_the_last_state____is_its_json_form() {
    let found = Found::from_result(&result()).unwrap();

    assert_eq!(found.last("x"), Some(&json!(1)));
    assert_eq!(found.last("y"), Some(&json!([2])));
    assert_eq!(found.last("z"), None);
}

#[test]
fn from_result____a_pass____has_no_trace() {
    let text = json!({"verdict": "pass", "distinct": 3, "seconds": 0.1, "trace": []}).to_string();

    let found = Found::from_result(&text).unwrap();

    assert_eq!(found.verdict, "pass");
    assert_eq!(found.last("x"), None);
}

#[test]
fn from_result____text_that_is_not_a_result____is_an_error() {
    assert!(Found::from_result("not json").is_err());
    assert!(Found::from_result("{}").is_err());
}

#[test]
fn check____a_binary_that_is_not_there____says_how_to_name_it() {
    let dir = tempfile::tempdir().unwrap();
    let checker = Checker {
        kripke: PathBuf::from("/nonexistent/kripke"),
        workers: "1".to_owned(),
        tui: false,
    };

    let got = checker.check(dir.path(), "M", &[("M.tla", ""), ("M.cfg", "")]);

    let message = format!("{:#}", got.unwrap_err());
    assert!(message.contains("--kripke PATH or KRIPKE_BIN"), "{message}");
    assert!(dir.path().join("M.tla").exists());
}
