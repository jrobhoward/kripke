//! `kripke-puzzle hanoi` end to end, with a `kripke` binary: the one
//! `KRIPKE_BIN` names, or the main workspace's build (`../target`). Without
//! either the tests skip, saying so.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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

fn run(kripke: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kripke-puzzle"))
        .arg("hanoi")
        .arg("--kripke")
        .arg(kripke)
        .args(["--workers", "2"])
        .args(args)
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn hanoi____three_disks_by_tlaplus_examples_specification____is_seven_moves() {
    let Some(kripke) = kripke() else { return };

    let got = run(&kripke, &["3"]);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.starts_with("Solved in 7 moves, the fewest (2^3 - 1 = 7; "),
        "{text}"
    );
    assert_eq!(text.matches("\ndisk ").count(), 7, "{text}");
    assert!(text.contains("\ndisk 3: A to C\n"), "{text}");
}

#[test]
fn hanoi____both_specifications____find_as_many_moves_in_as_many_states() {
    let Some(kripke) = kripke() else { return };

    let seq = stdout(&run(&kripke, &["7"]));
    let disks = stdout(&run(&kripke, &["--spec", "disks", "7"]));

    assert!(
        seq.starts_with("Solved in 127 moves, the fewest (2^7 - 1 = 127; "),
        "{seq}"
    );
    assert!(
        disks.starts_with("Solved in 127 moves, the fewest (2^7 - 1 = 127; "),
        "{disks}"
    );
    // Past 31 the moves are counted, not listed.
    assert_eq!(seq.lines().count(), 1, "{seq}");
}

#[test]
fn hanoi____four_pegs____is_the_frame_stewart_number() {
    let Some(kripke) = kripke() else { return };

    let got = run(&kripke, &["--spec", "disks", "--pegs", "4", "--moves", "6"]);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.starts_with("Solved in 17 moves, the fewest (the Frame-Stewart number = 17; "),
        "{text}"
    );
    assert_eq!(text.matches("\ndisk ").count(), 17, "{text}");
    assert!(text.contains(" to D\n"), "{text}");
}

#[test]
fn hanoi____count____is_three_to_the_disks_and_two_to_the_disks_less_one() {
    let Some(kripke) = kripke() else { return };

    let seq = run(&kripke, &["--count", "6"]);
    let disks = run(&kripke, &["--count", "--spec", "disks", "6"]);

    for got in [seq, disks] {
        let text = stdout(&got);
        assert_eq!(got.status.code(), Some(0), "{text}");
        assert!(
            text.starts_with(
                "729 states (3 pegs to the power of 6 disks: 729); the farthest from the \
                 start needs 63 moves"
            ),
            "{text}"
        );
    }
}

#[test]
fn hanoi____keep____leaves_tlaplus_examples_specification_and_the_model() {
    let Some(kripke) = kripke() else { return };
    let dir = tempfile::tempdir().unwrap();

    let got = run(&kripke, &["--keep", dir.path().to_str().unwrap(), "3"]);

    assert_eq!(got.status.code(), Some(0), "{}", stdout(&got));
    for file in [
        "HanoiSeq.tla",
        "HanoiPuzzle.tla",
        "HanoiPuzzle.cfg",
        "HanoiPuzzle.json",
    ] {
        assert!(dir.path().join(file).exists(), "{file}");
    }
}

#[test]
fn hanoi____mistakes____exit_two_naming_the_fault() {
    let none = Path::new("/nonexistent/kripke");
    let cases: [(&[&str], &str); 4] = [
        (&[], "no number of DISKS"),
        (&["0"], "DISKS is a number from 1 to 30"),
        (&["--pegs", "4", "5"], "needs --spec disks"),
        (&["--spec", "bits", "5"], "seq or disks"),
    ];

    for (args, what) in cases {
        let got = run(none, args);

        assert_eq!(got.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&got.stderr);
        assert!(err.contains(what), "{err}");
    }
}
