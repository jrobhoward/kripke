#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

use super::{Limits, R, parse, parse_with};
use crate::ast::{Expr, ExprKind, Module, Span, Unit};
use crate::error::{LexError, ParseError};

fn module(body: &str) -> Module {
    parse(&format!("---- MODULE M ----\n{body}\n====\n")).unwrap()
}

/// The body of the module's one definition.
fn body_expr(text: &str) -> Expr {
    let m = module(&format!("D ==\n{text}"));
    match m.units.into_iter().next() {
        Some(Unit::Definition(d)) => d.body,
        other => panic!("not a definition: {other:?}"),
    }
}

fn body(text: &str) -> ExprKind {
    body_expr(text).kind
}

/// An expression's shape, spans aside: `(op operands...)`.
fn sx(e: &Expr) -> String {
    let all = |es: &[Expr]| es.iter().map(sx).collect::<Vec<_>>().join(" ");
    match &e.kind {
        ExprKind::Name(segs) => segs
            .iter()
            .map(|(n, args)| {
                if args.is_empty() {
                    n.clone()
                } else {
                    format!("{n}({})", all(args))
                }
            })
            .collect::<Vec<_>>()
            .join("!"),
        ExprKind::Num(n) => n.clone(),
        ExprKind::Infix(op, _, a, b) => format!("({op} {} {})", sx(a), sx(b)),
        ExprKind::Prefix(op, _, a) => format!("({op} {})", sx(a)),
        ExprKind::Postfix(op, _, a) => format!("({op} {})", sx(a)),
        ExprKind::Junction(and, items) => {
            format!("({} {})", if *and { "/\\*" } else { "\\/*" }, all(items))
        }
        other => format!("{other:?}"),
    }
}

#[test]
fn parse____precedence____binds_tighter_operators_first() {
    let got = body_expr("a + b * c = d /\\ e");

    assert_eq!(sx(&got), "(/\\ (= (+ a (* b c)) d) e)");
}

#[test]
fn parse____infix_and_postfix_operators_applied_as_prefix_ones____are_their_applications() {
    let got = body_expr("+(a, b) * 2 = ^+(c) /\\ -.(d) < -(e)");

    assert_eq!(sx(&got), "(/\\ (= (* (+ a b) 2) (^+ c)) (< (- d) (- e)))");
}

#[test]
fn parse____infix_operator_applied_to_one_argument____is_refused() {
    let got = parse("---- MODULE M ----\nD == +(a)\n====\n");

    assert!(got.is_err());
}

#[test]
fn parse____operator_synonym_through_an_instance____has_its_canonical_name() {
    let got = body_expr("F!<=(4, 6)");

    assert_eq!(sx(&got), "F!\\leq(4 6)");
}

#[test]
fn parse____junction_lists____end_at_their_column() {
    let got = body_expr("  /\\ a\n  /\\ \\/ b\n     \\/ c\n  /\\ d");

    assert_eq!(sx(&got), "(/\\* a (\\/* b c) d)");
}

#[test]
fn parse____a_list_then_an_operator_left_of_it____applies_to_the_list() {
    let got = body_expr("    /\\ a\n    /\\ b\n  => c");

    assert_eq!(sx(&got), "(=> (/\\* a b) c)");
}

#[test]
fn parse____quantifier_bodies____extend_to_the_right() {
    let got = body("\\A x \\in S : x > 0 /\\ x < 9");

    let ExprKind::Quant("\\A", bounds, b) = got else {
        panic!("{got:?}")
    };
    assert_eq!(bounds[0].names, ["x"]);
    assert_eq!(sx(&b), "(/\\ (> x 0) (< x 9))");
}

#[test]
fn parse____brackets____are_told_apart() {
    assert!(matches!(body("[x \\in S |-> x]"), ExprKind::Function(..)));
    assert!(matches!(body("[a |-> 1, b |-> 2]"), ExprKind::Record(_)));
    assert!(matches!(body("[a : S]"), ExprKind::RecordSet(_)));
    assert!(matches!(body("[S -> T]"), ExprKind::FunctionSet(..)));
    assert!(matches!(
        body("[f EXCEPT ![1] = @ + 1, !.a = 2]"),
        ExprKind::Except(..)
    ));
    assert!(matches!(
        body("[][Next]_vars"),
        ExprKind::Prefix("[]", _, _)
    ));
    assert!(matches!(
        body("<<A>>_<<x, y>>"),
        ExprKind::Subscript(true, ..)
    ));
}

