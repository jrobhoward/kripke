//! `--tui` end to end: kripke's terminal view on a pseudo-terminal made by
//! util-linux's `script`, closed with a key once the result is written,
//! and the answer after it. Skipped, saying so, without `script` or a
//! `kripke` binary (`KRIPKE_BIN`, or the main workspace's build).

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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

fn has_script() -> bool {
    let found = Command::new("script")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !found {
        eprintln!("skipped: no `script` (util-linux) to make a terminal");
    }
    found
}

#[test]
fn tui____on_a_terminal____shows_kripkes_view_then_the_answer() {
    let Some(kripke) = kripke() else { return };
    if !has_script() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let model = dir.path().join("model");
    let command = format!(
        "stty rows 30 cols 100; {} hanoi --tui --workers 2 --kripke {} --keep {} 5",
        env!("CARGO_BIN_EXE_kripke-puzzle"),
        kripke.display(),
        model.display()
    );
    let mut child = Command::new("script")
        .args(["-qec", &command, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        String::from_utf8_lossy(&out).into_owned()
    });

    // The view writes kripke's full output to kripke.out as the run goes,
    // and waits for a key once the search has ended (the result file is
    // written only after that). Keys from then until the program is gone,
    // and a limit, so that a view that never closes fails the test and
    // does not hang it.
    let start = Instant::now();
    let limit = Duration::from_secs(60);
    let output = model.join("states").join("kripke.out");
    let ended = || std::fs::read_to_string(&output).is_ok_and(|t| t.contains("Finished in "));
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        if ended() {
            let _ = stdin.write_all(b"\r");
            let _ = stdin.flush();
        }
        thread::sleep(Duration::from_millis(200));
    };
    drop(stdin);
    let text = reader.join().unwrap();

    assert!(status.is_some(), "the view did not close: {text}");
    // The view's result panel, then this program's answer.
    assert!(text.contains(" Result "), "{text}");
    assert!(
        text.contains("Solved in 31 moves, the fewest (2^5 - 1 = 31; "),
        "{text}"
    );
    // The view's full output is beside the model.
    assert!(output.exists());
    assert!(model.join("HanoiPuzzle.json").exists());
}

#[test]
fn tui____without_a_terminal____prints_kripkes_plain_output_then_the_answer() {
    let Some(kripke) = kripke() else { return };

    let got = Command::new(env!("CARGO_BIN_EXE_kripke-puzzle"))
        .args(["hanoi", "--tui", "--workers", "2", "--kripke"])
        .arg(&kripke)
        .arg("3")
        .stdin(Stdio::null())
        .output()
        .unwrap();

    let text = String::from_utf8_lossy(&got.stdout);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("Error: Invariant NotSolved is violated."),
        "{text}"
    );
    assert!(text.contains("Solved in 7 moves, the fewest"), "{text}");
}
