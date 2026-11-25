#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;

use kripke_check::Verdict;

use super::{LOG_FILE, summary, write_log};

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

#[test]
fn summary____invariant_violated____gives_the_verdict_trace_length_and_counts() {
    let result = lines(
        "Error: Invariant NoFailback is violated.
Error: The behavior up to this point is:
State 1: <Initial predicate>
/\\ x = 0

State 2: <Next line 1, col 1 to line 2, col 2 of module M>
/\\ x = 1

12 states generated, 7 distinct states found, 3 states left on queue.
The depth of the complete state graph search is 2.
Finished in 01s at (2026-11-25 01:54:32)",
    );

    let got = summary(
        &result,
        &Verdict::InvariantViolated("NoFailback".to_owned()),
        2,
    );

    assert_eq!(
        got,
        lines(
            "Error: Invariant NoFailback is violated.
The counterexample has 2 states.
12 states generated, 7 distinct states found, 3 states left on queue.
The depth of the complete state graph search is 2.
Finished in 01s at (2026-11-25 01:54:32)"
        )
    );
}

#[test]
fn summary____pass____leaves_out_the_collision_estimate() {
    let result = lines(
        "Model checking completed. No error has been found.
  Estimates of the probability that kripke did not check all reachable states
  because two distinct states had the same fingerprint (128-bit):
  calculated (optimistic):  val = 1.1E-9
5 states generated, 4 distinct states found, 0 states left on queue.
The depth of the complete state graph search is 4.
Finished in 00s at (2026-11-25 01:54:32)",
    );

    let got = summary(&result, &Verdict::Pass, 0);

    assert_eq!(got.len(), 4);
    assert_eq!(got[0], "Model checking completed. No error has been found.");
    assert!(got[1].starts_with("5 states generated"));
}

#[test]
fn summary____assumption_false____gives_the_verdict_and_the_time() {
    let result = lines(
        "Error: Assumption line 3, col 8 of module M is false.
Finished in 00s at (2026-11-25 01:54:32)",
    );

    let got = summary(&result, &Verdict::AssumptionFalse("x".to_owned()), 0);

    assert_eq!(got, result);
}

#[test]
fn write_log____new_run____makes_the_directory_and_replaces_an_old_log() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("states").join("24-11-25");
    write_log(&dir, &lines("old run"), false).unwrap();

    let path = write_log(&dir, &lines("kripke 0.1.0\nFinished"), false).unwrap();

    assert_eq!(path, dir.join(LOG_FILE));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "kripke 0.1.0\nFinished\n"
    );
}

#[test]
fn write_log____recovered_run____goes_on_after_the_old_log() {
    let dir = tempfile::tempdir().unwrap();
    write_log(dir.path(), &lines("before the kill"), true).unwrap();

    let path = write_log(dir.path(), &lines("after recovery"), true).unwrap();

    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "before the kill\nafter recovery\n"
    );
}
