#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs::{self, OpenOptions};
use std::io::Write;

use super::{ENTRY, LOG, ROOT, TraceLog};
use crate::error::StoreError;

fn entry(i: u64) -> (u128, u64) {
    (
        u128::from(i) * 0x9e37_79b9_7f4a_7c15 + 1,
        i.saturating_sub(1),
    )
}

fn filled(log: &mut TraceLog, n: u64) {
    for i in 0..n {
        let (fp, parent) = entry(i);
        assert_eq!(log.push(fp, parent).unwrap(), i);
    }
}

#[test]
fn push____past_the_cap____writes_entries_and_reads_them_back() {
    let tmp = tempfile::tempdir().unwrap();
    let mut log = TraceLog::new(Some(tmp.path().join("run")), 4);

    filled(&mut log, 10);

    let size = fs::metadata(tmp.path().join("run").join(LOG))
        .unwrap()
        .len();
    assert_eq!(size, 8 * ENTRY as u64);
    assert_eq!(log.len(), 10);
    for i in 0..10 {
        assert_eq!(log.get(i), Some(entry(i)), "entry {i}");
    }
    assert_eq!(log.get(10), None);
}

#[test]
fn push____without_a_directory____keeps_every_entry_in_memory() {
    let mut log = TraceLog::new(None, 2);

    filled(&mut log, 5);

    assert_eq!(log.on_disk, 0);
    assert_eq!(log.get(4), Some(entry(4)));
}

#[test]
fn push____no_place_left____is_refused() {
    let mut log = TraceLog::new(None, 2);
    log.on_disk = ROOT;

    assert!(log.push(1, 0).is_err());
}

#[test]
fn recover____persisted_log____gives_its_entries_and_goes_on() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let mut log = TraceLog::new(Some(dir.clone()), 3);
    filled(&mut log, 7);
    let (entries, digest) = log.persist().unwrap();
    drop(log);

    let mut seen = Vec::new();
    let mut got = TraceLog::recover(&dir, entries, digest, 3, &mut |fp| seen.push(fp)).unwrap();
    filled_from(&mut got, 7, 9);

    assert_eq!(entries, 7);
    assert_eq!(seen, (0..7).map(|i| entry(i).0).collect::<Vec<_>>());
    for i in 0..9 {
        assert_eq!(got.get(i), Some(entry(i)), "entry {i}");
    }
}

fn filled_from(log: &mut TraceLog, from: u64, to: u64) {
    for i in from..to {
        let (fp, parent) = entry(i);
        assert_eq!(log.push(fp, parent).unwrap(), i);
    }
}

#[test]
fn recover____entries_past_the_checkpoint____are_dropped() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let mut log = TraceLog::new(Some(dir.clone()), 100);
    filled(&mut log, 5);
    let (entries, digest) = log.persist().unwrap();
    drop(log);
    OpenOptions::new()
        .append(true)
        .open(dir.join(LOG))
        .unwrap()
        .write_all(&[0xab; 2 * ENTRY])
        .unwrap();

    let got = TraceLog::recover(&dir, entries, digest, 100, &mut |_| {}).unwrap();

    assert_eq!(got.len(), 5);
    assert_eq!(fs::metadata(dir.join(LOG)).unwrap().len(), 5 * ENTRY as u64);
}

#[test]
fn recover____changed_bytes____is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let mut log = TraceLog::new(Some(dir.clone()), 100);
    filled(&mut log, 5);
    let (entries, digest) = log.persist().unwrap();
    drop(log);
    let mut bytes = fs::read(dir.join(LOG)).unwrap();
    bytes[3] ^= 1;
    fs::write(dir.join(LOG), bytes).unwrap();

    let got = TraceLog::recover(&dir, entries, digest, 100, &mut |_| {});

    let error = got.unwrap_err();
    assert!(matches!(error, StoreError::Damaged { .. }), "{error}");
    assert!(error.to_string().contains("digest"), "{error}");
}

#[test]
fn recover____shorter_than_the_checkpoint____is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let mut log = TraceLog::new(Some(dir.clone()), 100);
    filled(&mut log, 5);
    let (_, digest) = log.persist().unwrap();
    drop(log);

    let got = TraceLog::recover(&dir, 6, digest, 100, &mut |_| {});

    let error = got.unwrap_err();
    assert!(matches!(error, StoreError::Damaged { .. }), "{error}");
    assert!(error.to_string().contains("shorter"), "{error}");
}
