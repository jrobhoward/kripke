//! The cube: its geometry, a position's text, and the specification and
//! model kripke checks.
//!
//! A cube of size n (2 or 3) is six faces of n × n stickers. A face is
//! read row by row as seen from outside, the cube unfolded in the usual
//! way: Up with Front below it, Down with Front above it, and Front,
//! Right, Back and Left upright.
//!
//! The turns are not written by hand. Each sticker has a place in space
//! and a direction it faces; a turn rotates a layer's stickers a quarter
//! turn about an axis, and the specification's actions are printed from
//! where each sticker lands. The same code turns the cube here, to apply
//! a scramble and to check a solution, so the specification and this
//! program cannot disagree about what a turn does.

use std::fmt::{self, Write as _};

use crate::error::PuzzleError;

/// A face of the cube.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// The top.
    Up,
    /// The bottom.
    Down,
    /// The face towards the solver.
    Front,
    /// The face away from the solver.
    Back,
    /// The left.
    Left,
    /// The right.
    Right,
}

/// The faces, in the order a position lists them.
pub const FACES: [Face; 6] = [
    Face::Up,
    Face::Down,
    Face::Front,
    Face::Back,
    Face::Left,
    Face::Right,
];

/// A solved cube's colours, a face each in [`FACES`]' order: white on
/// top, yellow below, green in front, blue behind, orange left, red
/// right.
pub const COLOURS: [char; 6] = ['W', 'Y', 'G', 'B', 'O', 'R'];

type Vector = [i32; 3];

impl Face {
    fn index(self) -> usize {
        self as usize
    }

    /// Its letter in the usual notation: `U`, `D`, `F`, `B`, `L`, `R`.
    #[must_use]
    pub fn letter(self) -> char {
        ['U', 'D', 'F', 'B', 'L', 'R'][self.index()]
    }

    /// The face a letter names.
    #[must_use]
    pub fn of_letter(letter: char) -> Option<Self> {
        FACES.into_iter().find(|f| f.letter() == letter)
    }

    /// Its name in the specification's actions.
    #[must_use]
    pub fn name(self) -> &'static str {
        ["Up", "Down", "Front", "Back", "Left", "Right"][self.index()]
    }

    /// Its variable in the specification.
    #[must_use]
    pub fn variable(self) -> &'static str {
        ["up", "down", "front", "back", "left", "right"][self.index()]
    }

    /// The axis it is across (x to the right, y up, z to the front) and
    /// which way along it.
    fn axis(self) -> (usize, i32) {
        match self {
            Self::Right => (0, 1),
            Self::Left => (0, -1),
            Self::Up => (1, 1),
            Self::Down => (1, -1),
            Self::Front => (2, 1),
            Self::Back => (2, -1),
        }
    }

    fn facing(normal: Vector) -> Option<Self> {
        FACES.into_iter().find(|f| {
            let (axis, sign) = f.axis();
            normal[axis] == sign
        })
    }
}

/// Where sticker `index` of `face` is, in units of half a cubie from the
/// centre (so that every coordinate is a whole number), and the way it
/// faces.
fn place(n: usize, face: Face, index: usize) -> (Vector, Vector) {
    let m = n as i32 - 1;
    let (r, c) = (2 * (index / n) as i32, 2 * (index % n) as i32);
    let at = match face {
        Face::Up => [c - m, m, r - m],
        Face::Down => [c - m, -m, m - r],
        Face::Front => [c - m, m - r, m],
        Face::Back => [m - c, m - r, -m],
        Face::Left => [-m, m - r, c - m],
        Face::Right => [m, m - r, m - c],
    };
    let (axis, sign) = face.axis();
    let mut normal = [0; 3];
    normal[axis] = sign;
    (at, normal)
}

/// The sticker at `at` facing `normal`: [`place`]'s inverse.
fn sticker(n: usize, at: Vector, normal: Vector) -> Option<(Face, usize)> {
    let m = n as i32 - 1;
    let face = Face::facing(normal)?;
    let [x, y, z] = at;
    let (r, c) = match face {
        Face::Up => (z + m, x + m),
        Face::Down => (m - z, x + m),
        Face::Front => (m - y, x + m),
        Face::Back => (m - y, m - x),
        Face::Left => (m - y, z + m),
        Face::Right => (m - y, m - z),
    };
    let (r, c) = (usize::try_from(r / 2).ok()?, usize::try_from(c / 2).ok()?);
    (r < n && c < n).then_some((face, r * n + c))
}

/// A quarter turn about `axis`, clockwise as seen from its positive end.
fn quarter(axis: usize, [x, y, z]: Vector) -> Vector {
    match axis {
        0 => [x, z, -y],
        1 => [-z, y, x],
        _ => [y, -x, z],
    }
}

