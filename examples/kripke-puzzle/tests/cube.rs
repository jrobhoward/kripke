//! `kripke-puzzle cube` end to end, with a `kripke` binary: the one
//! `KRIPKE_BIN` names, or the main workspace's build (`../target`). Without
//! either the tests skip, saying so. The count of every position takes a
//! release build of kripke a few seconds and a debug build minutes, so it
//! is ignored by default: `cargo test -- --ignored`.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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

/// Runs `kripke-puzzle cube extra... -` on `text`.
fn run(kripke: &Path, extra: &[&str], text: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kripke-puzzle"));
    command
        .arg("cube")
        .arg("--kripke")
        .arg(kripke)
        .args(["--workers", "2"])
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if text.is_some() {
        command.arg("-");
    }
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.unwrap_or_default().as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn cube____a_scramble_of_four_turns____is_solved_by_its_inverse() {
    let Some(kripke) = kripke() else { return };

    let got = run(&kripke, &[], Some("R U2 F' U"));

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(text.contains("Solved in 4 turns, the fewest"), "{text}");
    assert!(text.contains("\nU' F U2 R'\n"), "{text}");
}

#[test]
fn cube____quarter_turns____count_a_half_turn_as_two() {
    let Some(kripke) = kripke() else { return };

    let got = run(&kripke, &["--quarter"], Some("R U2"));

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("Solved in 3 quarter turns, the fewest"),
        "{text}"
    );
}

#[test]
fn cube____a_cube_as_it_lies____is_solved_whichever_way_up_it_ends() {
    let Some(kripke) = kripke() else { return };
    // A solved cube after L: Up, Right and Front alone solve it, the cube
    // ending turned over.
    let text = "U: BW BW  D: GY GY  F: WG WG  B: BY BY  L: OO OO  R: RR RR";

    let got = run(&kripke, &[], Some(text));

    let out = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{out}");
    assert!(out.contains("Solved in 1 turn, the fewest"), "{out}");
}

#[test]
fn cube____a_solved_cube____needs_no_turns() {
    let Some(kripke) = kripke() else { return };

    let got = run(&kripke, &["--size", "3"], Some(""));

    assert_eq!(got.status.code(), Some(0));
    assert_eq!(stdout(&got), "Already solved.\n");
}

#[test]
fn cube____a_3_cube_three_turns_away____is_solved_in_three() {
    let Some(kripke) = kripke() else { return };

    let got = run(&kripke, &["--size", "3"], Some("L D2 B'"));

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(text.contains("Solved in 3 turns, the fewest"), "{text}");
    assert!(text.contains("\nB D2 L'\n"), "{text}");
}

#[test]
fn cube____keep____leaves_the_specification_and_the_model() {
    let Some(kripke) = kripke() else { return };
    let dir = tempfile::tempdir().unwrap();

    let got = run(
        &kripke,
        &["--keep", dir.path().to_str().unwrap()],
        Some("R"),
    );

    assert_eq!(got.status.code(), Some(0), "{}", stdout(&got));
    for file in [
        "Cube2.tla",
        "CubePuzzle.tla",
        "CubePuzzle.cfg",
        "CubePuzzle.json",
    ] {
        assert!(dir.path().join(file).exists(), "{file}");
    }
}

#[test]
fn cube____print_spec____is_the_module_without_running_kripke() {
    let got = run(
        Path::new("/nonexistent/kripke"),
        &["--print-spec", "2"],
        None,
    );

    assert_eq!(got.status.code(), Some(0));
    assert!(stdout(&got).contains("MODULE Cube2 "));
}

#[test]
fn cube____text_that_is_no_position____exits_two_naming_the_fault() {
    let got = run(Path::new("/nonexistent/kripke"), &[], Some("R U Q"));

    assert_eq!(got.status.code(), Some(2));
    let err = String::from_utf8_lossy(&got.stderr);
    assert!(err.contains("\"Q\" is not a turn"), "{err}");
}

/// The oracle that needs no TLC: the 2 x 2 x 2 cube has 3,674,160
/// positions with one corner held, the farthest 11 turns from solved, or
/// 14 quarter turns.
#[test]
#[ignore = "3.7 million states: seconds with a release build of kripke, minutes with a debug one"]
fn cube____count____is_the_known_number_of_positions_and_gods_number() {
    let Some(kripke) = kripke() else { return };

    let face = run(&kripke, &["--count", "--workers", "auto"], None);
    let quarter = run(
        &kripke,
        &["--count", "--quarter", "--workers", "auto"],
        None,
    );

    let (face, quarter) = (stdout(&face), stdout(&quarter));
    assert!(
        face.starts_with("3674160 positions; the farthest from solved needs 11 turns"),
        "{face}"
    );
    assert!(
        quarter.starts_with("3674160 positions; the farthest from solved needs 14 quarter turns"),
        "{quarter}"
    );
}

/// A position no turns solve: the search ends having seen every position.
#[test]
#[ignore = "3.7 million states: seconds with a release build of kripke, minutes with a debug one"]
fn cube____a_twisted_corner____has_no_solution() {
    let Some(kripke) = kripke() else { return };
    let text = include_str!("../../cube/puzzles/twisted.txt");

    let got = run(&kripke, &["--workers", "auto"], Some(text));

    let out = stdout(&got);
    assert_eq!(got.status.code(), Some(1), "{out}");
    assert!(
        out.contains("No solution: not a position of a cube (3674160 states"),
        "{out}"
    );
}
