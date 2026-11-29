#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{
    COLOURS, Cube, FACES, Face, MODULE, Metric, Turn, config, module, spec, spec_name, turns,
};
use crate::error::PuzzleError;

fn turn(word: &str) -> Turn {
    Turn::of_notation(word).unwrap()
}

fn scrambled(n: usize, words: &str) -> Cube {
    Cube::parse(words, n).unwrap()
}

fn face(cube: &Cube, face: Face) -> String {
    cube.faces[face as usize].iter().collect()
}

#[test]
fn turned____right_clockwise_on_a_solved_3_cube____carries_front_up_and_down_front() {
    let cube = Cube::solved(3).turned(turn("R"));

    // The right column of each face around the right one moves on:
    // Front's to Up, Up's to Back, Back's to Down, Down's to Front.
    assert_eq!(face(&cube, Face::Up), "WWGWWGWWG");
    assert_eq!(face(&cube, Face::Front), "GGYGGYGGY");
    assert_eq!(face(&cube, Face::Down), "YYBYYBYYB");
    // Back is seen from behind: the cube's right is its left column.
    assert_eq!(face(&cube, Face::Back), "WBBWBBWBB");
    assert_eq!(face(&cube, Face::Right), "RRRRRRRRR");
    assert_eq!(face(&cube, Face::Left), "OOOOOOOOO");
}

#[test]
fn turned____up_clockwise_on_a_solved_3_cube____carries_right_to_front() {
    let cube = Cube::solved(3).turned(turn("U"));

    // Seen from above, clockwise: Front's top row goes to Left, Right's
    // comes to Front.
    assert_eq!(face(&cube, Face::Front), "RRRGGGGGG");
    assert_eq!(face(&cube, Face::Left), "GGGOOOOOO");
    assert_eq!(face(&cube, Face::Back), "OOOBBBBBB");
    assert_eq!(face(&cube, Face::Right), "BBBRRRRRR");
    assert_eq!(face(&cube, Face::Down), "YYYYYYYYY");
}

#[test]
fn turned____front_clockwise_on_a_solved_2_cube____carries_up_to_right() {
    let cube = Cube::solved(2).turned(turn("F"));

    // Up's bottom row goes to Right's left column, Left's right column
    // comes up.
    assert_eq!(face(&cube, Face::Up), "WWOO");
    assert_eq!(face(&cube, Face::Right), "WRWR");
    assert_eq!(face(&cube, Face::Down), "RRYY");
    assert_eq!(face(&cube, Face::Left), "OYOY");
}

#[test]
fn turned____a_face_turned_clockwise____turns_its_own_stickers_clockwise() {
    let mut cube = Cube::solved(2);
    cube.faces[Face::Up as usize] = vec!['1', '2', '3', '4'];

    let got = cube.turned(turn("U"));

    // 1 2      3 1
    // 3 4  ->  4 2
    assert_eq!(face(&got, Face::Up), "3142");
}

#[test]
fn turned____four_quarters_two_halves_or_a_turn_and_its_inverse____change_nothing() {
    for n in [2, 3] {
        let start = scrambled(n, "R U2 F' L D B2");
        for f in FACES {
            let l = f.letter();
            for words in [
                format!("{l} {l} {l} {l}"),
                format!("{l}2 {l}2"),
                format!("{l} {l}'"),
                format!("{l} {l} {l}2"),
                format!("{l} {l} {l} {l}' {l}' {l}'"),
            ] {
                let mut cube = start.clone();
                for word in words.split(' ') {
                    cube = cube.turned(turn(word));
                }

                assert_eq!(cube, start, "{n}: {words}");
            }
        }
    }
}

#[test]
fn turned____known_identities____return_to_solved() {
    // (R U R' U') has order 6; opposite faces commute.
    let six = "R U R' U' ".repeat(6);
    for n in [2, 3] {
        assert!(scrambled(n, &six).is_solved(), "{n}");
        assert!(!scrambled(n, "R U R' U'").is_solved(), "{n}");
        assert_eq!(
            scrambled(n, "R L U D F B"),
            scrambled(n, "L R D U B F"),
            "{n}"
        );
        assert_ne!(scrambled(n, "R U"), scrambled(n, "U R"), "{n}");
    }
}