/// A turn of one face's layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    /// The face turned.
    pub face: Face,
    /// Quarter turns clockwise as seen from outside that face: 1, 2 (a
    /// half turn) or 3 (a quarter turn counterclockwise).
    pub quarters: u8,
}

impl Turn {
    /// The specification's action for it: `UpClockwise`, `UpHalf`,
    /// `UpCounter`.
    #[must_use]
    pub fn action(self) -> String {
        let way = match self.quarters {
            1 => "Clockwise",
            2 => "Half",
            _ => "Counter",
        };
        format!("{}{way}", self.face.name())
    }

    /// The turn an action of the specification names.
    #[must_use]
    pub fn of_action(action: &str) -> Option<Self> {
        FACES
            .into_iter()
            .flat_map(|face| (1..=3).map(move |quarters| Self { face, quarters }))
            .find(|turn| turn.action() == action)
    }

    /// The turn a word of the usual notation names: `R`, `R2`, `R'`.
    #[must_use]
    pub fn of_notation(word: &str) -> Option<Self> {
        let mut chars = word.chars();
        let face = Face::of_letter(chars.next()?)?;
        let quarters = match chars.as_str() {
            "" => 1,
            "2" => 2,
            "'" | "’" => 3,
            _ => return None,
        };
        Some(Self { face, quarters })
    }

    /// For each sticker, the sticker whose colour it takes: the turn as
    /// a permutation, `[face][index]` to `(face, index)`.
    fn sources(self, n: usize) -> [Vec<(Face, usize)>; 6] {
        let m = n as i32 - 1;
        let (axis, sign) = self.face.axis();
        // Seen from the negative end, clockwise is the other way round.
        let quarters = if sign > 0 {
            self.quarters
        } else {
            4 - self.quarters
        };
        let mut sources = FACES.map(|face| (0..n * n).map(|i| (face, i)).collect::<Vec<_>>());
        for face in FACES {
            for index in 0..n * n {
                let (mut at, mut normal) = place(n, face, index);
                if at[axis] != sign * m {
                    continue;
                }
                for _ in 0..quarters {
                    at = quarter(axis, at);
                    normal = quarter(axis, normal);
                }
                if let Some((to, i)) = sticker(n, at, normal) {
                    sources[to.index()][i] = (face, index);
                }
            }
        }
        sources
    }
}

impl fmt::Display for Turn {
    /// The usual notation: `R`, `R2`, `R'`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let way = match self.quarters {
            1 => "",
            2 => "2",
            _ => "'",
        };
        write!(f, "{}{way}", self.face.letter())
    }
}

/// The turns the specification of a cube of size `n` has. A 2 × 2 × 2
/// cube has no centres to say which way up it is, so turning one face is
/// turning the opposite one and the whole cube: Up, Right and Front
/// reach every position, with the corner they leave alone holding still.
#[must_use]
pub fn turns(n: usize) -> Vec<Turn> {
    let faces: &[Face] = if n == 2 {
        &[Face::Up, Face::Right, Face::Front]
    } else {
        &FACES
    };
    faces
        .iter()
        .flat_map(|&face| (1..=3).map(move |quarters| Turn { face, quarters }))
        .collect()
}

/// A position: each face's stickers, a colour each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cube {
    /// The cube's size: 2 or 3.
    pub n: usize,
    /// The faces in [`FACES`]' order, each row by row.
    pub faces: [Vec<char>; 6],
}

impl Cube {
    /// A solved cube in [`COLOURS`].
    #[must_use]
    pub fn solved(n: usize) -> Self {
        Self {
            n,
            faces: COLOURS.map(|colour| vec![colour; n * n]),
        }
    }

    /// Whether every face is of one colour.
    #[must_use]
    pub fn is_solved(&self) -> bool {
        self.faces
            .iter()
            .all(|face| face.iter().all(|c| Some(c) == face.first()))
    }

    /// The position after `turn`.
    #[must_use]
    pub fn turned(&self, turn: Turn) -> Self {
        let sources = turn.sources(self.n);
        Self {
            n: self.n,
            faces: sources.map(|face| {
                face.into_iter()
                    .map(|(from, i)| self.faces[from.index()][i])
                    .collect()
            }),
        }
    }

