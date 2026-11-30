#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Ran, Settings};
use crate::cache::Cache;
use crate::error::OracleError;
use crate::manifest::Model;
use crate::oracle::Oracle;
use crate::outcome::Verdict;

/// `run`, retried while the fake checker is busy: a test writing its
/// script while another test's thread forks leaves the new child holding
/// the script open for writing until it execs, and running the script then
/// fails with "Text file busy" (ETXTBSY), a race of the tests, not of the
/// harness.
fn run(
    oracle: &Oracle,
    corpus: &str,
    model: &Model,
    settings: Settings,
    cache: &Cache,
    rerun: bool,
) -> Result<Ran, OracleError> {
    for _ in 0..50 {
        match super::run(oracle, corpus, model, settings, cache, rerun) {
            Err(OracleError::Spawn { source, .. })
                if source.kind() == std::io::ErrorKind::ExecutableFileBusy =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            other => return other,
        }
    }
    super::run(oracle, corpus, model, settings, cache, rerun)
}

/// A stand-in checker: a shell script that prints `body` (TLC-style
/// output) and exits with `status`, or with `sleep` above zero becomes a
/// `sleep` of that many seconds (by `exec`, so killing it leaves nothing
/// behind).
fn fake_checker(dir: &Path, body: &str, status: i32, sleep: u32) -> PathBuf {
    let path = dir.join("fake-checker");
    let script = if sleep > 0 {
        format!("#!/bin/sh\nexec sleep {sleep}\n")
    } else {
        format!("#!/bin/sh\ncat <<'EOF'\n{body}\nEOF\nexit {status}\n")
    };
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn model(dir: &Path) -> Model {
    fs::write(dir.join("Spec.tla"), "---- MODULE Spec ----\n====\n").unwrap();
    fs::write(dir.join("M.cfg"), "INIT Init\n").unwrap();
    Model {
        id: "M".to_owned(),
        spec: dir.join("Spec.tla"),
        config: dir.join("M.cfg"),
        options: vec!["-deadlock".to_owned()],
        tlc_properties: Vec::new(),
        expected: None,
        workdir: None,
    }
}

fn settings(timeout: Duration) -> Settings {
    Settings {
        workers: 1,
        timeout,
        nice: None,
    }
}

const PASS: &str = "Model checking completed. No error has been found.\n\
                    12 states generated, 7 distinct states found, 0 states left on queue.\n\
                    The depth of the complete state graph search is 4.";

#[test]
fn run____passing_checker____records_outcome_and_log() {
    let dir = tempfile::tempdir().unwrap();
    let oracle = Oracle::Kripke {
        binary: fake_checker(dir.path(), PASS, 0, 0),
    };
    let cache = Cache::new(dir.path().join("cache"));

    let got = run(
        &oracle,
        "toy",
        &model(dir.path()),
        settings(Duration::from_secs(30)),
        &cache,
        false,
    )
    .unwrap();

    assert!(!got.cached);
    assert_eq!(got.record.outcome.verdict, Verdict::Pass);
    assert_eq!(got.record.outcome.distinct, Some(7));
    assert_eq!(got.record.exit_code, Some(0));
    assert!(got.leftover.is_none());
    let log = cache.log_path("toy", "M", "kripke", &got.record.key);
    assert!(
        fs::read_to_string(log)
            .unwrap()
            .contains("7 distinct states found")
    );
}

#[test]
fn run____second_time____reuses_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let oracle = Oracle::Kripke {
        binary: fake_checker(dir.path(), PASS, 0, 0),
    };
    let cache = Cache::new(dir.path().join("cache"));
    let model = model(dir.path());
    let first = run(
        &oracle,
        "toy",
        &model,
        settings(Duration::from_secs(30)),
        &cache,
        false,
    )
    .unwrap();

    let second = run(
        &oracle,
        "toy",
        &model,
        settings(Duration::from_secs(30)),
        &cache,
        false,
    )
    .unwrap();

    assert!(second.cached);
    assert_eq!(second.record, first.record);
}

#[test]
fn run____rerun_requested____runs_again() {
    let dir = tempfile::tempdir().unwrap();
    let oracle = Oracle::Kripke {
        binary: fake_checker(dir.path(), PASS, 0, 0),
    };
    let cache = Cache::new(dir.path().join("cache"));
    let model = model(dir.path());
    run(
        &oracle,
        "toy",
        &model,
        settings(Duration::from_secs(30)),
        &cache,
        false,
    )
    .unwrap();

    let again = run(
        &oracle,
        "toy",
        &model,
        settings(Duration::from_secs(30)),
        &cache,
        true,
    )
    .unwrap();

    assert!(!again.cached);
}

#[test]
fn run____slow_checker____is_killed_and_recorded_as_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let oracle = Oracle::Kripke {
        binary: fake_checker(dir.path(), PASS, 0, 30),
    };
    let cache = Cache::new(dir.path().join("cache"));

    let got = run(
        &oracle,
        "toy",
        &model(dir.path()),
        settings(Duration::from_millis(300)),
        &cache,
        false,
    )
    .unwrap();

    assert_eq!(got.record.outcome.verdict, Verdict::Timeout { seconds: 0 });
    assert_eq!(got.record.exit_code, None);
    assert!(got.record.seconds < 10.0);
}

#[test]
fn run____missing_program____is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let oracle = Oracle::Kripke {
        binary: dir.path().join("no-such-checker"),
    };
    let cache = Cache::new(dir.path().join("cache"));

    let got = run(
        &oracle,
        "toy",
        &model(dir.path()),
        settings(Duration::from_secs(5)),
        &cache,
        false,
    );

    assert!(got.is_err());
}

#[test]
fn run____program_that_cannot_start____leaves_no_scratch_directory() {
    let dir = tempfile::tempdir().unwrap();
    // A file that hashes (so identity succeeds) but cannot be executed.
    let binary = dir.path().join("not-executable");
    fs::write(&binary, "not a program").unwrap();
    let oracle = Oracle::Kripke { binary };
    let cache = Cache::new(dir.path().join("cache"));

    let got = run(
        &oracle,
        "toy",
        &model(dir.path()),
        settings(Duration::from_secs(5)),
        &cache,
        false,
    );

    assert!(got.is_err());
    let left: Vec<_> = fs::read_dir(cache.scratch()).unwrap().collect();
    assert!(left.is_empty(), "left behind: {left:?}");
}
