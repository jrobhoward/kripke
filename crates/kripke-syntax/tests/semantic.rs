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

const REDECLARED: &str = "---- MODULE R ----
EXTENDS Naturals
VARIABLE x
D == 1
D == 2
A == CHOOSE x \\in {1} : TRUE
B(p, p) == 1
C == \\A y, y \\in {1} : TRUE
E == LET x == 1 IN x
G == \\E Nat \\in {1} : TRUE
====
";

#[test]
fn lower____names_declared_twice____are_reported_as_sany_does() {
    let got = lowered(REDECLARED).unwrap_err().to_string();

    // SANY of TLC 2026.02.28: errors in order of place, then its warning.
    let multiply = |name: &str, at: &str| {
        format!(
            "Multiply-defined symbol '{name}': this definition or declaration conflicts \nwith the one at {at}."
        )
    };
    let want = [
        (
            "line 5, col 1 to line 5, col 6 of module R",
            "Operator D already defined or declared.".to_owned(),
        ),
        (
            "line 6, col 13 to line 6, col 13 of module R",
            multiply("x", "line 3, col 10 to line 3, col 10 of module R"),
        ),
        (
            "line 7, col 6 to line 7, col 6 of module R",
            multiply("p", "line 7, col 3 to line 7, col 3 of module R"),
        ),
        (
            "line 8, col 12 to line 8, col 12 of module R",
            multiply("y", "line 8, col 9 to line 8, col 9 of module R"),
        ),
        (
            "line 9, col 10 to line 9, col 15 of module R",
            "Operator x already defined or declared.".to_owned(),
        ),
        (
            "line 9, col 10 to line 9, col 15 of module R",
            multiply("x", "line 3, col 10 to line 3, col 10 of module R"),
        ),
        (
            "line 10, col 9 to line 10, col 11 of module R",
            multiply(
                "Nat",
                "line 14, col 1 to line 14, col 16 of module Naturals",
            ),
        ),
    ];
    let mut report = format!("Semantic errors:\n\n*** Errors: {}\n\n", want.len());
    for (at, message) in want {
        report.push_str(&format!("{at}\n\n{message}\n\n\n"));
    }
    report.push_str("*** Warnings: 1\n\nline 5, col 1 to line 5, col 6 of module R\n\nMultiple declarations or definitions for symbol D.  \nThis duplicates the one at line 4, col 1 to line 4, col 6 of module R.\n\n\n\n");
    assert_eq!(got, report);
}

#[test]
fn lower____a_let_definition_s_own_name_in_its_body____is_not_declared_yet() {
    let source = "---- MODULE S ----
A == LET x == CHOOSE x \\in {1} : TRUE IN x
B == \\E y \\in {1} : TRUE
y == 2
====
";

    let got = lowered(source);

    assert!(got.is_ok(), "{got:?}");
}

#[test]
fn lower____a_variable_declared_twice____is_a_warning_and_one_variable() {
    let source = "---- MODULE T ----
VARIABLES y, x
VARIABLE x
====
";
    let root = parse(source).unwrap();
    let mut load = |name: &str| standard_module(name).and_then(|t| parse(t).ok());

    let (spec, warnings) = kripke_syntax::lower_warned(&root, &mut load).unwrap();

    // SANY of TLC 2026.02.28: the warning, and TLC goes on.
    let root = spec.module(spec.root);
    assert_eq!(root.variables.len(), 2);
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        warnings[0].message,
        "Multiple declarations or definitions for symbol x.  \nThis duplicates the one at line 2, col 14 to line 2, col 14 of module T."
    );
}

/// Each error's line, first and last column, and message, through
/// SANY's report.
fn reported(source: &str) -> Vec<String> {
    match lowered(source) {
        Err(LowerError::Semantic(errors)) => errors
            .into_iter()
            .map(|e| {
                let at = e.at.unwrap();
                format!(
                    "{}:{}-{} {}",
                    at.begin_line, at.begin_column, at.end_column, e.message
                )
            })
            .collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn lower____records_and_recursive_declarations____are_checked_as_sany_does() {
    let source = "---- MODULE Q ----
EXTENDS Naturals
RECURSIVE R(_)
A == [a |-> 1, b |-> 2, a |-> 3]
B == [a : {1}, a : {2}]
====
";

    let got = reported(source);

    // SANY of TLC 2026.02.28: the declaration not defined last, found at
    // the module's end.
    assert_eq!(
        got,
        [
            "4:25-25 Non-unique fields in constructor.",
            "5:16-16 Non-unique fields in constructor.",
            "3:11-14 Symbol R declared in RECURSIVE statement but not defined.",
        ]
    );
}

#[test]
fn lower____an_assumption_above_constants____is_a_level_error_as_in_sany() {
    let source = "---- MODULE Q2 ----
VARIABLE x
ASSUME x = 1
====
";

    let got = reported(source);

    assert_eq!(
        got,
        ["3:1-12 Level error: assumptions must be level 0 (Constant), \nbut this one has level 1."]
    );
}

#[test]
fn lower____operator_arguments_not_as_the_parameters_take____are_reported_as_sany_does() {
    let source = "---- MODULE O ----
EXTENDS Naturals
F(G(_)) == G(1)
H(a, b) == a
V(v) == v
A == F(1)
B == F(H)
C == F(LAMBDA a, b : a)
D == V(H)
====
";

    let got = reported(source);

    let should = |line: u32, last: u32| {
        format!(
            "{line}:6-{last} Argument number 1 to operator 'F' \nshould be a 1-parameter operator."
        )
    };
    assert_eq!(
        got,
        [
            "6:8-8 An expression appears as argument number 1 (counting from 1) to operator 'F', in a position an operator is required.".to_owned(),
            should(6, 9),
            "7:8-8 Expected arity 1 but found operator of arity 2.".to_owned(),
            should(7, 9),
            "8:6-6 Lambda expression with arity 2 used as argument 1 of operator `F', \nbut an operator of arity 1 is required.".to_owned(),
            should(8, 23),
            "9:8-8 The operator H requires 2 arguments.".to_owned(),
        ]
    );
}

#[test]
fn lower____compound_names_that_name_nothing____are_reported_as_sany_does() {
    let source = "---- MODULE P ----
VARIABLE x
D == 1
A == x!y
B == Undef(1)!y
C == D!q
====
";

    let got = reported(source);

    assert_eq!(
        got,
        [
            "4:6-6 Cannot take subexpression of `x'.",
            "5:15-15 Unknown operator: `y'.",
            "6:8-8 Cannot find label `q'.",
        ]
    );
}

#[test]
fn lower____names_used_above_their_declaration____are_unknown_as_in_sany() {
    let source = "---- MODULE Order ----
EXTENDS Naturals
Room == x + 12
VARIABLE x
A == B + 1
B == 2
RECURSIVE F(_)
G == F(1)
F(n) == IF n = 0 THEN 0 ELSE F(n - 1)
====
";

    let got = reported(source);

    // SANY of TLC 2026.02.28: a name is declared where it is written; a
    // RECURSIVE statement declares one before its definition.
    assert_eq!(
        got,
        [
            "3:9-9 Unknown operator: `x'.",
            "5:6-6 Unknown operator: `B'."
        ]
    );
}
