//! Semantic errors as SANY reports them: every one found, in order of
//! place, in SANY's words and at SANY's places (each probed against SANY
//! of TLC 2026.02.28, 2026-11-26).

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use kripke_syntax::{LowerError, parse, standard_module};

fn lowered(source: &str) -> Result<kripke_ir::Spec, LowerError> {
    let root = parse(source).unwrap();
    let mut load = |name: &str| standard_module(name).and_then(|t| parse(t).ok());
    kripke_syntax::lower(&root, &mut load)
}

/// Each error's line, first column, last column and message.
fn errors(source: &str) -> Vec<(u32, u32, u32, String)> {
    match lowered(source) {
        Err(LowerError::Semantic(errors)) => errors
            .into_iter()
            .map(|e| {
                let at = e.at.unwrap();
                (at.begin_line, at.begin_column, at.end_column, e.message)
            })
            .collect(),
        other => panic!("{other:?}"),
    }
}

const SPEC: &str = "---- MODULE U ----
EXTENDS Naturals
CONSTANT C
VARIABLE x
F(a, b) == a + b
Init == x = 0
Next == x' = F(x) + y
Other == z + G(1)
A == C(1)
B == F
====
";

#[test]
fn lower____unknown_names_and_wrong_arguments____are_all_reported_as_sany_does() {
    let got = errors(SPEC);

    let want = [
        (7, 15, 17, "The operator F requires 2 arguments."),
        (7, 21, 21, "Unknown operator: `y'."),
        (8, 10, 10, "Unknown operator: `z'."),
        (8, 14, 14, "Unknown operator: `G'."),
        (9, 7, 9, "The operator C requires 0 arguments."),
        (10, 6, 6, "The operator F requires 2 arguments."),
    ];
    let want: Vec<(u32, u32, u32, String)> = want
        .iter()
        .map(|&(l, a, b, m)| (l, a, b, m.to_owned()))
        .collect();
    assert_eq!(got, want);
}

#[test]
fn lower____semantic_errors____print_as_sanys_report() {
    let source = "---- MODULE V ----\nVARIABLE x\nInit == x = y\nNext == x' = x\n====\n";

    let got = lowered(source).unwrap_err().to_string();

    assert_eq!(
        got,
        "Semantic errors:\n\n*** Errors: 1\n\nline 3, col 13 to line 3, col 13 of module V\n\nUnknown operator: `y'.\n\n\n\n"
    );
}

#[test]
fn lower____operators_passed_as_arguments____are_not_arity_errors() {
    let source = "---- MODULE W ----
EXTENDS Naturals, Sequences
VARIABLE x
Twice(Op(_), v) == Op(Op(v))
Inc(n) == n + 1
Init == x = Twice(Inc, 0)
Next == x' = SelectSeq(<<1, 2>>, LAMBDA e : e > 1)
====
";

    let got = lowered(source);

    assert!(got.is_ok(), "{got:?}");
}
