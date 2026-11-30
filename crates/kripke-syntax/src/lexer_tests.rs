#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

use super::{LexError, Tok, lex};

fn kinds(src: &str) -> Vec<Tok> {
    lex(&format!("---- MODULE M ----\n{src}\n====\n"))
        .unwrap()
        .into_iter()
        .map(|t| t.kind)
        .filter(|k| !matches!(k, Tok::Dashes | Tok::End))
        .filter(|k| *k != Tok::Keyword("MODULE") && *k != Tok::Ident("M".to_owned()))
        .collect()
}

fn id(s: &str) -> Tok {
    Tok::Ident(s.to_owned())
}

#[test]
fn lex____text_around_the_module____is_skipped() {
    let got = lex("notes\n---- MODULE M ----\nx == 1\n==== after\n").unwrap();

    assert_eq!(got.first().map(|t| &t.kind), Some(&Tok::Dashes));
    assert_eq!(got.last().map(|t| &t.kind), Some(&Tok::End));
    assert_eq!((got[0].line, got[0].col), (2, 1));
}

#[test]
fn lex____no_module____is_refused() {
    assert_eq!(lex("x == 1"), Err(LexError::NoModule));
}

#[test]
fn lex____comments____are_skipped_nested_too() {
    let got = kinds("x (* a (* nested *) comment *) == 1 \\* to the end\ny");

    assert_eq!(
        got,
        [id("x"), Tok::Op("=="), Tok::Number("1".into()), id("y")]
    );
}

#[test]
fn lex____operators____are_the_longest_that_match() {
    let got = kinds("a /\\ b \\/ c => d <=> e |-> f ~> g -+-> h ... i");

    let ops: Vec<&Tok> = got.iter().filter(|t| matches!(t, Tok::Op(_))).collect();
    assert_eq!(
        ops,
        [
            &Tok::Op("/\\"),
            &Tok::Op("\\/"),
            &Tok::Op("=>"),
            &Tok::Op("<=>"),
            &Tok::Op("|->"),
            &Tok::Op("~>"),
            &Tok::Op("-+->"),
            &Tok::Op("...")
        ]
    );
}

#[test]
fn lex____backslash_words_and_numbers____are_told_apart() {
    let got = kinds("x \\in S \\cup T \\o U \\o17 \\b101 \\hFF S \\ T");

    assert!(got.contains(&Tok::Op("\\in")));
    assert!(got.contains(&Tok::Op("\\cup")));
    assert!(got.contains(&Tok::Op("\\o")));
    assert!(got.contains(&Tok::Number("\\o17".into())));
    assert!(got.contains(&Tok::Number("\\b101".into())));
    assert!(got.contains(&Tok::Number("\\hFF".into())));
    assert!(got.contains(&Tok::Op("\\")));
}

#[test]
fn lex____fairness_and_subscripts____are_split_as_sany_does() {
    let got = kinds("WF_vars(A) /\\ [][Next]_<<x, y>> /\\ <<A>>_v");

    assert_eq!(got[0], Tok::Keyword("WF_"));
    assert_eq!(got[1], id("vars"));
    assert!(got.contains(&Tok::Op("]_")));
    assert!(got.contains(&Tok::Op(">>_")));
    assert!(got.contains(&Tok::Op("[]")));
}

#[test]
fn lex____numbers_and_ranges____are_told_apart() {
    let got = kinds("1..5 1.5 42");

    assert_eq!(
        got,
        [
            Tok::Number("1".into()),
            Tok::Op(".."),
            Tok::Number("5".into()),
            Tok::Number("1.5".into()),
            Tok::Number("42".into())
        ]
    );
}

#[test]
fn lex____strings____have_their_escapes_read() {
    let got = kinds("\"a\\\"b\\\\c\\n\"");

    assert_eq!(got, [Tok::Str("a\"b\\c\n".into())]);
}

#[test]
fn lex____proof_steps____are_one_token() {
    let got = kinds("<1>2. QED <*> OBVIOUS");

    assert_eq!(got[0], Tok::Step("<1>2".into()));
    assert!(got.contains(&Tok::Step("<*>".into())));
    assert!(got.contains(&Tok::Keyword("QED")));
}

#[test]
fn lex____columns____are_kept_for_junction_lists() {
    let got = lex("---- MODULE M ----\nA ==\n  /\\ x\n  /\\ y\n====\n").unwrap();

    let junctions: Vec<(u32, u32)> = got
        .iter()
        .filter(|t| t.kind == Tok::Op("/\\"))
        .map(|t| (t.line, t.col))
        .collect();
    assert_eq!(junctions, [(3, 3), (4, 3)]);
}

#[test]
fn lex____an_unclosed_string____is_refused_where_it_starts() {
    let got = lex("---- MODULE M ----\nx == \"open\n====\n");

    assert_eq!(got, Err(LexError::String { line: 2, col: 6 }));
}

/// Every `.tla` file under `dir`.
fn modules(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        if path.is_dir() {
            modules(&path, out);
        } else if path.extension().is_some_and(|x| x == "tla") {
            out.push(path);
        }
    }
}

