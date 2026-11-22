#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{Comparison, Field, compare};
use crate::outcome::{Outcome, Verdict};

fn outcome(
    verdict: Verdict,
    distinct: u64,
    depth: u64,
    trace: Option<u64>,
    generated: u64,
) -> Outcome {
    Outcome {
        distinct: Some(distinct),
        depth: Some(depth),
        trace_length: trace,
        generated: Some(generated),
        ..Outcome::bare(verdict)
    }
}

fn violated() -> Verdict {
    Verdict::InvariantViolated {
        name: "Inv".to_owned(),
    }
}

fn fields(comparison: &Comparison) -> (Vec<Field>, Vec<Field>) {
    match comparison {
        Comparison::Same { notes } => (vec![], notes.iter().map(|d| d.field).collect()),
        Comparison::Different { differences, notes } => (
            differences.iter().map(|d| d.field).collect(),
            notes.iter().map(|d| d.field).collect(),
        ),
        Comparison::Incomparable(why) => panic!("incomparable: {why}"),
    }
}

#[test]
fn compare____equal_outcomes____are_the_same() {
    let reference = outcome(Verdict::Pass, 2728, 18, None, 9000);

    let got = compare(&reference, &reference.clone(), 1);

    assert_eq!(got, Comparison::Same { notes: vec![] });
}

#[test]
fn compare____generated_differs____is_only_a_note() {
    let reference = outcome(Verdict::Pass, 2728, 18, None, 9000);
    let candidate = outcome(Verdict::Pass, 2728, 18, None, 8000);

    let got = compare(&reference, &candidate, 1);

    assert_eq!(fields(&got), (vec![], vec![Field::Generated]));
}

#[test]
fn compare____verdict_differs____is_different() {
    let reference = outcome(violated(), 159, 6, Some(2), 190);
    let candidate = outcome(Verdict::Pass, 159, 6, None, 190);

    let got = compare(&reference, &candidate, 4);

    assert_eq!(fields(&got).0, vec![Field::Verdict]);
}

#[test]
fn compare____violated_name_differs____is_different() {
    let reference = outcome(violated(), 159, 6, Some(2), 190);
    let candidate = outcome(
        Verdict::InvariantViolated {
            name: "Other".to_owned(),
        },
        159,
        6,
        Some(2),
        190,
    );

    let got = compare(&reference, &candidate, 1);

    assert_eq!(fields(&got).0, vec![Field::Verdict]);
}

#[test]
fn compare____complete_search_with_many_workers____compares_distinct_and_depth() {
    let reference = outcome(Verdict::Pass, 2728, 18, None, 9000);
    let candidate = outcome(Verdict::Pass, 2727, 17, None, 9000);

    let got = compare(&reference, &candidate, 12);

    assert_eq!(fields(&got).0, vec![Field::Distinct, Field::Depth]);
}

#[test]
fn compare____violation_with_many_workers____counts_depth_and_trace_are_notes() {
    let reference = outcome(violated(), 159, 6, Some(2), 190);
    let candidate = outcome(violated(), 170, 7, Some(3), 200);

    let got = compare(&reference, &candidate, 12);

    assert_eq!(
        fields(&got),
        (
            vec![],
            vec![
                Field::Distinct,
                Field::Depth,
                Field::TraceLength,
                Field::Generated
            ]
        )
    );
}

#[test]
fn compare____violation_with_one_worker____trace_length_counts() {
    let reference = outcome(violated(), 159, 6, Some(2), 190);
    let candidate = outcome(violated(), 159, 6, Some(3), 190);

    let got = compare(&reference, &candidate, 1);

    assert_eq!(fields(&got).0, vec![Field::TraceLength]);
}

#[test]
fn compare____timeout_on_either_side____is_incomparable() {
    let finished = outcome(Verdict::Pass, 2728, 18, None, 9000);
    let timed_out = Outcome::bare(Verdict::Timeout { seconds: 600 });

    let got = (
        compare(&finished, &timed_out, 1),
        compare(&timed_out, &finished, 1),
    );

    assert!(matches!(got.0, Comparison::Incomparable(ref why) if why.contains("candidate")));
    assert!(matches!(got.1, Comparison::Incomparable(ref why) if why.contains("reference")));
}
