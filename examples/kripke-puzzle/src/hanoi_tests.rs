#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use serde_json::json;

use super::{Move, Pegs, Puzzle, SPEC_DISKS, SPEC_SEQ, Spec, moves, state};
use crate::error::PuzzleError;

fn puzzle(disks: u32, pegs: u32) -> Puzzle {
    Puzzle { disks, pegs }
}

#[test]
fn states____pegs_to_the_power_of_disks____or_none_past_64_bits() {
    assert_eq!(puzzle(3, 3).states(), Some(27));
    assert_eq!(puzzle(20, 3).states(), Some(3_486_784_401));
    assert_eq!(puzzle(6, 4).states(), Some(4_096));
    assert_eq!(puzzle(30, 10).states(), None);
}

#[test]
fn fewest_moves____three_pegs____is_two_to_the_disks_less_one() {
    for (disks, expected) in [(1, 1), (2, 3), (3, 7), (10, 1_023), (20, 1_048_575)] {
        assert_eq!(puzzle(disks, 3).fewest_moves(), Some(expected), "{disks}");
    }
}

#[test]
fn fewest_moves____four_and_five_pegs____are_the_frame_stewart_numbers() {
    // Four pegs: OEIS A007664; five: A007665.
    let four = [1, 3, 5, 9, 13, 17, 25, 33, 41, 49, 65, 81, 97, 113, 129];
    let five = [1, 3, 5, 7, 11, 15, 19, 23, 27, 31, 39, 47];

    for (disks, expected) in (1..).zip(four) {
        assert_eq!(
            puzzle(disks, 4).fewest_moves(),
            Some(expected),
            "4 pegs, {disks}"
        );
    }
    for (disks, expected) in (1..).zip(five) {
        assert_eq!(
            puzzle(disks, 5).fewest_moves(),
            Some(expected),
            "5 pegs, {disks}"
        );
    }
}

#[test]
fn fewest_moves____fewer_than_three_pegs____is_none() {
    assert_eq!(puzzle(3, 2).fewest_moves(), None);
}

#[test]
fn model____tlaplus_examples_specification____gets_its_sequences_from_a_module() {
    let files = puzzle(4, 3).model(Spec::Seq, true);

    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        ["HanoiSeq.tla", "HanoiPuzzle.tla", "HanoiPuzzle.cfg"]
    );
    assert_eq!(files[0].1, SPEC_SEQ);
    assert!(files[1].1.contains("EXTENDS HanoiSeq\n"), "{}", files[1].1);
    assert!(
        files[1]
            .1
            .contains("PegA == <<1, 2, 3, 4>>\nPegB == <<>>\n"),
        "{}",
        files[1].1
    );
    assert_eq!(
        files[2].1,
        "CONSTANTS\n    A <- PegA\n    B <- PegB\n    C <- PegC\nINIT Init\nNEXT Next\nINVARIANT NotSolved\n"
    );
    assert_eq!(Spec::Seq.module(), "HanoiPuzzle");
}

#[test]
fn model____the_specification_by_disks____is_a_configuration_of_two_numbers() {
    let solve = puzzle(5, 4).model(Spec::Disks, true);
    let count = puzzle(5, 4).model(Spec::Disks, false);

    assert_eq!(solve.len(), 2);
    assert_eq!(
        solve[0],
        ("HanoiDisks.tla".to_owned(), SPEC_DISKS.to_owned())
    );
    assert_eq!(
        solve[1].1,
        "CONSTANTS\n    N = 5\n    P = 4\nINIT Init\nNEXT Next\nINVARIANT NotSolved\n"
    );
    assert!(!count[1].1.contains("INVARIANT"));
    assert_eq!(Spec::Disks.module(), "HanoiDisks");
}

#[test]
fn specifications____both____define_what_the_models_name() {
    assert!(SPEC_SEQ.contains("MODULE HanoiSeq "));
    // The notice of where it is from stays on the file, and so on every
    // copy `--keep` writes.
    for part in [
        "https://github.com/tlaplus/Examples/blob/334c3983a2f44ac78fce89d1d20aa79ceb3e6987/specifications/tower_of_hanoi/HanoiSeq.tla",
        "Markus Kuppe and Alexander Niederbuhl",
        "License:   MIT. Copyright (c) 2016: The TLA+ project and other contributors",
        "LICENSES/tlaplus-examples-MIT.txt",
    ] {
        assert!(SPEC_SEQ.contains(part), "{part}");
    }
    assert!(SPEC_SEQ.contains("\nNotSolved =="));
    assert!(SPEC_DISKS.contains("MODULE HanoiDisks "));
    assert!(SPEC_DISKS.contains("\nNotSolved =="));
    assert_eq!(Spec::named("seq"), Some(Spec::Seq));
    assert_eq!(Spec::named("disks"), Some(Spec::Disks));
    assert_eq!(Spec::named("bits"), None);
}