#[test]
fn lex____every_module_of_the_corpora____lexes() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut dirs = vec![root.join("tests/specs")];
    // The examples' checkout, and directories of the reader's own
    // specifications, separated as in `PATH`.
    if let Ok(d) = std::env::var("KRIPKE_CORPUS_EXAMPLES") {
        dirs.push(PathBuf::from(d));
    }
    if let Some(other) = std::env::var_os("KRIPKE_CORPUS_OTHER") {
        dirs.extend(std::env::split_paths(&other));
    }
    let mut files = Vec::new();
    for d in &dirs {
        modules(d, &mut files);
    }
    let failed: Vec<String> = files
        .iter()
        .filter_map(|f| {
            let text = fs::read_to_string(f).ok()?;
            match lex(&text) {
                Ok(_) | Err(LexError::NoModule) => None,
                Err(e) => Some(format!("{}: {e}", f.display())),
            }
        })
        .collect();

    assert!(
        failed.is_empty(),
        "{} of {} failed:\n{}",
        failed.len(),
        files.len(),
        failed.join("\n")
    );
}

/// A small deterministic generator (xorshift64*), for inputs no test
/// writes by hand.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[(self.next() % from.len() as u64) as usize]
    }
}

/// Pieces of TLA+, well and badly formed, for the generator.
const PIECES: &[&str] = &[
    "x",
    "Next",
    "a_1",
    "\\A",
    "\\in",
    "/\\",
    "\\/",
    "=>",
    "|->",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    "<<",
    ">>",
    ",",
    ":",
    "==",
    "=",
    "'",
    "42",
    "1.5",
    "\\b101",
    "\\h1F",
    "\"s\"",
    "\"a\\\"b\"",
    "(* c *)",
    "(* (* nested *) *)",
    "\\* to the end\n",
    "LET",
    "IN",
    "IF",
    "THEN",
    "ELSE",
    "<1>2",
    "<*>",
    "----",
    "\n",
    " ",
    "  ",
    "\t",
    "\"open",
    "(* open",
    "\\q",
    "\u{2200}",
    "@",
    "~>",
    "[]",
    "<>",
    "WF_",
    "SF_",
    "EXCEPT",
    "!",
    ".",
    "..",
    "\\o",
    "#",
    "%",
];

#[test]
fn lex____any_sequence_of_pieces____never_panics_and_places_names_where_they_are() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let sources: Vec<String> = (0..2000)
        .map(|_| {
            let n = rng.next() % 40;
            let body: String = (0..n)
                .map(|_| rng.pick(PIECES))
                .collect::<Vec<_>>()
                .join(" ");
            format!("---- MODULE M ----\n{body}\n====\n")
        })
        .collect();

    let lexed: Vec<_> = sources.iter().map(|s| lex(s)).collect();

    for (src, got) in sources.iter().zip(&lexed) {
        let Ok(tokens) = got else { continue };
        let lines: Vec<Vec<char>> = src.lines().map(|l| l.chars().collect()).collect();
        let mut at = (0, 0);
        for t in tokens {
            assert!((t.line, t.col) > at, "tokens out of order in {src:?}");
            at = (t.line, t.col);
            if let Tok::Ident(name) = &t.kind {
                // The character at the token's column, a tab counting to
                // the next multiple of eight, as SANY counts it.
                let line = &lines[t.line as usize - 1];
                let mut width = 0;
                let index = line
                    .iter()
                    .position(|&c| {
                        let here = width + 1 == t.col as usize;
                        width = if c == '\t' {
                            width + 8 - width % 8
                        } else {
                            width + 1
                        };
                        here
                    })
                    .unwrap_or(line.len());
                let from: String = line[index..].iter().collect();
                assert!(
                    from.starts_with(name.as_str()),
                    "{name} not at {}:{} of {src:?}",
                    t.line,
                    t.col
                );
            }
        }
    }
}

#[test]
fn lex____any_bytes____never_panics() {
    let mut rng = Rng(0x0123_4567_89ab_cdef);
    let sources: Vec<String> = (0..2000)
        .map(|_| {
            let n = rng.next() % 64;
            let bytes: Vec<u8> = (0..n).map(|_| (rng.next() % 128) as u8).collect();
            format!(
                "---- MODULE M ----\n{}\n====\n",
                String::from_utf8_lossy(&bytes)
            )
        })
        .collect();

    let lexed: usize = sources.iter().map(|s| usize::from(lex(s).is_ok())).sum();

    assert!(lexed <= sources.len());
}

#[test]
fn lex____unicode_operators____read_as_their_ascii_forms() {
    let mut differ = Vec::new();

    for (unicode, ascii) in super::UNICODE_OPERATORS {
        if kinds(&format!("a {unicode} b")) != kinds(&format!("a {ascii} b")) {
            differ.push(*unicode);
        }
    }

    assert!(differ.is_empty(), "{differ:?}");
}

#[test]
fn lex____blackboard_letters____are_names_as_in_sany() {
    let got = kinds("x ∈ ℕ ∧ y ∈ ℤ");

    assert_eq!(
        got,
        [
            id("x"),
            Tok::Op("\\in"),
            id("ℕ"),
            Tok::Op("/\\"),
            id("y"),
            Tok::Op("\\in"),
            id("ℤ")
        ]
    );
}

#[test]
fn lex____unicode_with_no_operator____is_refused_where_it_is() {
    let got = lex("---- MODULE M ----\nx == a ☃ b\n====\n");

    assert!(
        matches!(&got, Err(LexError::Unexpected { text, line: 2, col: 8 }) if text == "☃"),
        "{got:?}"
    );
}

#[test]
fn lex____backslash_mod____is_refused_as_sany_refuses_it() {
    let got = lex("---- MODULE M ----\nu \\mod v == u\n====\n");

    assert!(got.is_err(), "{got:?}");
}
