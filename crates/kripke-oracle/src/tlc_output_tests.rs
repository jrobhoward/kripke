#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::read;
use crate::outcome::Verdict;

/// The end of a passing exhaustive run (a run of 5.79 billion distinct states, 2026-11-22).
const PASS: &str = "\
TLC2 Version 2026.02.28.011556 (rev: b9e4b69)
Running breadth-first search Model-Checking with fp 16 and seed -2635014448847830059 with 12 workers on 16 cores
Progress(91) at 2026-11-21 19:43:51: 1,148,946,348 states generated (13,472,534 s/min), 672,851,326 distinct states found (7,296,684 ds/min), 33,807,101 states left on queue.
Checkpointing completed at (2026-11-22 09:47:24)
Model checking completed. No error has been found.
  Estimates of the probability that TLC did not check all reachable states
  because two distinct states had the same fingerprint:
  calculated (optimistic):  val = 1.3
  based on the actual fingerprints:  val = 1.0
9790461065 states generated, 5786226695 distinct states found, 0 states left on queue.
The depth of the complete state graph search is 392.
The average outdegree of the complete state graph is 1 (minimum is 0, the maximum 8 and the 95th percentile is 1).
Finished in 16h 02min at (2026-11-22 10:17:40)
";

/// An invariant violation (spike S20's LostNoUnsure, 2026-11-09), the
/// states' variables cut.
const VIOLATION: &str = "\
TLC2 Version 2026.02.28.011556 (rev: b9e4b69)
Finished computing initial states: 1 distinct state generated at 2026-11-09 16:24:45.
Error: Invariant RecordKnown is violated.
Error: The behavior up to this point is:
State 1: <Initial predicate>
/\\ writes = 0

State 2: <GoAloneUnanswered(A) line 399, col 5 to line 404, col 40 of module Pair>
/\\ writes = 0

190 states generated, 159 distinct states found, 126 states left on queue.
The depth of the complete state graph search is 6.
Finished in 00s at (2026-11-09 16:24:45)
";

#[test]
fn read____passing_run____gives_counts_depth_and_estimates() {
    let output = PASS;

    let got = read(output, Some(0));

    assert_eq!(got.verdict, Verdict::Pass);
    assert_eq!(got.generated, Some(9_790_461_065));
    assert_eq!(got.distinct, Some(5_786_226_695));
    assert_eq!(got.left_on_queue, Some(0));
    assert_eq!(got.depth, Some(392));
    assert_eq!(got.trace_length, None);
    assert_eq!(got.collision_optimistic, Some(1.3));
    assert_eq!(got.collision_actual, Some(1.0));
    assert_eq!(
        got.version.as_deref(),
        Some("TLC2 2026.02.28.011556 (rev: b9e4b69)")
    );
}

#[test]
fn read____progress_lines____do_not_count_as_final_statistics() {
    let output = PASS.replace(
        "9790461065 states generated, 5786226695 distinct states found, 0 states left on queue.\n",
        "",
    );

    let got = read(&output, Some(0));

    assert_eq!(got.distinct, None);
}

#[test]
fn read____invariant_violation____gives_name_and_trace_length() {
    let output = VIOLATION;

    let got = read(output, Some(12));

    assert_eq!(
        got.verdict,
        Verdict::InvariantViolated {
            name: "RecordKnown".to_owned()
        }
    );
    assert_eq!(got.trace_length, Some(2));
    assert_eq!(got.distinct, Some(159));
    assert_eq!(got.depth, Some(6));
}

#[test]
fn read____initial_state_violation____is_told_from_behavior_violation() {
    let output = "Error: Invariant TypeOK is violated by the initial state:\n/\\ x = 0\n";

    let got = read(output, Some(12));

    assert_eq!(
        got.verdict,
        Verdict::InvariantViolatedInitial {
            name: "TypeOK".to_owned()
        }
    );
}

#[test]
fn read____action_property_violation____gives_name() {
    let output = "Error: Action property NoLostWrite is violated.\nState 1: <Initial predicate>\nState 2: <Ship>\n";

    let got = read(output, Some(12));

    assert_eq!(
        got.verdict,
        Verdict::ActionPropertyViolated {
            name: "NoLostWrite".to_owned()
        }
    );
}

#[test]
fn read____action_property_named_by_its_place____gives_the_place() {
    let output = "Error: Action property line 28, col 17 to line 28, col 29 of module abstract is violated.\n";

    let got = read(output, Some(13));

    assert_eq!(
        got.verdict,
        Verdict::ActionPropertyViolated {
            name: "line 28, col 17 to line 28, col 29 of module abstract".to_owned()
        }
    );
}

#[test]
fn read____deadlock____gives_deadlock() {
    let output = "Error: Deadlock reached.\nError: The behavior up to this point is:\nState 1: <Initial predicate>\n";

    let got = read(output, Some(11));

    assert_eq!(got.verdict, Verdict::Deadlock);
}

#[test]
fn read____temporal_list____names_each_property() {
    let output =
        "Error: Temporal properties LinkEnds, DownArrives, and NoMonitorLeak were violated.\n";

    let got = read(output, Some(13));

    assert_eq!(
        got.verdict,
        Verdict::TemporalViolated {
            names: vec![
                "LinkEnds".to_owned(),
                "DownArrives".to_owned(),
                "NoMonitorLeak".to_owned()
            ]
        }
    );
}

#[test]
fn read____temporal_pair_and_single____name_properties() {
    let pair = "Error: Temporal properties P and Q were violated.\n";
    let single = "Error: Temporal property Available was violated.\n";

    let got = (read(pair, Some(13)).verdict, read(single, Some(13)).verdict);

    assert_eq!(
        got,
        (
            Verdict::TemporalViolated {
                names: vec!["P".to_owned(), "Q".to_owned()]
            },
            Verdict::TemporalViolated {
                names: vec!["Available".to_owned()]
            }
        )
    );
}

#[test]
fn read____lasso____counts_back_to_state_line() {
    let output = "Error: Temporal properties were violated.\nState 1: <Initial predicate>\nState 2: <A>\n3: Back to state 1\n";

    let got = read(output, Some(13));

    assert_eq!(got.verdict, Verdict::TemporalViolated { names: vec![] });
    assert_eq!(got.trace_length, Some(3));
}

#[test]
fn read____no_message____falls_back_to_exit_status() {
    let cases = [
        (Some(75), Verdict::EvaluationError),
        (Some(150), Verdict::ParseError),
        (Some(151), Verdict::ConfigError),
    ];

    for (exit_code, expected) in cases {
        let got = read("", exit_code);

        assert_eq!(got.verdict, expected);
    }
}

#[test]
fn read____unknown_exit_without_message____is_failed() {
    let output = "kripke: cannot check X.tla: model checking is not implemented yet\n";

    let got = read(output, Some(255));

    assert_eq!(
        got.verdict,
        Verdict::Failed {
            exit_code: Some(255)
        }
    );
}