#[test]
fn state____towers_as_sequences____is_each_disks_peg() {
    // Disk 2 on the first peg, 1 on 3 on the last.
    let step = json!({"variables": [{"name": "towers", "json": [[2], [], [1, 3]]}]});

    assert_eq!(state(Spec::Seq, &step), Ok(vec![3, 1, 3]));
}

#[test]
fn state____small_and_large____is_one_after_the_other() {
    let step = json!({"variables": [
        {"name": "large", "json": [2, 2, 1]},
        {"name": "small", "json": [3, 1]},
    ]});

    assert_eq!(state(Spec::Disks, &step), Ok(vec![3, 1, 2, 2, 1]));
}

#[test]
fn state____another_shape____is_refused() {
    let cases = [
        (Spec::Seq, json!({"variables": []})),
        (
            Spec::Seq,
            json!({"variables": [{"name": "towers", "json": [[1], [1]]}]}),
        ),
        (
            Spec::Seq,
            json!({"variables": [{"name": "towers", "json": [[1, 3]]}]}),
        ),
        (
            Spec::Seq,
            json!({"variables": [{"name": "towers", "json": [1]}]}),
        ),
        (
            Spec::Disks,
            json!({"variables": [{"name": "small", "json": [1]}]}),
        ),
        (
            Spec::Disks,
            json!({"variables": [
            {"name": "small", "json": ["a"]}, {"name": "large", "json": []}]}),
        ),
    ];

    for (spec, step) in cases {
        assert!(
            matches!(state(spec, &step), Err(PuzzleError::NotAState(_))),
            "{step}"
        );
    }
}

/// The states of the usual recursive solution of `disks` disks on three
/// pegs.
fn recursive(disks: u32) -> Vec<Pegs> {
    fn solve(n: u32, from: u32, to: u32, via: u32, on: &mut Pegs, out: &mut Vec<Pegs>) {
        if n == 0 {
            return;
        }
        solve(n - 1, from, via, to, on, out);
        on[n as usize - 1] = to;
        out.push(on.clone());
        solve(n - 1, via, to, from, on, out);
    }
    let mut on = vec![1; disks as usize];
    let mut out = vec![on.clone()];
    solve(disks, 1, 3, 2, &mut on, &mut out);
    out
}

#[test]
fn moves____the_recursive_solution____is_accepted_with_its_moves() {
    let states = recursive(3);

    let got = moves(puzzle(3, 3), &states).unwrap();

    assert_eq!(got.len(), 7);
    assert_eq!(
        got[0],
        Move {
            disk: 1,
            from: 1,
            to: 3
        }
    );
    assert_eq!(
        got[3],
        Move {
            disk: 3,
            from: 1,
            to: 3
        }
    );
    assert_eq!(got[0].to_string(), "disk 1: A to C");
    assert_eq!(moves(puzzle(10, 3), &recursive(10)).unwrap().len(), 1_023);
}

#[test]
fn moves____states_that_break_the_rules____are_refused_naming_the_step() {
    let p = puzzle(2, 3);
    let cases: [(&[&[u32]], &str); 7] = [
        (&[], "no states"),
        (&[&[2, 1], &[3, 3]], "first state"),
        (&[&[1, 1], &[1, 1]], "step 1 does not move one disk"),
        (&[&[1, 1], &[2, 2]], "step 1 does not move one disk"),
        // The larger disk from under the smaller.
        (
            &[&[1, 1], &[1, 3]],
            "step 1 moves a disk under or onto a smaller one",
        ),
        // The larger disk onto the smaller.
        (
            &[&[1, 1], &[2, 1], &[2, 2]],
            "step 2 moves a disk under or onto a smaller one",
        ),
        (&[&[1, 1], &[4, 1]], "step 1 leaves the pegs"),
    ];

    for (states, what) in cases {
        let states: Vec<Pegs> = states.iter().map(|s| s.to_vec()).collect();

        let got = moves(p, &states);

        let Err(PuzzleError::NotHanoi(message)) = got else {
            panic!("{states:?}: {got:?}");
        };
        assert!(message.contains(what), "{message}");
    }
}

#[test]
fn moves____states_that_stop_short____are_not_a_solution() {
    let mut states = recursive(3);
    states.pop();

    let got = moves(puzzle(3, 3), &states);

    assert!(matches!(got, Err(PuzzleError::NotHanoi(m)) if m.contains("last state")));
}
