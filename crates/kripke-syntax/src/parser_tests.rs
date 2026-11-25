#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

use super::parse;
use crate::ast::{Expr, Module, Unit};
use crate::error::{LexError, ParseError};

fn module(body: &str) -> Module {
    parse(&format!("---- MODULE M ----\n{body}\n====\n")).unwrap()
}

/// The body of the module's one definition.
fn body(text: &str) -> Expr {
    let m = module(&format!("D ==\n{text}"));
    match m.units.into_iter().next() {
        Some(Unit::Definition(d)) => d.body,
        other => panic!("not a definition: {other:?}"),
    }
}

fn name(s: &str) -> Expr {
    Expr::Name(vec![(s.to_owned(), Vec::new())])
}

fn infix(op: &'static str, a: Expr, b: Expr) -> Expr {
    Expr::Infix(op, Box::new(a), Box::new(b))
}

#[test]
fn parse____precedence____binds_tighter_operators_first() {
    let got = body("a + b * c = d /\\ e");

    let sum = infix("+", name("a"), infix("*", name("b"), name("c")));
    assert_eq!(got, infix("/\\", infix("=", sum, name("d")), name("e")));
}

#[test]
fn parse____junction_lists____end_at_their_column() {
    let got = body("  /\\ a\n  /\\ \\/ b\n     \\/ c\n  /\\ d");

    let Expr::Junction(true, items) = got else {
        panic!("{got:?}")
    };
    assert_eq!(items.len(), 3);
    assert_eq!(items[1], Expr::Junction(false, vec![name("b"), name("c")]));
}

#[test]
fn parse____a_list_then_an_operator_left_of_it____applies_to_the_list() {
    let got = body("    /\\ a\n    /\\ b\n  => c");

    let Expr::Infix("=>", list, c) = got else {
        panic!("{got:?}")
    };
    assert!(matches!(*list, Expr::Junction(true, ref items) if items.len() == 2));
    assert_eq!(*c, name("c"));
}

#[test]
fn parse____quantifier_bodies____extend_to_the_right() {
    let got = body("\\A x \\in S : x > 0 /\\ x < 9");

    let Expr::Quant("\\A", bounds, b) = got else {
        panic!("{got:?}")
    };
    assert_eq!(bounds[0].names, ["x"]);
    assert!(matches!(*b, Expr::Infix("/\\", _, _)));
}

#[test]
fn parse____brackets____are_told_apart() {
    assert!(matches!(body("[x \\in S |-> x]"), Expr::Function(..)));
    assert!(matches!(body("[a |-> 1, b |-> 2]"), Expr::Record(_)));
    assert!(matches!(body("[a : S]"), Expr::RecordSet(_)));
    assert!(matches!(body("[S -> T]"), Expr::FunctionSet(..)));
    assert!(matches!(
        body("[f EXCEPT ![1] = @ + 1, !.a = 2]"),
        Expr::Except(..)
    ));
    assert!(matches!(body("[][Next]_vars"), Expr::Prefix("[]", _)));
    assert!(matches!(body("<<A>>_<<x, y>>"), Expr::Subscript(true, ..)));
}

#[test]
fn parse____sets____are_told_apart() {
    assert!(matches!(body("{x \\in S : x > 1}"), Expr::SetFilter(..)));
    assert!(matches!(body("{x + 1 : x \\in S}"), Expr::SetMap(..)));
    assert!(matches!(body("{1, 2}"), Expr::SetEnum(ref e) if e.len() == 2));
    assert!(matches!(body("{x \\in S}"), Expr::SetEnum(ref e) if e.len() == 1));
}

#[test]
fn parse____fairness_and_primes____read_their_subscripts() {
    let got = body("WF_vars(Next) /\\ x' = x");

    let Expr::Infix("/\\", wf, eq) = got else {
        panic!("{got:?}")
    };
    assert!(matches!(*wf, Expr::Fairness(false, ..)));
    assert!(matches!(*eq, Expr::Infix("=", ref l, _) if matches!(**l, Expr::Postfix("'", _))));
}

#[test]
fn parse____units____are_read_in_order() {
    let m = module(
        "EXTENDS Naturals\nCONSTANTS N, F(_, _)\nVARIABLE x\n\
         I == INSTANCE Other WITH a <- x\nf[n \\in Nat] == n\na ++ b == a\n\
         ASSUME N > 0\nTHEOREM T == x = x\n<1>1. TRUE\n  OBVIOUS\n<1> QED\n\
         ----\nLOCAL G(y) == LET z == y IN z",
    );

    let kinds: Vec<&str> = m
        .units
        .iter()
        .map(|u| match u {
            Unit::Constants(_) => "constants",
            Unit::Variables(_) => "variables",
            Unit::Instance(_) => "instance",
            Unit::Definition(d) if d.function.is_some() => "function",
            Unit::Definition(_) => "definition",
            Unit::Assume(..) => "assume",
            Unit::Theorem(_) => "theorem",
            Unit::Separator => "separator",
            _ => "other",
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "constants",
            "variables",
            "instance",
            "function",
            "definition",
            "assume",
            "theorem",
            "separator",
            "definition"
        ]
    );
}

#[test]
fn parse____a_missing_operand____is_refused_where_it_is() {
    let got = parse("---- MODULE M ----\nx == 1 +\n====\n");

    assert!(
        matches!(got, Err(ParseError::Syntax { line: 3, .. })),
        "{got:?}"
    );
}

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
fn parse____every_module_of_the_corpora____parses() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut dirs = vec![root.join("tests/specs")];
    for var in ["KRIPKE_CORPUS_EXAMPLES", "KRIPKE_CORPUS_BULKHEAD"] {
        if let Ok(d) = std::env::var(var) {
            dirs.push(PathBuf::from(d));
        }
    }
    let mut files = Vec::new();
    for d in &dirs {
        modules(d, &mut files);
    }
    files.sort();
    let failed: Vec<String> = files
        .iter()
        .filter_map(|f| {
            let text = fs::read_to_string(f).ok()?;
            match parse(&text) {
                Ok(_) | Err(ParseError::Lex(LexError::NoModule)) => None,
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
