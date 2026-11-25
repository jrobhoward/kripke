#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::time::{Duration, UNIX_EPOCH};

use super::{elapsed, exit_status, grouped, initial_line, run_dir_name, timestamp};
use crate::search::Verdict;

#[test]
fn run_dir_name____an_instant____is_tlcs_states_directory_name() {
    let got = run_dir_name(UNIX_EPOCH + Duration::from_secs(1_795_374_468));

    assert_eq!(got, "26-11-22-19-07-48");
}

#[test]
fn timestamp____known_instants____give_utc_dates() {
    let instants = [0, 951_782_400, 1_795_374_468];

    let got: Vec<String> = instants
        .iter()
        .map(|&s| timestamp(UNIX_EPOCH + Duration::from_secs(s)))
        .collect();

    assert_eq!(
        got,
        [
            "1970-01-01 00:00:00",
            "2000-02-29 00:00:00",
            "2026-11-22 19:07:48"
        ]
    );
}

#[test]
fn elapsed____durations____print_as_tlc() {
    let durations = [5, 192, 57_720];

    let got: Vec<String> = durations
        .iter()
        .map(|&s| elapsed(Duration::from_secs(s)))
        .collect();

    assert_eq!(got, ["05s", "03min 12s", "16h 02min"]);
}

#[test]
fn grouped____large_count____has_separators() {
    let n = 1_233_257_978;

    let got = grouped(n);

    assert_eq!(got, "1,233,257,978");
}

#[test]
fn initial_line____one_state____is_singular() {
    let at = UNIX_EPOCH;

    let got = (initial_line(1, 1, at), initial_line(4, 4, at));

    assert!(got.0.contains("1 distinct state generated"));
    assert!(got.1.contains("4 distinct states generated"));
}

#[test]
fn initial_line____duplicates____gives_both_counts_as_tlc() {
    let got = initial_line(2, 1, UNIX_EPOCH);

    // TLC 2026.02.28, under SYMMETRY.
    assert!(
        got.starts_with(
            "Finished computing initial states: 2 states generated, with 1 of them distinct at "
        ),
        "{got}"
    );
}

#[test]
fn exit_status____verdicts____follow_tlc() {
    let verdicts = [
        Verdict::Pass,
        Verdict::AssumptionFalse(String::new()),
        Verdict::Deadlock,
        Verdict::InvariantViolated("I".to_owned()),
        Verdict::ActionPropertyViolated("P".to_owned()),
    ];

    let got: Vec<u8> = verdicts.iter().map(exit_status).collect();

    assert_eq!(got, [0, 10, 11, 12, 13]);
}
