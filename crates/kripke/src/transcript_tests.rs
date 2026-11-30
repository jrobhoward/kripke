#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::time::{Duration, Instant, SystemTime};

use kripke_check::{Event, Progress};

use super::Transcript;

fn progress(level: u64, distinct: u64) -> Event {
    Event::Progress(Progress {
        level,
        generated: distinct * 2,
        distinct,
        left: 10,
    })
}

#[test]
fn line____every_report_wanted____prints_each_progress_line() {
    let t0 = Instant::now();
    let mut t = Transcript::new("states/x".to_owned(), Duration::ZERO, t0);

    let first = t.line(
        &progress(2, 100),
        t0 + Duration::from_secs(1),
        SystemTime::now(),
    );
    let second = t.line(
        &progress(3, 200),
        t0 + Duration::from_secs(2),
        SystemTime::now(),
    );

    assert!(first.unwrap().starts_with("Progress(2) at "));
    assert!(second.unwrap().starts_with("Progress(3) at "));
}

#[test]
fn line____reports_closer_than_a_minute____prints_one_a_minute_with_its_rate() {
    let t0 = Instant::now();
    let mut t = Transcript::new(String::new(), Duration::from_secs(60), t0);
    let mut lines = Vec::new();

    for s in 1..=120 {
        let at = t0 + Duration::from_secs(s);
        lines.extend(t.line(&progress(s, s * 1000), at, SystemTime::now()));
    }

    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("Progress(60) at "));
    // 60,000 distinct states found in the minute since the line before.
    assert!(lines[1].contains("120,000 distinct states found (60,000 ds/min)"));
}

#[test]
fn line____checkpoint_started____names_the_run() {
    let mut t = Transcript::new("states/24-11-24".to_owned(), Duration::ZERO, Instant::now());

    let got = t.line(&Event::CheckpointStarted, Instant::now(), SystemTime::now());

    assert_eq!(got.as_deref(), Some("Checkpointing of run states/24-11-24"));
}

#[test]
fn line____recovered____counts_and_restarts_the_rate() {
    let t0 = Instant::now();
    let mut t = Transcript::new(String::new(), Duration::from_secs(60), t0);
    let recovered_at = t0 + Duration::from_secs(50);

    let got = t.line(
        &Event::Recovered {
            distinct: 7,
            left: 3,
        },
        recovered_at,
        SystemTime::now(),
    );
    let early = t.line(
        &progress(4, 9),
        recovered_at + Duration::from_secs(30),
        SystemTime::now(),
    );

    assert_eq!(
        got.as_deref(),
        Some("Recovery completed. 7 states examined. 3 states on queue.")
    );
    assert_eq!(early, None);
}

#[test]
fn line____warnings____are_printed_as_tlc_prints_them() {
    let mut t = Transcript::new(String::new(), Duration::ZERO, Instant::now());

    let got = t.line(
        &Event::Warning("fairness ignored".to_owned()),
        Instant::now(),
        SystemTime::now(),
    );

    let second = t.line(
        &Event::Warning("again".to_owned()),
        Instant::now(),
        SystemTime::now(),
    );
    let mut off = Transcript::new(String::new(), Duration::ZERO, Instant::now()).warnings_off(true);
    let none = off.line(
        &Event::Warning("fairness ignored".to_owned()),
        Instant::now(),
        SystemTime::now(),
    );

    // TLC's hint after its first warning only, and none at all with
    // -nowarning.
    assert_eq!(
        got.as_deref(),
        Some("Warning: fairness ignored\n(Use the -nowarning option to disable this warning.)")
    );
    assert_eq!(second.as_deref(), Some("Warning: again"));
    assert_eq!(none, None);
}

#[test]
fn line____checking_liveness____prints_tlc_last_progress_and_check_lines() {
    let t0 = Instant::now();
    let mut t = Transcript::new("states/x".to_owned(), Duration::from_secs(60), t0);

    let got = t
        .line(
            &Event::CheckingLiveness {
                depth: 3,
                generated: 15,
                distinct: 6,
                branches: 1,
            },
            t0,
            SystemTime::now(),
        )
        .unwrap();

    // TLC 2026.02.28, line for line but the times.
    let lines: Vec<&str> = got.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("Progress(3) at "));
    assert!(
        lines[0]
            .ends_with(": 15 states generated, 6 distinct states found, 0 states left on queue.")
    );
    assert!(lines[1].starts_with(
        "Checking temporal properties for the complete state space with 6 total distinct states at ("
    ));
}

#[test]
fn line____checking_liveness_of_many_states____groups_the_progress_counts() {
    let t0 = Instant::now();
    let mut t = Transcript::new("states/x".to_owned(), Duration::from_secs(60), t0);

    let got = t
        .line(
            &Event::CheckingLiveness {
                depth: 11,
                generated: 89_224,
                distinct: 6_048,
                branches: 1,
            },
            t0,
            SystemTime::now(),
        )
        .unwrap();

    // TLC 2026.02.28: the progress line's counts grouped, the next's not.
    let lines: Vec<&str> = got.lines().collect();
    assert!(lines[0].ends_with(
        ": 89,224 states generated, 6,048 distinct states found, 0 states left on queue."
    ));
    assert!(lines[1].contains("with 6048 total distinct states"));
}