    /// Reads a position, in either of two forms. A scramble is turns in
    /// the usual notation (`R U2 F'`), applied to a solved cube of size
    /// `n`. A cube as it lies is six faces, each a letter, a colon and
    /// its stickers row by row, a character a colour:
    ///
    /// ```text
    /// U: WW WW   D: YY YY   F: GG GG
    /// B: BB BB   L: OO OO   R: RR RR
    /// ```
    ///
    /// Its size comes from the number of stickers. Spaces and line
    /// breaks are free, and a line that starts with `#` is a comment.
    ///
    /// # Errors
    ///
    /// A word that is neither a turn nor a face, a face missing or of
    /// the wrong size, or colours that are not six of n × n stickers
    /// each.
    pub fn parse(text: &str, n: usize) -> Result<Self, PuzzleError> {
        let words: Vec<&str> = text
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .flat_map(str::split_whitespace)
            .collect();
        if !words.iter().any(|w| w.contains(':')) {
            let mut cube = Self::solved(n);
            for word in words {
                let turn =
                    Turn::of_notation(word).ok_or_else(|| PuzzleError::Turn(word.to_owned()))?;
                cube = cube.turned(turn);
            }
            return Ok(cube);
        }
        let mut faces: [Option<Vec<char>>; 6] = Default::default();
        let mut current = None;
        for word in words {
            let stickers = match word.split_once(':') {
                Some((label, rest)) => {
                    let mut letters = label.chars();
                    let face = letters
                        .next()
                        .filter(|_| letters.next().is_none())
                        .and_then(Face::of_letter)
                        .ok_or_else(|| PuzzleError::FaceLabel(label.to_owned()))?;
                    if faces[face.index()].is_some() {
                        return Err(PuzzleError::FaceTwice(face.letter()));
                    }
                    faces[face.index()] = Some(Vec::new());
                    current = Some(face);
                    rest
                }
                None => word,
            };
            let face = current.ok_or_else(|| PuzzleError::FaceLabel(word.to_owned()))?;
            for colour in stickers.chars() {
                if !colour.is_ascii_alphanumeric() {
                    return Err(PuzzleError::Colour(colour));
                }
                if let Some(list) = &mut faces[face.index()] {
                    list.push(colour);
                }
            }
        }
        let mut read = Vec::with_capacity(6);
        for (face, stickers) in FACES.into_iter().zip(faces) {
            read.push(stickers.ok_or(PuzzleError::FaceMissing(face.letter()))?);
        }
        let n = match read[0].len() {
            4 => 2,
            9 => 3,
            other => return Err(PuzzleError::FaceSize('U', other)),
        };
        for (face, stickers) in FACES.into_iter().zip(&read) {
            if stickers.len() != n * n {
                return Err(PuzzleError::FaceSize(face.letter(), stickers.len()));
            }
        }
        let mut colours: Vec<char> = read.iter().flatten().copied().collect();
        colours.sort_unstable();
        let even = colours
            .chunks(n * n)
            .all(|group| group.iter().all(|c| *c == group[0]));
        colours.dedup();
        if colours.len() != 6 || !even {
            return Err(PuzzleError::Colours(n * n));
        }
        let mut faces = read.into_iter();
        Ok(Self {
            n,
            faces: std::array::from_fn(|_| faces.next().unwrap_or_default()),
        })
    }

    /// The position as the specification's `Start`: a record of the
    /// faces, each a tuple of one-letter strings.
    #[must_use]
    pub fn tla(&self) -> String {
        let fields: Vec<String> = FACES
            .iter()
            .zip(&self.faces)
            .map(|(face, stickers)| {
                let colours: Vec<String> = stickers.iter().map(|c| format!("\"{c}\"")).collect();
                format!("    {} |-> <<{}>>", face.variable(), colours.join(", "))
            })
            .collect();
        format!("[\n{}\n]", fields.join(",\n"))
    }
}

impl fmt::Display for Cube {
    /// The form [`Cube::parse`] reads, a face a line.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (face, stickers) in FACES.iter().zip(&self.faces) {
            let rows: Vec<String> = stickers
                .chunks(self.n)
                .map(|row| row.iter().collect())
                .collect();
            writeln!(f, "{}: {}", face.letter(), rows.join(" "))?;
        }
        Ok(())
    }
}

/// The specification's module name for a cube of size `n`.
#[must_use]
pub fn spec_name(n: usize) -> String {
    format!("Cube{n}")
}

/// The generated model's module name.
pub const MODULE: &str = "CubePuzzle";

/// One action of the specification: each face that changes as a tuple of
/// the stickers it takes, the rest unchanged.
fn action(n: usize, turn: Turn) -> String {
    let sources = turn.sources(n);
    let mut conjuncts = Vec::new();
    let mut unchanged = Vec::new();
    for (face, stickers) in FACES.into_iter().zip(&sources) {
        if stickers.iter().enumerate().all(|(i, s)| *s == (face, i)) {
            unchanged.push(face.variable());
            continue;
        }
        let taken: Vec<String> = stickers
            .iter()
            .map(|(from, i)| format!("{}[{}]", from.variable(), i + 1))
            .collect();
        conjuncts.push(format!("{}' = <<{}>>", face.variable(), taken.join(", ")));
    }
    if !unchanged.is_empty() {
        conjuncts.push(match unchanged.as_slice() {
            [one] => format!("UNCHANGED {one}"),
            many => format!("UNCHANGED <<{}>>", many.join(", ")),
        });
    }
    let mut out = format!("{} ==\n", turn.action());
    for conjunct in conjuncts {
        let _ = writeln!(out, "    /\\ {conjunct}");
    }
    out
}

