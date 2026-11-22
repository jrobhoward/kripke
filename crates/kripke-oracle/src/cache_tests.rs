#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{Cache, RECORD_FORMAT, Record, key, reusable};
use crate::outcome::{Outcome, Verdict};

fn record(verdict: Verdict) -> Record {
    Record {
        format: RECORD_FORMAT,
        corpus: "bulkhead".to_owned(),
        model: "L1_Safe".to_owned(),
        oracle: "tlc".to_owned(),
        oracle_identity: "abc".to_owned(),
        options: vec![],
        workers: 1,
        input_hash: "def".to_owned(),
        key: "k1".to_owned(),
        started_unix: 1_795_000_000,
        seconds: 1.5,
        timeout_seconds: 600,
        exit_code: Some(0),
        cpus: 16,
        command: "java -jar tla2tools.jar".to_owned(),
        outcome: Outcome {
            distinct: Some(2728),
            ..Outcome::bare(verdict)
        },
    }
}

#[test]
fn key____each_input____changes_the_key() {
    let base = key("tlc", "id", &[], 1, "in");

    let changed = [
        key("kripke", "id", &[], 1, "in"),
        key("tlc", "id2", &[], 1, "in"),
        key("tlc", "id", &["-deadlock".to_owned()], 1, "in"),
        key("tlc", "id", &[], 2, "in"),
        key("tlc", "id", &[], 1, "in2"),
    ];

    for other in changed {
        assert_ne!(other, base);
    }
    assert_eq!(base, key("tlc", "id", &[], 1, "in"));
}

#[test]
fn store____then_load____gives_the_record_back() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::new(dir.path().to_owned());
    let original = record(Verdict::Pass);

    cache.store(&original).unwrap();
    let got = cache.load("bulkhead", "L1_Safe", "tlc", "k1").unwrap();

    assert_eq!(got, Some(original));
    assert!(dir.path().join("bulkhead/L1_Safe/tlc-k1.json").is_file());
}

#[test]
fn load____missing_record____gives_none() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::new(dir.path().to_owned());

    let got = cache.load("bulkhead", "L1_Safe", "tlc", "nope").unwrap();

    assert_eq!(got, None);
}

#[test]
fn load____other_format____gives_none() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::new(dir.path().to_owned());
    let mut old = record(Verdict::Pass);
    old.format = RECORD_FORMAT + 1;
    cache.store(&old).unwrap();

    let got = cache.load("bulkhead", "L1_Safe", "tlc", "k1").unwrap();

    assert_eq!(got, None);
}

#[test]
fn reusable____timeout_record____only_for_no_longer_limit() {
    let timed_out = record(Verdict::Timeout { seconds: 60 });

    let got = (
        reusable(&timed_out, 30),
        reusable(&timed_out, 60),
        reusable(&timed_out, 600),
    );

    assert_eq!(got, (true, true, false));
}

#[test]
fn reusable____finished_record____for_any_limit() {
    let passed = record(Verdict::Pass);

    let got = reusable(&passed, 1);

    assert!(got);
}
