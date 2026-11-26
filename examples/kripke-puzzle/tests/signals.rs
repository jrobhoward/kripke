//! A `kripke-puzzle` stopped by a signal stops its `kripke` too, and ends as
//! the signal ends a process. Skipped, saying so, without a `kripke`
//! binary (`KRIPKE_BIN`, or the main workspace's build) or `pgrep`.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]
#![cfg(unix)]

use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn kripke() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("KRIPKE_BIN") {
        return Some(PathBuf::from(path));
    }
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let found = ["release", "debug"]
        .iter()
        .map(|profile| target.join(profile).join("kripke"))
        .find(|path| path.exists());
    if found.is_none() {
        eprintln!("skipped: no kripke binary (KRIPKE_BIN, or `cargo build` in the main workspace)");
    }
    found
}

/// The children of process `pid`, by `pgrep -P`; `None` without `pgrep`.
fn children(pid: u32) -> Option<Vec<u32>> {
    let out = Command::new("pgrep")
        .args(["-P", &pid.to_string()])
        .output()
        .ok()?;
    Some(
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect(),
    )
}

fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Kills `puzzle` and `kripke` (by PID) if a test leaves them running.
fn kill_all(puzzle: &mut Child, kripke: Option<u32>) {
    if let Some(k) = kripke {
        let _ = Command::new("kill")
            .args(["-KILL", &k.to_string()])
            .status();
    }
    let _ = puzzle.kill();
    let _ = puzzle.wait();
}

#[test]
fn sigterm____while_kripke_searches____stops_kripke_and_ends_as_sigterm() {
    let Some(kripke) = kripke() else { return };
    if children(std::process::id()).is_none() {
        eprintln!("skipped: no pgrep");
        return;
    }
    // Twenty disks: billions of states, so the search is still going when
    // the signal comes.
    let mut puzzle = Command::new(env!("CARGO_BIN_EXE_kripke-puzzle"))
        .args(["hanoi", "--workers", "1", "--kripke"])
        .arg(&kripke)
        .arg("20")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let child = loop {
        if let Some(&c) = children(puzzle.id()).unwrap_or_default().first() {
            break Some(c);
        }
        if start.elapsed() > Duration::from_secs(30) {
            break None;
        }
        thread::sleep(Duration::from_millis(50));
    };
    let Some(child) = child else {
        kill_all(&mut puzzle, None);
        panic!("kripke never started");
    };
    // kripke reads the model before it searches; let it get going.
    thread::sleep(Duration::from_millis(500));

    Command::new("kill")
        .args(["-TERM", &puzzle.id().to_string()])
        .status()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(s) = puzzle.try_wait().unwrap() {
            break Some(s);
        }
        if start.elapsed() > Duration::from_secs(30) {
            break None;
        }
        thread::sleep(Duration::from_millis(50));
    };

    let Some(status) = status else {
        kill_all(&mut puzzle, Some(child));
        panic!("kripke-puzzle did not end within 30 s of SIGTERM");
    };
    let kripke_left = alive(child);
    if kripke_left {
        kill_all(&mut puzzle, Some(child));
    }
    assert!(
        !kripke_left,
        "kripke (process {child}) outlived kripke-puzzle"
    );
    assert_eq!(status.signal(), Some(15), "{status}");
}
