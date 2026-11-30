#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{Comparison, Field, compare, compare_expected, exact_trace, with_traces};
use crate::examples::{Expected, ExpectedResult};
use crate::outcome::{Outcome, Verdict};
use crate::trace::Step;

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
fn compare____temporal_violation_named_by_one_only____is_the_same() {
    let temporal = |names: &[&str]| Verdict::TemporalViolated {
        names: names.iter().map(|n| (*n).to_owned()).collect(),
    };
    let unnamed = outcome(temporal(&[]), 4, 3, None, 9);
    let named = outcome(temporal(&["Live"]), 4, 3, None, 9);
    let other = outcome(temporal(&["Safe"]), 4, 3, None, 9);

    let got = (compare(&named, &unnamed, 1), compare(&named, &other, 1));

    assert!(matches!(got.0, Comparison::Same { .. }), "{:?}", got.0);
    assert!(matches!(got.1, Comparison::Different { .. }), "{:?}", got.1);
}

#[test]
fn compare____complete_search_with_many_workers____compares_distinct_depth_a_note() {
    let reference = outcome(Verdict::Pass, 2728, 18, None, 9000);
    let candidate = outcome(Verdict::Pass, 2727, 17, None, 9000);

    let got = compare(&reference, &candidate, 12);

    assert_eq!(fields(&got), (vec![Field::Distinct], vec![Field::Depth]));
}

#[test]
fn compare____complete_search_with_one_worker____compares_depth() {
    let reference = outcome(Verdict::Pass, 2728, 18, None, 9000);
    let candidate = outcome(Verdict::Pass, 2728, 17, None, 9000);

    let got = compare(&reference, &candidate, 1);

    assert_eq!(fields(&got).0, vec![Field::Depth]);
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

fn expected(result: ExpectedResult, distinct: Option<u64>) -> Expected {
    Expected {
        result,
        distinct,
        generated: distinct.map(|d| d * 3),
        depth: distinct.map(|_| 5),
        runtime: None,
    }
}

#[test]
fn compare_expected____same_kind_of_result_and_counts____is_the_same() {
    let tlc = expected(ExpectedResult::Pass, Some(10));
    let ours = outcome(Verdict::Pass, 10, 5, None, 31);

    let got = compare_expected(&tlc, &ours);

    let (strict, notes) = fields(&got);
    assert!(matches!(got, Comparison::Same { .. }));
    assert!(strict.is_empty());
    assert_eq!(notes, [Field::Generated]);
}

#[test]
fn compare_expected____safety_failure____matches_any_violated_invariant() {
    let tlc = expected(ExpectedResult::SafetyViolation, None);
    let ours = outcome(violated(), 7, 3, Some(3), 9);

    let got = compare_expected(&tlc, &ours);

    assert!(matches!(got, Comparison::Same { .. }));
}

#[test]
fn compare_expected____liveness_failure____matches_a_violated_action_property() {
    let tlc = expected(ExpectedResult::LivenessViolation, None);
    let action = Verdict::ActionPropertyViolated {
        name: "Refinement".to_owned(),
    };

    let got = compare_expected(&tlc, &outcome(action, 7, 3, Some(3), 9));

    assert!(matches!(got, Comparison::Same { .. }));
}

#[test]
fn compare_expected____other_kind_or_count____differs() {
    let tlc = expected(ExpectedResult::Pass, Some(10));

    let kind = compare_expected(&tlc, &outcome(Verdict::Deadlock, 10, 5, None, 30));
    let count = compare_expected(&tlc, &outcome(Verdict::Pass, 11, 5, None, 30));

    assert_eq!(fields(&kind).0, [Field::Verdict]);
    assert_eq!(fields(&count).0, [Field::Distinct]);
}

#[test]
fn compare_expected____candidate_timed_out____is_not_compared() {
    let tlc = expected(ExpectedResult::Pass, Some(10));

    let got = compare_expected(&tlc, &Outcome::bare(Verdict::Timeout { seconds: 60 }));

    assert!(matches!(got, Comparison::Incomparable(_)));
}

fn steps(values: &[&str]) -> Vec<Step> {
    values
        .iter()
        .enumerate()
        .map(|(i, v)| Step {
            number: i as u64 + 1,
            label: if i == 0 {
                "<Initial predicate>".to_owned()
            } else {
                "<Next line 1, col 1 to line 1, col 9 of module M>".to_owned()
            },
            state: (*v).to_owned(),
        })
        .collect()
}

#[test]
fn with_traces____same_states____leaves_the_comparison() {
    let same = Comparison::Same { notes: vec![] };

    let got = with_traces(
        same,
        &steps(&["x = 0", "x = 1"]),
        &steps(&["x = 0", "x = 1"]),
        true,
    );

    assert_eq!(fields(&got), (vec![], vec![]));
}

#[test]
fn with_traces____a_state_differs_where_exact____is_a_difference_naming_its_variable() {
    let same = Comparison::Same { notes: vec![] };
    let reference = steps(&["/\\ x = 0 /\\ y = 0", "/\\ x = 1 /\\ y = 0"]);
    let candidate = steps(&["/\\ x = 0 /\\ y = 0", "/\\ x = 1 /\\ y = 2"]);

    let got = with_traces(same, &reference, &candidate, true);

    let Comparison::Different { differences, .. } = got else {
        panic!("not different: {got:?}");
    };
    assert_eq!(differences[0].field, Field::Trace);
    assert_eq!(differences[0].reference, "state 2: y = 0");
    assert_eq!(differences[0].candidate, "state 2: y = 2");
}

#[test]
fn with_traces____a_state_differs_where_not_exact____is_a_note() {
    let same = Comparison::Same { notes: vec![] };

    let got = with_traces(
        same,
        &steps(&["x = 0", "x = 1"]),
        &steps(&["x = 0", "x = 2"]),
        false,
    );

    assert_eq!(fields(&got), (vec![], vec![Field::Trace]));
}

#[test]
fn exact_trace____safety_violation_at_one_worker____only() {
    let one = outcome(violated(), 3, 2, Some(2), 4);
    let pass = outcome(Verdict::Pass, 3, 2, None, 4);

    let got = (
        exact_trace(&one, 1),
        exact_trace(&one, 8),
        exact_trace(&pass, 1),
    );

    assert_eq!(got, (true, false, false));
}
