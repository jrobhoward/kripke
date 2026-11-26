#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;

use kripke_check::{StoreError, Verdict};

use super::{Ended, LOG_FILE, Log, recover_hint, summary};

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

fn write_all(log: &mut Log, text: &str) {
    for line in text.lines() {
        log.write(line);
    }
}

#[test]
fn log____new_run____makes_the_directory_and_replaces_an_old_log() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("states").join("24-11-25");
    write_all(&mut Log::open(&dir, false), "old run");

    let mut log = Log::open(&dir, false);
    write_all(&mut log, "kripke 0.1.0\nFinished");

    assert_eq!(log.written().unwrap(), dir.join(LOG_FILE));
    assert_eq!(
        fs::read_to_string(dir.join(LOG_FILE)).unwrap(),
        "kripke 0.1.0\nFinished\n"
    );
}

#[test]
fn log____recovered_run____goes_on_after_the_old_log() {
    let dir = tempfile::tempdir().unwrap();
    write_all(&mut Log::open(dir.path(), true), "before the kill");

    write_all(&mut Log::open(dir.path(), true), "after recovery");

    assert_eq!(
        fs::read_to_string(dir.path().join(LOG_FILE)).unwrap(),
        "before the kill\nafter recovery\n"
    );
}

#[test]
fn log____each_line____is_in_the_file_before_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let mut log = Log::open(dir.path(), false);

    log.write("Starting...");
    let midway = fs::read_to_string(dir.path().join(LOG_FILE)).unwrap();

    assert_eq!(midway, "Starting...\n");
}

#[test]
fn log____directory_that_cannot_be_made____keeps_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a-file");
    fs::write(&file, "").unwrap();
    let mut log = Log::open(&file.join("states"), false);

    log.write("lost");

    assert!(log.written().is_err());
}

#[test]
fn ended____each_verdict____passes_violates_stops_or_fails() {
    let name = || "P".to_owned();
    let verdicts = [
        (Verdict::Pass, Ended::Passed),
        (Verdict::AssumptionFalse(name()), Ended::Violated),
        (Verdict::InvariantViolatedInitial(name()), Ended::Violated),
        (Verdict::PropertyViolatedInitial(name()), Ended::Violated),
        (Verdict::InvariantViolated(name()), Ended::Violated),
        (Verdict::ActionPropertyViolated(name()), Ended::Violated),
        (Verdict::TemporalViolated(name()), Ended::Violated),
        (Verdict::Deadlock, Ended::Violated),
        (Verdict::Stopped, Ended::Stopped),
        (Verdict::Failed(StoreError::NoDirectory), Ended::Failed),
    ];

    let got: Vec<Ended> = verdicts.iter().map(|(v, _)| Ended::of(v)).collect();

    let expected: Vec<Ended> = verdicts.iter().map(|(_, e)| *e).collect();
    assert_eq!(got, expected);
}

#[test]
fn recover_hint____a_stopped_run_with_a_checkpoint____says_how_to_go_on() {
    let dir = tempfile::tempdir().unwrap();
    let before = recover_hint(&Verdict::Stopped, Some(dir.path()));
    fs::write(dir.path().join("checkpoint.json"), "{}").unwrap();

    let got = recover_hint(&Verdict::Stopped, Some(dir.path()));

    let shown = dir.path().display();
    assert_eq!(before, None);
    assert_eq!(
        got,
        Some(format!(
            "Its checkpoint is in {shown}: -recover {shown} goes on from it."
        ))
    );
    // Only a stop is gone on from, and only with a directory.
    assert_eq!(recover_hint(&Verdict::Pass, Some(dir.path())), None);
    assert_eq!(recover_hint(&Verdict::Stopped, None), None);
}