#[test]
fn parse____sets____are_told_apart() {
    assert!(matches!(
        body("{x \\in S : x > 1}"),
        ExprKind::SetFilter(..)
    ));
    assert!(matches!(body("{x + 1 : x \\in S}"), ExprKind::SetMap(..)));
    assert!(matches!(body("{1, 2}"), ExprKind::SetEnum(ref e) if e.len() == 2));
    assert!(matches!(body("{x \\in S}"), ExprKind::SetEnum(ref e) if e.len() == 1));
}

#[test]
fn parse____fairness_and_primes____read_their_subscripts() {
    let got = body("WF_vars(Next) /\\ x' = x");

    let ExprKind::Infix("/\\", _, wf, eq) = got else {
        panic!("{got:?}")
    };
    assert!(matches!(wf.kind, ExprKind::Fairness(false, ..)));
    assert_eq!(sx(&eq), "(= (' x) x)");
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
            Unit::Theorem(..) => "theorem",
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
fn parse____operators_whose_ranges_overlap____are_refused_as_sany_refuses_them() {
    // Each refused by SANY 2026.02.28 with `Precedence conflict between
    // ops A in block ... and B.`
    let cases = [
        ("a = b = c", "=", "="),
        ("a = b \\in c", "=", "\\in"),
        ("a + b ++ c", "+", "++"),
        ("a # b /= c", "/=", "/="),
        ("a \\cdot b + c", "\\cdot", "+"),
        ("a + b \\cdot c", "+", "\\cdot"),
        ("a \\/ b /\\ c", "\\/", "/\\"),
        ("a => b => c", "=>", "=>"),
        ("a \\X b * c", "\\times", "*"),
        ("a * b \\X c", "*", "\\times"),
        ("a * -b", "*", "-."),
        ("a ^ -b", "^", "-."),
        // A prefix operator's range is SANY's, 10 to 13 for these three.
        ("DOMAIN f + g", "DOMAIN", "+"),
        ("SUBSET s \\X t", "SUBSET", "\\times"),
        ("UNION s \\o t", "UNION", "\\o"),
        ("-a \\X b", "-.", "\\times"),
        ("UNCHANGED x = y", "UNCHANGED", "="),
    ];

    for (text, first, second) in cases {
        let got = parse(&format!("---- MODULE M ----\nD == {text}\n====\n"));

        let want = format!("Precedence conflict between ops {first} and {second}.");
        assert!(
            matches!(&got, Err(ParseError::Syntax { message, line: 2, .. }) if *message == want),
            "{text}: {got:?}"
        );
    }
}

#[test]
fn parse____prefix_operator_before_one_apart____reads_as_sany_reads_it() {
    // Accepted by SANY 2026.02.28: the infix operator below the prefix
    // one's range ends its operand, one above it is inside.
    let cases = [
        "DOMAIN f \\cup g",
        "DOMAIN f .. g",
        "SUBSET s ^ t",
        "-a + b",
        "~a = b",
        "UNCHANGED x /\\ y",
    ];

    for text in cases {
        let got = parse(&format!("---- MODULE M ----\nD == {text}\n====\n"));

        assert!(got.is_ok(), "{text}: {got:?}");
    }
}

#[test]
fn parse____associative_operators_and_apart_ranges____are_read_as_sany_reads_them() {
    let cases = [
        ("a + b + c", "(+ (+ a b) c)"),
        ("a \\cup b \\union c", "(\\union (\\cup a b) c)"),
        ("a /\\ b \\land c", "(\\land (/\\ a b) c)"),
        ("a - b + c", "(+ (- a b) c)"),
        ("a + -b", "(+ a (- b))"),
        ("a - -b", "(- a (- b))"),
        ("a ^ ~b", "(^ a (~ b))"),
        ("SUBSET a \\cup b", "(\\cup (SUBSET a) b)"),
        ("a = b /\\ c = d", "(/\\ (= a b) (= c d))"),
        ("a < b + c * d ^ e", "(< a (+ b (* c (^ d e))))"),
    ];

    for (text, want) in cases {
        assert_eq!(sx(&body_expr(text)), want, "{text}");
    }
}

#[test]
fn parse____a_missing_operand____is_refused_where_it_is() {
    let got = parse("---- MODULE M ----\nx == 1 +\n====\n");

    assert!(
        matches!(got, Err(ParseError::Syntax { line: 3, .. })),
        "{got:?}"
    );
}

#[test]
fn parse____nesting_past_the_limit____is_refused_not_overflowed() {
    let deep = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
    let long = format!("1{}", " + 1".repeat(20_000));

    let deep = parse(&format!("---- MODULE M ----\nx == {deep}\n====\n"));
    let long = parse(&format!("---- MODULE M ----\nx == {long}\n====\n"));

    let modules = format!(
        "{}{}",
        "---- MODULE M ----\n".repeat(5000),
        "====\n".repeat(5000)
    );
    let modules = parse(&modules);

    assert!(matches!(deep, Err(ParseError::Syntax { .. })), "{deep:?}");
    assert!(matches!(long, Err(ParseError::Syntax { .. })), "{long:?}");
    assert!(
        matches!(modules, Err(ParseError::Syntax { .. })),
        "{modules:?}"
    );
}

#[test]
fn parse_with____limits_given____decide_what_is_read() {
    let limits = Limits {
        nest: 10,
        height: 20,
    };
    let module = |body: &str| format!("---- MODULE M ----\nx == {body}\n====\n");
    let nested = |n: usize| module(&format!("{}1{}", "(".repeat(n), ")".repeat(n)));
    let summed = |n: usize| module(&format!("1{}", " + 1".repeat(n)));

    let within = (
        parse_with(&nested(8), limits),
        parse_with(&summed(15), limits),
    );
    let past = (
        parse_with(&nested(12), limits),
        parse_with(&summed(25), limits),
    );

    assert!(within.0.is_ok() && within.1.is_ok(), "{within:?}");
    let message = |r: R<Module>| r.unwrap_err().to_string();
    assert!(message(past.0).contains("expressions nested more than 10 deep"));
    assert!(message(past.1).contains("an expression more than 20 operators high"));
}

#[test]
fn parse____tabs_before_a_list_and_its_continuation____count_to_multiples_of_eight() {
    // One tab puts the list's `/\\` at column 9; four tabs put the rest of
    // its first item at column 33, inside the item, as SANY reads it. With
    // a tab counted as one column the rest would be left of the list and
    // end it.
    let source = "---- MODULE M ----\nP ==\n\t/\\ 1 =\n\t\t\t\t1\n\t/\\ TRUE\n====\n";

    let module = parse(source).unwrap();

    let Unit::Definition(d) = &module.units[0] else {
        panic!("expected a definition, got {:?}", module.units[0]);
    };
    let ExprKind::Junction(_, items) = &d.body.kind else {
        panic!("expected a list, got {:?}", d.body.kind);
    };
    assert_eq!(items.len(), 2);
    assert_eq!((d.body.span.col, items[1].span.col), (9, 12));
}

#[test]
fn parse____nesting_within_the_limit____is_read() {
    let deep = format!("{}1{}", "(".repeat(120), ")".repeat(120));
    let long = format!("1{}", " + 1".repeat(5_000));

    let deep = parse(&format!("---- MODULE M ----\nx == {deep}\n====\n"));
    let long = parse(&format!("---- MODULE M ----\nx == {long}\n====\n"));

    assert!(deep.is_ok(), "{deep:?}");
    assert!(long.is_ok());
}

#[test]
fn parse____spans____run_from_the_first_token_to_the_last() {
    let got = body_expr("  /\\ x' = [y EXCEPT ![1] = 2]\n  /\\ z");

    let ExprKind::Junction(true, items) = &got.kind else {
        panic!("{got:?}")
    };
    let span = |line, col, end_line, end_col| Span {
        line,
        col,
        end_line,
        end_col,
    };
    assert_eq!(got.span, span(3, 3, 4, 6));
    assert_eq!(items[0].span, span(3, 6, 3, 29));
    assert_eq!(items[1].span, span(4, 6, 4, 6));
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
