#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::time::{Duration, UNIX_EPOCH};

use jiff::tz::{Offset, TimeZone};

use super::{
    elapsed, grouped, initial_line, run_dir_name, timestamp, timestamp_in, verdict_status,
};
use crate::search::Verdict;

#[test]
fn run_dir_name____an_instant____is_tlcs_states_directory_name() {
    let at = UNIX_EPOCH + Duration::from_secs(1_795_374_468);

    let got = run_dir_name(at);

    assert_eq!(got, timestamp(at)[2..].replace([' ', ':'], "-"));
    assert_eq!(got.len(), "26-11-22-19-07-48".len());
}

#[test]
fn timestamp_in____utc____gives_utc_dates() {
    let instants = [0, 951_782_400, 1_795_374_468];

    let got: Vec<String> = instants
        .iter()
        .map(|&s| timestamp_in(UNIX_EPOCH + Duration::from_secs(s), &TimeZone::UTC))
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
fn timestamp_in____six_hours_behind_utc____gives_the_local_time_and_date() {
    let zone = TimeZone::fixed(Offset::constant(-6));

    let got = (
        timestamp_in(UNIX_EPOCH + Duration::from_secs(1_795_374_468), &zone),
        timestamp_in(UNIX_EPOCH + Duration::from_secs(3600), &zone),
    );

    assert_eq!(
        got,
        (
            "2026-11-22 13:07:48".to_owned(),
            "1969-12-31 19:00:00".to_owned()
        )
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
fn verdict_status____verdicts____follow_tlc() {
    let verdicts = [
        Verdict::Pass,
        Verdict::AssumptionFalse(String::new()),
        Verdict::Deadlock,
        Verdict::InvariantViolated("I".to_owned()),
        Verdict::ActionPropertyViolated("P".to_owned()),
    ];

    let got: Vec<u8> = verdicts.iter().map(verdict_status).collect();

    assert_eq!(got, [0, 10, 11, 12, 13]);
}