/// The specification of a cube of size `n` (`examples/cube/Cube2.tla` and
/// `Cube3.tla` are this text, kept in the repository to be read).
#[must_use]
pub fn spec(n: usize) -> String {
    let turns = turns(n);
    let name = spec_name(n);
    let variables: Vec<&str> = FACES.iter().map(|f| f.variable()).collect();
    let list = |pick: &dyn Fn(&Turn) -> bool| -> String {
        turns
            .iter()
            .filter(|t| pick(t))
            .map(|t| format!("    \\/ {}", t.action()))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut out = String::new();
    let dashes = "-".repeat(31);
    let _ = writeln!(out, "{dashes} MODULE {name} {dashes}");
    let comment = format!(
        "A {n} x {n} x {n} cube as a state machine. A state is the six faces, each a \
         tuple of {} stickers read row by row as seen from outside (Up with Front \
         below it, Down with Front above it, the others upright). A step turns one \
         face's layer. Asked to show that the cube is never solved, a model checker \
         answers with a shortest sequence of turns that solves it. Printed by \
         `kripke-puzzle cube --print-spec {n}` from the cube's geometry; \
         docs/tutorials/cube.md explains it.",
        n * n
    );
    let mut line = String::new();
    for word in comment.split(' ') {
        if line.len() + word.len() + 1 > 70 {
            let _ = writeln!(out, "(* {line:<70} *)");
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    let _ = writeln!(out, "(* {line:<70} *)\n");
    let _ = writeln!(
        out,
        "CONSTANT Start  \\* the position to solve: a record of the six faces\n"
    );
    let _ = writeln!(out, "VARIABLES {}\n", variables.join(", "));
    let _ = writeln!(out, "Init ==");
    for v in &variables {
        let _ = writeln!(out, "    /\\ {v} = Start.{v}");
    }
    out.push('\n');
    if n == 2 {
        out.push_str(
            "\\* Only Up, Right and Front turn. Without centres nothing says which way\n\
             \\* up the cube is, and turning Down is turning Up and the whole cube, so\n\
             \\* these three reach every position; the corner they never move (down,\n\
             \\* back, left) holds the cube still.\n\n",
        );
    }
    for turn in &turns {
        out.push_str(&action(n, *turn));
        out.push('\n');
    }
    let _ = writeln!(
        out,
        "\\* Any turn is one step: a solution's length counts half turns as one.\nNext ==\n{}\n",
        list(&|_| true)
    );
    let _ = writeln!(
        out,
        "\\* Quarter turns only: a half turn is two steps.\nNextQuarter ==\n{}\n",
        list(&|t| t.quarters != 2)
    );
    out.push_str("Uniform(face) == \\A i \\in DOMAIN face : face[i] = face[1]\n\n");
    let solved: Vec<String> = variables.iter().map(|v| format!("Uniform({v})")).collect();
    let _ = writeln!(out, "Solved ==\n    /\\ {}\n", solved.join("\n    /\\ "));
    out.push_str(
        "\\* \"The cube is never solved.\" Its violation is a behavior that solves it,\n\
         \\* and breadth-first search gives a shortest one.\n\
         Unsolved == ~Solved\n",
    );
    let _ = writeln!(
        out,
        "{}",
        "=".repeat(out.lines().next().map_or(77, str::len))
    );
    out
}

/// The generated module: the position to solve.
#[must_use]
pub fn module(cube: &Cube) -> String {
    format!(
        "---- MODULE {MODULE} ----\n\
         \\* Generated by kripke-puzzle from a position's text.\n\
         EXTENDS {}\n\n\
         PuzzleStart == {}\n\
         ====\n",
        spec_name(cube.n),
        cube.tla()
    )
}

/// How turns are counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    /// Any turn of a face is one (`Next`).
    Face,
    /// A quarter turn is one, a half turn two (`NextQuarter`).
    Quarter,
}

/// The model's configuration: with the invariant that the cube is never
/// solved, or with none, to count the positions.
#[must_use]
pub fn config(metric: Metric, solve: bool) -> String {
    let next = match metric {
        Metric::Face => "Next",
        Metric::Quarter => "NextQuarter",
    };
    let invariant = if solve { "INVARIANT Unsolved\n" } else { "" };
    format!("CONSTANT Start <- PuzzleStart\nINIT Init\nNEXT {next}\n{invariant}")
}

#[cfg(test)]
#[path = "cube_tests.rs"]
mod cube_tests;
