//! `kripke-puzzle sudoku` end to end, with a `kripke` binary: the one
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

fn puzzle(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../sudoku/puzzles")
        .join(name)
}

fn run(kripke: &Path, extra: &[&str], file: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kripke-puzzle"))
        .arg("sudoku")
        .arg("--kripke")
        .arg(kripke)
        .args(["--workers", "2"])
        .args(extra)
        .arg(file)
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn sudoku____the_easy_puzzle____is_solved_and_its_solution_the_only_one() {
    let Some(kripke) = kripke() else { return };

    let got = run(&kripke, &["--unique"], &puzzle("easy.txt"));

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    // No cell needs a guess: one state for each cell filled, and the puzzle.
    assert!(text.contains("Solved: 51 empty cells, 52 states"), "{text}");
    assert!(text.contains("5 3 4 | 6 7 8 | 9 1 2\n"), "{text}");
    assert!(text.contains("3 4 5 | 2 8 6 | 1 7 9\n"), "{text}");
    assert!(text.contains("It is the only solution"), "{text}");
}

#[test]
fn sudoku____filling_the_first_cell____finds_the_same_solution_in_more_states() {
    let Some(kripke) = kripke() else { return };

    let got = run(&kripke, &["--order", "first"], &puzzle("easy.txt"));

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("Solved: 51 empty cells, 4632 states"),
        "{text}"
    );
    assert!(text.contains("3 4 5 | 2 8 6 | 1 7 9\n"), "{text}");
}

#[test]
fn sudoku____a_puzzle_with_two_solutions____shows_the_second() {
    let Some(kripke) = kripke() else { return };

    let got = run(&kripke, &["--unique"], &puzzle("two.txt"));

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(text.contains("A second solution"), "{text}");
}

#[test]
fn sudoku____a_puzzle_without_a_solution____exits_one() {
    let Some(kripke) = kripke() else { return };

    let got = run(&kripke, &[], &puzzle("none.txt"));

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(1), "{text}");
    assert!(text.contains("No solution"), "{text}");
}

#[test]
fn sudoku____keep____leaves_the_model_tlc_can_check_too() {
    let Some(kripke) = kripke() else { return };
    let dir = tempfile::tempdir().unwrap();

    let got = run(
        &kripke,
        &["--keep", dir.path().to_str().unwrap()],
        &puzzle("easy.txt"),
    );

    assert_eq!(got.status.code(), Some(0), "{}", stdout(&got));
    for file in [
        "Sudoku.tla",
        "SudokuPuzzle.tla",
        "SudokuPuzzle.cfg",
        "SudokuPuzzle.json",
    ] {
        assert!(dir.path().join(file).exists(), "{file}");
    }
}

#[test]
fn sudoku____a_file_that_is_not_a_puzzle____exits_two_naming_the_fault() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bad.txt");
    std::fs::write(&file, "1 2 3").unwrap();

    let got = run(Path::new("/nonexistent/kripke"), &[], &file);

    assert_eq!(got.status.code(), Some(2));
    let err = String::from_utf8_lossy(&got.stderr);
    assert!(err.contains("81 cells, and this has 3"), "{err}");
}
