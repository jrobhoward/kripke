#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::time::Duration;

use proptest::prelude::*;

use super::{Estimate, estimate, fit};
use crate::tui::history::Span;

/// One span a level, from `first`, each finding `a·r^level` states.
fn geometric(first: u64, count: u64, a: f64, r: f64) -> Vec<Span> {
    (first..first + count)
        .map(|level| Span {
            from: level,
            to: level + 1,
            found: (a * r.powf(level as f64)).round() as u64,
            took: Duration::from_secs(1),
            queue: 0,
        })
        .collect()
}

#[test]
fn fit____geometric_levels____recovers_the_ratio() {
    let spans = geometric(1, 10, 1_000_000.0, 0.8);

    let (_, ln_r) = fit(&spans).unwrap();

    assert!((ln_r.exp() - 0.8).abs() < 1e-4);
}

#[test]
fn fit____span_over_several_levels____stands_at_its_middle() {
    // Levels 1 to 4 found 100, 200, 400, 800; the first three in one span.
    let spans = [
        Span {
            from: 1,
            to: 4,
            found: 700,
            took: Duration::from_secs(1),
            queue: 0,
        },
        Span {
            from: 4,
            to: 5,
            found: 800,
            took: Duration::from_secs(1),
            queue: 0,
        },
    ];

    let (_, ln_r) = fit(&spans).unwrap();

    // The span's average, 233, stands at level 2 (true value 200), so the
    // fit is near the true ratio of 2, not on it.
    assert!((ln_r.exp() - 2.0).abs() < 0.2);
}

#[test]
fn fit____two_levels____is_none() {
    let spans = geometric(1, 2, 100.0, 2.0);

    let got = fit(&spans);

    assert_eq!(got, None);
}

#[test]
fn fit____a_level_found_nothing____is_none() {
    let mut spans = geometric(1, 6, 100.0, 0.5);
    spans[5].found = 0;

    let got = fit(&spans);

    assert_eq!(got, None);
}

#[test]
fn fit____long_run____uses_the_latest_levels_only() {
    // Growing for 20 levels, then shrinking for 8.
    let mut spans = geometric(1, 20, 10.0, 2.0);
    let peak = spans[19].found as f64;
    spans.extend(geometric(0, 8, peak, 0.5).into_iter().map(|s| Span {
        from: s.from + 21,
        to: s.to + 21,
        ..s
    }));

    let (_, ln_r) = fit(&spans).unwrap();

    assert!((ln_r.exp() - 0.5).abs() < 1e-3);
}

#[test]
fn estimate____growing_levels____gives_no_time() {
    let spans = geometric(1, 10, 10_000.0, 1.5);

    let got = estimate(&spans, 11, 0, 1_000, 1_000.0);

    assert!(matches!(got, Estimate::Growing { ratio } if (ratio - 1.5).abs() < 1e-3));
}

#[test]
fn estimate____halving_levels____counts_the_rest_of_the_series() {
    // Level L finds 2^(20-L): level 11 will find 512, 12 256, ... 1024 in
    // all from level 11 on, 300 of them already found.
    let spans = geometric(1, 10, 1_048_576.0, 0.5);

    let got = estimate(&spans, 11, 300, 276, 100.0);

    let Estimate::Shrinking {
        ratio,
        to_find,
        left,
    } = got
    else {
        panic!("expected shrinking, got {got:?}");
    };
    assert!((ratio - 0.5).abs() < 1e-6);
    assert_eq!(to_find, 724);
    // 724 to find and 276 queued, at 100 a minute: 10 minutes.
    assert!((left.as_secs_f64() - 600.0).abs() < 1.0);
}

#[test]
fn estimate____more_found_than_the_fit_expects____leaves_the_queue() {
    let spans = geometric(1, 10, 1_048_576.0, 0.5);

    let got = estimate(&spans, 11, 5_000, 60, 60.0);

    assert!(matches!(
        got,
        Estimate::Shrinking { to_find: 0, left, .. } if left == Duration::from_secs(60)
    ));
}

#[test]
fn estimate____no_pace_yet____is_unknown() {
    let spans = geometric(1, 10, 1_048_576.0, 0.5);

    let got = estimate(&spans, 11, 0, 100, 0.0);

    assert_eq!(got, Estimate::Unknown);
}

proptest! {
    #[test]
    fn fit____exact_geometric_levels____finds_their_ratio(
        r in 0.3f64..3.0,
        first in 1u64..200,
    ) {
        let a = 1e9 / r.powf((first + 4) as f64);
        let spans = geometric(first, 8, a, r);
        prop_assume!(spans.iter().all(|s| s.found >= 1_000));

        let (_, ln_r) = fit(&spans).unwrap();

        prop_assert!((ln_r.exp() - r).abs() / r < 1e-3);
    }
}