#[test]
fn turned____any_turn____keeps_each_colours_number_of_stickers() {
    for n in [2, 3] {
        let cube = scrambled(n, "R U2 F' L D B2 R' D2 L2 F");
        let mut colours: Vec<char> = cube.faces.iter().flatten().copied().collect();
        colours.sort_unstable();
        let mut solved: Vec<char> = COLOURS.iter().flat_map(|c| vec![*c; n * n]).collect();
        solved.sort_unstable();

        assert_eq!(colours, solved, "{n}");
    }
}

#[test]
fn turns____of_a_2_cube____are_up_right_and_front_only() {
    let two: Vec<String> = turns(2).iter().map(Turn::to_string).collect();

    assert_eq!(two, ["U", "U2", "U'", "R", "R2", "R'", "F", "F2", "F'"]);
    assert_eq!(turns(3).len(), 18);
}

#[test]
fn turns____of_a_2_cube____leave_the_down_back_left_corner_alone() {
    let mut cube = Cube::solved(2);
    for t in turns(2) {
        cube = cube.turned(t).turned(turn("U")).turned(t);
    }

    // The corner's three stickers: Down's bottom left (as seen from
    // below, Front above), Back's bottom right, Left's bottom left.
    assert_eq!(cube.faces[Face::Down as usize][2], 'Y');
    assert_eq!(cube.faces[Face::Back as usize][3], 'B');
    assert_eq!(cube.faces[Face::Left as usize][2], 'O');
}

#[test]
fn turn____notation_and_action____name_the_same_turn() {
    for t in turns(3) {
        assert_eq!(Turn::of_notation(&t.to_string()), Some(t));
        assert_eq!(Turn::of_action(&t.action()), Some(t));
    }
    assert_eq!(turn("R").action(), "RightClockwise");
    assert_eq!(turn("U2").action(), "UpHalf");
    assert_eq!(turn("F'").action(), "FrontCounter");
    assert_eq!(Turn::of_notation("X"), None);
    assert_eq!(Turn::of_notation("R3"), None);
    assert_eq!(Turn::of_action("Next"), None);
}

#[test]
fn parse____a_scramble____is_the_solved_cube_turned() {
    let cube = Cube::parse("# a comment\nR U2\nF'", 2).unwrap();

    let expected = Cube::solved(2)
        .turned(turn("R"))
        .turned(turn("U2"))
        .turned(turn("F'"));
    assert_eq!(cube, expected);
    assert_eq!(Cube::parse("", 3).unwrap(), Cube::solved(3));
}

#[test]
fn parse____a_cube_as_it_lies____is_read_face_by_face_in_any_order_and_layout() {
    let text = "R: RR RR  L: OOOO\nU:WW\nWW D: Y Y Y Y F: GG GG B: BB BB";

    let cube = Cube::parse(text, 3).unwrap();

    // The size is the faces', not the one asked for.
    assert_eq!(cube, Cube::solved(2));
}

#[test]
fn display____a_cube____is_in_the_form_parse_reads() {
    for n in [2, 3] {
        let cube = scrambled(n, "R U2 F' L D");

        let text = cube.to_string();

        assert_eq!(Cube::parse(&text, 2).unwrap(), cube, "{text}");
    }
    assert_eq!(
        Cube::solved(2).to_string(),
        "U: WW WW\nD: YY YY\nF: GG GG\nB: BB BB\nL: OO OO\nR: RR RR\n"
    );
}

