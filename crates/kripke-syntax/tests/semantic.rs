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

#[test]
fn lower____undefined_operator_symbols____are_reported_twice_as_sany_does() {
    let source = "---- MODULE W ----
EXTENDS Naturals
VARIABLE x
A == (x ++ y) ** z
B == -x
C == x^+
D == x ⊂ x
E == x %% 2
====
";

    let got = errors(source);

    // The symbol as written, then the expression; nothing inside the
    // operands of a symbol not resolved (`++`, `y`, `z`); `%%` shown as
    // SANY's format string shows it.
    let want = [
        (
            4,
            15,
            16,
            "Could not find declaration or definition of symbol '**'.",
        ),
        (4, 6, 18, "Couldn't resolve infix operator symbol `**'."),
        (
            5,
            6,
            6,
            "Could not find declaration or definition of symbol '-.'.",
        ),
        (5, 6, 7, "Couldn't resolve prefix operator symbol `-.'."),
        (
            6,
            7,
            8,
            "Could not find declaration or definition of symbol '^+'.",
        ),
        (6, 6, 8, "Couldn't resolve postfix operator symbol `^+'."),
        (
            7,
            8,
            8,
            "Could not find declaration or definition of symbol '⊂'.",
        ),
        (7, 6, 10, "Couldn't resolve infix operator symbol `⊂'."),
        (
            8,
            8,
            9,
            "Could not find declaration or definition of symbol '%'.",
        ),
        (8, 6, 11, "Couldn't resolve infix operator symbol `%'."),
    ];
    let want: Vec<(u32, u32, u32, String)> = want
        .iter()
        .map(|&(l, a, b, m)| (l, a, b, m.to_owned()))
        .collect();
    assert_eq!(got, want);
}

#[test]
fn lower____a_temporal_formula_and_an_action_under_one_connective____are_reported_as_sany_does() {
    let got = errors(
        "---- MODULE L ----
EXTENDS Naturals
VARIABLE x
G(a) == []a
A == x' = x /\\ []TRUE
B == x' = x => <>TRUE
C == x' = x /\\ G(TRUE)
D == \\/ x' = x
     \\/ []TRUE
E == IF x' = x THEN []TRUE ELSE TRUE
F == []TRUE /\\ x = 0
====
",
    );

    let want = [
        (
            5,
            6,
            21,
            "\\land has both temporal formula and action as arguments.",
        ),
        (
            6,
            6,
            21,
            "=> has both temporal formula and action as arguments.",
        ),
        (
            7,
            6,
            22,
            "\\land has both temporal formula and action as arguments.",
        ),
        (
            8,
            6,
            14,
            "Disjunction list has both temporal formula and action as arguments.",
        ),
    ];
    assert_eq!(
        got,
        want.map(|(l, b, e, m)| (l, b, e, m.to_owned())).to_vec()
    );
}

#[test]
fn lower____an_argument_above_its_operators_level____is_reported_as_sany_does() {
    let got = errors(
        "---- MODULE M ----
EXTENDS Naturals
VARIABLE x
A == x''
B == (x' = x) = ([]TRUE)
C == [x' = 1]_(x')
D == UNCHANGED x'
====
",
    );

    let want = [
        (
            4,
            6,
            8,
            "Level error in applying operator ':\nThe level of argument 1 exceeds the maximum level allowed by the operator.",
        ),
        (
            5,
            6,
            24,
            "Level error in applying operator =:\nThe level of argument 2 exceeds the maximum level allowed by the operator.",
        ),
        (
            6,
            6,
            18,
            "Level error in applying operator $SquareAct:\nThe level of argument 2 exceeds the maximum level allowed by the operator.",
        ),
    ];
    assert_eq!(
        got,
        want.map(|(l, b, e, m)| (l, b, e, m.to_owned())).to_vec()
    );
}

#[test]
fn lower____an_argument_above_what_a_definition_allows____is_reported_as_sany_does() {
    let got = errors(
        "---- MODULE M ----
EXTENDS Naturals
VARIABLE x
F(a) == (a + 1)'
G(a, b) == a' /\\ [x' = 1]_b
H(a) == LET y == a' IN y
K(a) == F(a)
E(a) == (ENABLED a)'
Q(a) == \\E y \\in a : y' = 1
T1 == F(x')
T2 == G(x, x) /\\ G(x', x) /\\ G(x, x')
T3 == H(x')
T4 == K(x')
T5 == E(x' = x) /\\ Q({x'})
====
",
    );

    // SANY 2026.02.28: a parameter limited by where its body puts it,
    // through a `LET` and another definition, not through `ENABLED` or a
    // bound's set.
    let want = [
        (
            10,
            7,
            11,
            "Level error in applying operator F:\nThe level of argument 1 exceeds the maximum level allowed by the operator.",
        ),
        (
            11,
            18,
            25,
            "Level error in applying operator G:\nThe level of argument 1 exceeds the maximum level allowed by the operator.",
        ),
        (
            11,
            30,
            37,
            "Level error in applying operator G:\nThe level of argument 2 exceeds the maximum level allowed by the operator.",
        ),
        (
            12,
            7,
            11,
            "Level error in applying operator H:\nThe level of argument 1 exceeds the maximum level allowed by the operator.",
        ),
        (
            13,
            7,
            11,
            "Level error in applying operator K:\nThe level of argument 1 exceeds the maximum level allowed by the operator.",
        ),
    ];
    assert_eq!(
        got,
        want.map(|(l, b, e, m)| (l, b, e, m.to_owned())).to_vec()
    );
}

#[test]
fn lower____an_action_under_always_or_eventually____only_as_sany_allows_it() {
    let got = errors(
        "---- MODULE N ----
EXTENDS Naturals
VARIABLE x
B == [x' = x]_x
P == [](x' = x)
Q == <>([x' = x]_x)
R == []B
S == [][x' = x]_x /\\ <><<x' = x>>_x
T == [](LET C == x' = x IN [C]_x)
====
",
    );

    let want = [
        (5, 6, 15, "[] followed by action not of form [A]_v."),
        (6, 6, 19, "<> followed by action not of form <<A>>_v."),
        (7, 6, 8, "[] followed by action not of form [A]_v."),
    ];
    assert_eq!(
        got,
        want.map(|(l, b, e, m)| (l, b, e, m.to_owned())).to_vec()
    );
}
