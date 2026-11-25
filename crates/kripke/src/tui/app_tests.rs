#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::time::Duration;

use kripke_check::{Event, Progress};

use super::{App, Ending, Phase, STOP_CONFIRM};
use crate::run::Ended;
use crate::tui::estimate::Estimate;
use crate::tui::style::Palette;

fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

fn progress(level: u64, distinct: u64, left: u64) -> Event {
    Event::Progress(Progress {
        level,
        generated: distinct,
        distinct,
        left,
    })
}

fn app() -> App {
    App::new(
        "Spec.tla, Spec.cfg, 1 worker".to_owned(),
        "states/x".to_owned(),
        Palette::new(true),
    )
}

#[test]
fn on_event____checkpoint_started_then_written____returns_to_searching() {
    let mut a = app();
    a.on_event(
        &Event::InitialStates {
            generated: 1,
            distinct: 1,
        },
        secs(0),
    );

    a.on_event(&Event::CheckpointStarted, secs(1));
    let during = a.phase;
    a.on_event(&Event::CheckpointWritten, secs(2));

    assert_eq!(during, Phase::Checkpointing);
    assert_eq!(a.phase, Phase::Searching);
}

#[test]
fn on_message____more_than_kept____drops_the_oldest() {
    let mut a = app();

    for i in 0..150 {
        a.on_message(format!("line {i}"));
    }

    assert_eq!(a.messages.len(), 100);
    assert_eq!(a.messages.front().map(String::as_str), Some("line 50"));
}

#[test]
fn on_stop_key____twice_in_time____stops() {
    let mut a = app();

    let first = a.on_stop_key(secs(10));
    let second = a.on_stop_key(secs(11));

    assert!(!first);
    assert!(second);
    assert!(a.stopping);
}

#[test]
fn on_stop_key____second_too_late____asks_again() {
    let mut a = app();

    a.on_stop_key(secs(10));
    let late = a.on_stop_key(secs(10) + STOP_CONFIRM + secs(1));

    assert!(!late);
    assert!(a.stop_pending.is_some());
}

#[test]
fn tick____after_the_confirmation_time____forgets_the_stop_key() {
    let mut a = app();
    a.on_stop_key(secs(10));

    a.tick(secs(10) + STOP_CONFIRM + secs(1));

    assert_eq!(a.stop_pending, None);
}

#[test]
fn estimate____halving_levels____is_shrinking() {
    let mut a = app();
    let mut distinct = 0;
    for level in 1..=12u64 {
        distinct += 1u64 << (24 - level);
        a.on_event(
            &progress(level, distinct, 1u64 << (24 - level)),
            secs(level * 10),
        );
    }

    let got = a.estimate();

    assert!(matches!(got, Estimate::Shrinking { ratio, .. } if (ratio - 0.5).abs() < 0.01));
}

#[test]
fn estimate____no_reports____is_unknown() {
    let a = app();

    let got = a.estimate();

    assert_eq!(got, Estimate::Unknown);
}

#[test]
fn finish____while_a_stop_key_waits____shows_the_result_and_forgets_the_key() {
    let mut a = app();
    a.on_stop_key(secs(10));
    let ending = Ending {
        summary: vec!["Model checking completed. No error has been found.".to_owned()],
        log: "Full output: states/x/kripke.out".to_owned(),
        ended: Ended::Passed,
    };

    a.finish(ending.clone(), None, secs(11));
    let after = a.on_stop_key(secs(11));

    assert_eq!(a.phase, Phase::Finished);
    assert_eq!(a.ending, Some(ending));
    assert!(!after);
    assert_eq!(a.stop_pending, None);
}

#[test]
fn finish____with_the_outcomes_counts____shows_them_at_the_last_reports_level() {
    let mut a = app();
    a.on_event(&progress(38, 1_000, 300), secs(1));
    a.on_event(&progress(39, 1_700, 280), secs(2));
    let ending = Ending {
        summary: Vec::new(),
        log: String::new(),
        ended: Ended::Violated,
    };

    a.finish(
        ending,
        Some(Progress {
            level: 40,
            generated: 2_700,
            distinct: 1_849,
            left: 281,
        }),
        secs(3),
    );

    let latest = a.history.latest().unwrap();
    assert_eq!(latest.progress.level, 39);
    assert_eq!(latest.progress.distinct, 1_849);
    assert_eq!(a.history.current(), Some((39, 149, secs(1))));
}

#[test]
fn on_signal____while_searching____stops_and_says_why() {
    let mut a = app();
    a.on_stop_key(secs(10));

    a.on_signal();

    assert!(a.stopping);
    assert_eq!(a.stop_pending, None);
    assert_eq!(
        a.messages.back().map(String::as_str),
        Some("Stopping: a signal asked the search to stop.")
    );
}

#[test]
fn on_event____checking_liveness____shows_its_phase() {
    let mut a = app();
    a.on_event(
        &Event::InitialStates {
            generated: 1,
            distinct: 1,
        },
        secs(0),
    );

    a.on_event(
        &Event::CheckingLiveness {
            depth: 3,
            generated: 15,
            distinct: 6,
        },
        secs(1),
    );

    assert_eq!(a.phase, Phase::CheckingLiveness);
}