#[test]
fn parse____mistakes____are_named() {
    let solved = Cube::solved(2).to_string();
    let cases = [
        ("R U3", PuzzleError::Turn("U3".to_owned())),
        ("X: WW WW", PuzzleError::FaceLabel("X".to_owned())),
        ("WW U: WW WW", PuzzleError::FaceLabel("WW".to_owned())),
        (&format!("{solved}U: WW WW"), PuzzleError::FaceTwice('U')),
        (
            &solved.replace("R: RR RR\n", ""),
            PuzzleError::FaceMissing('R'),
        ),
        (
            &solved.replace("U: WW WW", "U: WWW"),
            PuzzleError::FaceSize('U', 3),
        ),
        (
            &solved.replace("D: YY YY", "D: YY Y"),
            PuzzleError::FaceSize('D', 3),
        ),
        (
            &solved.replace("D: YY YY", "D: Y? YY"),
            PuzzleError::Colour('?'),
        ),
        (
            &solved.replace("D: YY YY", "D: YY YW"),
            PuzzleError::Colours(4),
        ),
        (&solved.replace('Y', "W"), PuzzleError::Colours(4)),
    ];

    for (text, error) in cases {
        assert_eq!(Cube::parse(text, 2), Err(error), "{text}");
    }
}

#[test]
fn is_solved____faces_of_one_colour_each____whatever_the_colours() {
    let text = "U: 11 11 D: 22 22 F: 33 33 B: 44 44 L: 55 55 R: 66 66";

    assert!(Cube::parse(text, 2).unwrap().is_solved());
    assert!(!scrambled(2, "R").is_solved());
}

#[test]
fn spec____each_size____is_the_module_kept_in_the_repository() {
    // `kripke-puzzle cube --print-spec N > examples/cube/CubeN.tla`
    // after a change to the generator. The kept files compared with their
    // line endings as LF, as a CRLF checkout (Git for Windows' default)
    // has them otherwise.
    let kept = |text: &str| text.replace("\r\n", "\n");

    assert_eq!(spec(2), kept(include_str!("../../cube/Cube2.tla")));
    assert_eq!(spec(3), kept(include_str!("../../cube/Cube3.tla")));
}

#[test]
fn spec____a_2_cube____has_an_action_a_turn_and_both_next_relations() {
    let text = spec(2);

    assert!(text.contains("MODULE Cube2 "), "{text}");
    assert!(text.contains(
        "UpClockwise ==\n    /\\ up' = <<up[3], up[1], up[4], up[2]>>\n    \
         /\\ front' = <<right[1], right[2], front[3], front[4]>>\n"
    ));
    assert!(text.contains("    /\\ UNCHANGED down\n"));
    assert!(text.contains("\nNext ==\n    \\/ UpClockwise\n    \\/ UpHalf\n"));
    assert!(text.contains("\nNextQuarter ==\n    \\/ UpClockwise\n    \\/ UpCounter\n"));
    assert!(!text.contains("DownClockwise"));
    assert!(spec(3).contains("DownClockwise =="));
    assert_eq!(spec_name(3), "Cube3");
}

#[test]
fn module____a_position____extends_its_sizes_specification_and_defines_start() {
    let cube = scrambled(2, "R");

    let text = module(&cube);

    assert!(text.starts_with(&format!("---- MODULE {MODULE} ----\n")));
    assert!(text.contains("EXTENDS Cube2\n"));
    assert!(text.contains("PuzzleStart == [\n    up |-> <<\"W\", \"G\", \"W\", \"G\">>,\n"));
    assert!(text.contains("    right |-> <<\"R\", \"R\", \"R\", \"R\">>\n]\n"));
    assert!(module(&Cube::solved(3)).contains("EXTENDS Cube3\n"));
}

#[test]
fn config____solving_or_counting____has_the_invariant_or_none() {
    let solve = config(Metric::Face, true);
    let count = config(Metric::Quarter, false);

    assert_eq!(
        solve,
        "CONSTANT Start <- PuzzleStart\nINIT Init\nNEXT Next\nINVARIANT Unsolved\n"
    );
    assert_eq!(
        count,
        "CONSTANT Start <- PuzzleStart\nINIT Init\nNEXT NextQuarter\n"
    );
}
