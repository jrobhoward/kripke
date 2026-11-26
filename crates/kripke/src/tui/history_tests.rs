#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::time::Duration;

use kripke_check::Progress;
use proptest::prelude::*;

use super::{History, Sample, Span};

fn sample(secs: u64, level: u64, distinct: u64, left: u64) -> Sample {
    Sample {
        at: Duration::from_secs(secs),
        progress: Progress {
            level,
            generated: distinct * 2,
            distinct,
            left,
        },
    }
}

fn history(samples: &[Sample]) -> History {
    let mut h = History::new(Duration::from_secs(60));
    for s in samples {
        h.push(*s);
    }
    h
}

#[test]
fn spans____one_report_a_level____give_each_levels_states() {
    let samples = [
        sample(0, 1, 10, 10),
        sample(5, 2, 40, 30),
        sample(9, 3, 100, 60),
    ];

    let got = history(&samples).spans();

    assert_eq!(
        got,
        [
            Span {
                from: 1,
                to: 2,
                found: 30,
                took: Duration::from_secs(5),
                queue: 10,
            },
            Span {
                from: 2,
                to: 3,
                found: 60,
                took: Duration::from_secs(4),
                queue: 30,
            },
        ]
    );
}

#[test]
fn spans____several_reports_in_a_level____start_it_at_the_first() {
    let samples = [
        sample(0, 1, 10, 10),
        sample(1, 1, 20, 15),
        sample(2, 1, 30, 18),
        sample(3, 2, 35, 20),
    ];

    let got = history(&samples).spans();

    assert_eq!(
        got,
        [Span {
            from: 1,
            to: 2,
            found: 25,
            took: Duration::from_secs(3),
            queue: 10,
        }]
    );
}

#[test]
fn spans____levels_skipped_between_reports____are_one_span() {
    let samples = [sample(0, 1, 10, 10), sample(1, 4, 70, 40)];

    let got = history(&samples).spans();

    assert_eq!(got.len(), 1);
    assert_eq!(got[0].levels(), 3);
    assert!((got[0].per_level() - 20.0).abs() < 1e-9);
}

#[test]
fn push____report_from_the_past____is_ignored() {
    let mut h = history(&[sample(10, 2, 50, 20)]);

    h.push(sample(5, 3, 60, 20));

    assert_eq!(h.latest(), Some(sample(10, 2, 50, 20)));
    assert!(h.spans().is_empty());
}

#[test]
fn current____midway_through_a_level____counts_since_its_start() {
    let h = history(&[
        sample(0, 1, 10, 10),
        sample(4, 2, 30, 20),
        sample(7, 2, 45, 22),
    ]);

    let got = h.current();

    assert_eq!(got, Some((2, 15, Duration::from_secs(3))));
}

#[test]
fn pace____reports_a_minute_apart____gives_states_a_minute() {
    let h = history(&[sample(0, 1, 100, 100), sample(60, 3, 700, 300)]);

    let got = h.pace().unwrap();

    assert!((got.distinct - 600.0).abs() < 1e-9);
    assert!((got.generated - 1200.0).abs() < 1e-9);
    assert!((got.expanded - 400.0).abs() < 1e-9);
}

#[test]
fn pace____long_run____covers_the_last_window_only() {
    let h = history(&[
        sample(0, 1, 0, 0),
        sample(100, 2, 10_000, 0),
        sample(130, 3, 10_300, 0),
        sample(160, 4, 10_600, 0),
        sample(190, 5, 10_900, 0),
    ]);

    let got = h.pace().unwrap();

    // The window of 60 s starts at 130.
    assert!((got.distinct - 600.0).abs() < 1e-9);
}

#[test]
fn pace____one_report____is_none() {
    let h = history(&[sample(0, 1, 10, 10)]);

    let got = h.pace();

    assert_eq!(got, None);
}

proptest! {
    #[test]
    fn spans____any_reports____add_up_to_the_states_found(
        steps in prop::collection::vec((0u64..3, 0u64..1_000, 0u64..5), 1..60),
    ) {
        let (mut at, mut level, mut distinct) = (0, 1, 1);
        let mut samples = Vec::new();
        for (up, found, secs) in steps {
            at += secs;
            level += up;
            distinct += found;
            samples.push(sample(at, level, distinct, 0));
        }
        let h = history(&samples);
        let first = samples[0];

        let spans = h.spans();
        let (_, current, _) = h.current().unwrap();

        let total: u64 = spans.iter().map(|s| s.found).sum::<u64>() + current;
        prop_assert_eq!(total, distinct - first.progress.distinct);
        prop_assert!(spans.windows(2).all(|w| w[0].to == w[1].from));
    }
}

/// Level `level` done at `ms` milliseconds, `distinct` states so far and
/// `next` queued for the next level.
fn done(h: &mut History, ms: u64, level: u64, distinct: u64, next: u64) {
    h.level_done(
        Duration::from_millis(ms),
        Progress {
            level,
            generated: distinct * 2,
            distinct,
            left: next,
        },
    );
}

#[test]
fn spans____levels_reported_done____are_each_level_exactly() {
    let mut h = History::new(Duration::from_secs(60));
    h.start(Duration::ZERO, 1);
    done(&mut h, 2000, 1, 3, 2);
    done(&mut h, 5000, 2, 7, 4);
    // A progress report inside level 3 makes no level of its own.
    h.push(sample(6, 3, 9, 3));

    let got = h.spans();

    let want = [
        Span {
            from: 1,
            to: 2,
            found: 2,
            took: Duration::from_secs(2),
            queue: 1,
        },
        Span {
            from: 2,
            to: 3,
            found: 4,
            took: Duration::from_secs(3),
            queue: 2,
        },
    ];
    assert_eq!(got, want);
    assert_eq!(h.current(), Some((3, 2, Duration::from_secs(1))));
}

#[test]
fn grouped____quick_levels____share_a_row_with_exact_bounds() {
    let mut h = History::new(Duration::from_secs(60));
    h.start(Duration::ZERO, 1);
    // Levels 1 to 4 take 300 ms each, level 5 takes 2 s.
    let mut distinct = 1;
    for level in 1..=4 {
        distinct += level;
        done(&mut h, 300 * level, level, distinct, level + 1);
    }
    done(&mut h, 3200, 5, distinct + 9, 9);

    let got = h.grouped(Duration::from_secs(1));

    // Newest first: level 5 alone; then 2 to 4 together (900 ms is short of
    // a second, so level 1 joins them); the queue at the oldest's start.
    let rows: Vec<(u64, u64, u64, u64)> = got
        .iter()
        .map(|s| (s.from, s.to, s.found, s.queue))
        .collect();
    assert_eq!(rows, [(5, 6, 9, 5), (1, 5, 10, 1)]);
    assert_eq!(got[1].took, Duration::from_millis(1200));
}
