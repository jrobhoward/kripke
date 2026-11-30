//! Expressions evaluated as assumptions, through the binary and kripke's
//! own front end: what the standard modules' operators and the built-in
//! ones give, and the errors they give, each checked against TLC
//! 2026.02.28 when the case was written (it holds there, or TLC fails
//! evaluating it too). A model of assumptions alone has no states, so a
//! case is a few milliseconds.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::Path;
use std::process::{Command, Output};

/// Checks `module` (its text; module `name`) with an empty configuration.
fn check(name: &str, module: &str) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let spec = dir.path().join(format!("{name}.tla"));
    let cfg = dir.path().join(format!("{name}.cfg"));
    std::fs::write(&spec, module).unwrap();
    std::fs::write(&cfg, "").unwrap();
    Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(&cfg)
        .arg(&spec)
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn assumptions____true_of_the_operators____all_hold() {
    let module = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/expressions/Holds.tla"),
    )
    .unwrap();
    assert!(module.matches("\nASSUME ").count() > 80);

    let got = check("Holds", &module);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("Model checking completed. No error has been found."),
        "{text}"
    );
}

/// An expression whose evaluation fails, and a part of kripke's message.
/// TLC fails evaluating each as well, with its own words.
const FAILS: &[(&str, &str)] = &[
    // Integers
    ("1 + TRUE = 2", "expected an integer, found a boolean"),
    ("-TRUE = 1", "expected an integer, found a boolean"),
    (
        "1 < \"a\"",
        "The second argument of < should be an integer, but instead it is:\n\"a\"",
    ),
    ("1..TRUE = {}", "expected an integer, found a boolean"),
    // A function on tuples of one is not one on their components.
    (
        "[<<y>> \\in {<<1>>, <<2>>} |-> y][2] = 2",
        "Attempted to check equality of the function <<1>> with the value:\n2",
    ),
    ("2147483647 + 1 = 0", "Overflow when computing 2147483647+1"),
    (
        "(-2147483647) - 2 = 0",
        "Overflow when computing -2147483647-2",
    ),
    ("65536 * 65536 = 0", "Overflow when computing 65536*65536"),
    ("2 ^ 31 = 0", "Overflow when computing 2^31"),
    (
        "2 ^ (-1) = 0",
        "The second argument of ^ should be a natural number, but instead it is:\n-1",
    ),
    ("0 ^ 0 = 1", "0^0 is undefined"),
    ("1 \\div 0 = 0", "The second argument of \\div is 0."),
    (
        "1 % 0 = 0",
        "The second argument of % should be a positive number, but instead it is:\n0",
    ),
    (
        "1 % (-1) = 0",
        "The second argument of % should be a positive number, but instead it is:\n-1",
    ),
    // Sequences
    (
        "Head(<<>>) = 1",
        "Attempted to apply Head to the empty sequence.",
    ),
    (
        "Tail(<<>>) = <<>>",
        "Attempted to apply Tail to the empty sequence.",
    ),
    (
        "Len(3) = 1",
        "The argument of Len should be a sequence, but instead it is:\n3",
    ),
    (
        "Append(3, 1) = <<>>",
        "Evaluating an expression of the form Append(s, v) when s is not a sequence:\n3",
    ),
    (
        "<<1>> \\o 3 = <<>>",
        "Evaluating an expression of the form t \\o s when s is not a sequence:\n3",
    ),
    (
        "SubSeq(<<1, 2>>, 1, 5) = <<>>",
        "The third argument of SubSeq must be in the domain of its first argument:\n<<1, 2>>\n, but instead it is\n5",
    ),
    (
        "SubSeq(<<1, 2>>, 0, 1) = <<>>",
        "The second argument of SubSeq must be in the domain of its first argument:\n<<1, 2>>\n, but instead it is\n0",
    ),
    (
        "SelectSeq(3, LAMBDA x : TRUE) = <<>>",
        "The first argument of SelectSeq should be a sequence, but instead it is:\n3",
    ),
    (
        "SelectSeq(<<1>>, LAMBDA x : 3) = <<>>",
        "The second argument of SelectSeq should be a operator, but instead it is:\n3",
    ),
    // Sets
    (
        "Cardinality(Nat) = 0",
        "Attempted to compute cardinality of the value\nNat",
    ),
    (
        "Cardinality(3) = 0",
        "Attempted to compute cardinality of the value\n3",
    ),
    (
        "1 = \"a\"",
        "Attempted to check equality of integer 1 with non-integer:\n\"a\"",
    ),
    (
        "{1, \"a\"} = {}",
        "attempted to compare integer with string",
    ),
    (
        "3 \\in 4",
        "Attempted to check if the value:\n3\nis an element of the integer 4",
    ),
    // Membership across kinds, in the words of TLC's class of the set (TLC
    // 2026.02.28); a union tests its finite operand first, an intersection
    // lists it.
    (
        "\"a\" \\in Nat",
        "Attempted to check if the value:\n\"a\"\nis an element of Nat.",
    ),
    (
        "{1} \\in Int",
        "Attempted to check if the value:\n{1}\nis an element of Int.",
    ),
    (
        "1 \\in STRING",
        "Attempted to check if the value:\n1\nis an element of STRING.",
    ),
    (
        "1 \\in Seq({1})",
        "Attempted to check if the value:\n1\nis an element of Seq({1}).",
    ),
    (
        "1 \\in SUBSET {1}",
        "Attempted to check if the non-enumerable value\n1\nis element of\n{{}, {1}}",
    ),
    (
        "42 \\in SUBSET 42",
        "Attempted to check if the non-enumerable value\n42\nis element of\nSUBSET 42",
    ),
    (
        "1 \\in [{1} -> Nat]",
        "Attempted to check if \n1\nwhich is not a TLC function value, is in the set of \
         functions:\n[{1} -> Nat]",
    ),
    (
        "<<1>> \\in [a : {1}]",
        "Attempted to check if non-record\n<<1>>\nis in the set of records:\n{[a |-> 1]}",
    ),
    (
        "[a |-> 1] \\in {1} \\X {1}",
        "Attempted to check if non-tuple\n[a |-> 1]\nis in the set of tuples:\n{<<1, 1>>}",
    ),
    (
        "\"a\" \\in Nat \\cup {\"b\"}",
        "Attempted to check if the value:\n\"a\"\nis an element of Nat.",
    ),
    (
        "\"a\" \\in {x \\in Nat : x > 1}",
        "Cannot decide if element:\n\"a\"\n is element of:\nNat\nand satisfies the predicate \
         line 3, col 29 to line 3, col 33 of module E",
    ),
    (
        "\"a\" \\in Nat \\cap {1, 2}",
        "Attempted to check equality of integer 1 with non-integer:\n\"a\"",
    ),
    (
        "{1} \\cup 3 = {}",
        "Attempted to enumerate S \\cup T when S:\n{1}\nand T:\n3\nare not both enumerable",
    ),
    (
        "-3",
        "TLC expected a boolean value, but did not find one. line 3, col 8 to line 3, col 9 of module E",
    ),
    (
        "{1}",
        "TLC expected a boolean value, but did not find one. line 3, col 8 to line 3, col 10 of module E",
    ),
    (
        "PrintT(SUBSET <<1>>)",
        "attempted to compare set with tuple",
    ),
    // TLC tests each element's membership in a `\\subseteq`'s right side.
    (
        "{1} \\subseteq 3",
        "Attempted to check if the value:\n1\nis an element of the integer 3",
    ),
    (
        "\\E x \\in Nat \\ {1} : FALSE",
        "Attempted to enumerate S \\ T when S:\nNat\nis not enumerable.",
    ),
    (
        "\\E x \\in {1} \\cup 3 : TRUE",
        "Attempted to enumerate S \\cup T when S:\n{1}\nand T:\n3\nare not both enumerable",
    ),
    (
        "[<<1>> EXCEPT !.g = 1] = <<1>>",
        "Attempted to access tuple at a non integral index: \"g\"",
    ),
    // TLC's `RecordValue.equals`: a record against a function that is no
    // record fails whatever the sizes.
    (
        "[a |-> 1, b |-> 2] = <<1>>",
        "Attempted to check equality of record:\n[a |-> 1, b |-> 2]\nwith non-record\n<<1>>",
    ),
    (
        "IsFiniteSet(3)",
        "Attempted to check if the integer 3 is a finite set.",
    ),
    (
        "Assert(3, \"no\")",
        "The first argument of Assert evaluated to FALSE; the second argument was:\n\"no\"",
    ),
    (
        "~3",
        "Attempted to apply the operator ~ to a non-boolean\n(an integer)",
    ),
    (
        "~{1}",
        "Attempted to apply the operator ~ to a non-boolean\n(a set of the form {e1, ... ,eN})",
    ),
    (
        "TRUE /\\ 3",
        "Attempted to evaluate an expression of form P /\\ Q when Q was\nan integer.",
    ),
    (
        "3 => TRUE",
        "Attempted to evaluate an expression of form P => Q when P was\nan integer.",
    ),
    (
        "TRUE <=> 3",
        "Attempted to evaluate an expression of form P <=> Q when P or Q was not a boolean.",
    ),
    ("UNION 3 = {}", "attempted to compare set with integer"),
    (
        "SUBSET 3 = {}",
        "Attempted to compute the number of elements in the integer 3.",
    ),
    (
        "\\A x \\in 3 : TRUE",
        "TLC encountered a non-enumerable quantifier bound\n3.\n3",
    ),
    (
        "(CHOOSE x \\in Nat : x < 0) = 0",
        "Attempted to compute the value of an expression of\nform CHOOSE x \\in S: P, but S was not enumerable.",
    ),
    (
        "ToString(1) = 1",
        "Attempted to check equality of string \"1\" with non-string:\n1",
    ),
    // Functions and records
    (
        "<<1, 2>>[3] = 1",
        "Attempted to apply function:\n<<1, 2>>\nto argument 3, which is not in the domain of the function.",
    ),
    (
        "[x \\in {1, 2} |-> x][5] = 1",
        "to argument 5, which is not in the domain of the function.",
    ),
    (
        "(1 :> 2)[2] = 0",
        "to argument 2, which is not in the domain of the function.",
    ),
    (
        "3[1] = 1",
        "A non-function (an integer) was applied as a function.",
    ),
    (
        "[a |-> 1].b = 1",
        "Attempted to select nonexistent field \"b\" from the record\n[a |-> 1]",
    ),
    (
        "[alpha |-> 1000000, beta |-> 2000000, gamma |-> 3000000, delta |-> 4000000, eps |-> 5000000].zeta = 1",
        "from the record\n[ alpha |-> 1000000,\n  beta |-> 2000000,\n  gamma |-> 3000000,\n  delta |-> 4000000,\n  eps |-> 5000000 ]",
    ),
    (
        "DOMAIN 3 = {}",
        "Attempted to apply the operator DOMAIN to a non-function\n(an integer)",
    ),
    (
        "[3 EXCEPT ![1] = 2] = 3",
        "Attempted to apply EXCEPT construct to the value 3.",
    ),
    (
        "[{1000000, 2000000, 3000000, 4000000, 5000000, 6000000, 7000000, 8000000, 9000000, 10000000} EXCEPT ![1] = 2] = 3",
        "to the value { 1000000,\n  2000000,\n  3000000,\n  4000000,\n  5000000,\n  6000000,\n  7000000,\n  8000000,\n  9000000,\n  10000000 }.",
    ),
    // Logic and choice
    (
        "IF 3 THEN TRUE ELSE FALSE",
        "A non-boolean expression (an integer) was used as the condition of an IF.",
    ),
    (
        "3 /\\ TRUE",
        "Attempted to evaluate an expression of form P /\\ Q when P was\nan integer.",
    ),
    (
        "CASE 1 = 2 -> TRUE",
        "Attempted to evaluate a CASE with no conditions true.",
    ),
    (
        "(CHOOSE x \\in {1, 2} : x > 5) = 1",
        "Attempted to compute the value of an expression of form\nCHOOSE x \\in S: P, but no element of S satisfied P.",
    ),
    (
        "(CHOOSE x : x = 1) = 1",
        "TLC attempted to evaluate an unbounded CHOOSE.\nMake sure that the expression is of form \
         CHOOSE x \\in S: P(x).\nline 3, col 9 to line 3, col 24 of module E",
    ),
    // TLC
    ("TLCGet(99) = 1", "TLCGet(99) was undefined."),
    (
        "TLCSet(\"hits\", 0)",
        "The first argument of TLCSet should be a nonnegative integer, but instead it is:\n\"hits\"",
    ),
    (
        "TLCSet(-1, 0)",
        "The first argument of TLCSet should be a nonnegative integer, but instead it is:\n-1",
    ),
    (
        "Assert(FALSE, \"boom\")",
        "The first argument of Assert evaluated to FALSE; the second argument was:\n\"boom\"",
    ),
];

#[test]
fn assumption____whose_evaluation_fails____is_reported_as_tlc_reports_it() {
    for (expression, message) in FAILS {
        let module = format!(
            "---- MODULE E ----\nEXTENDS Integers, Sequences, FiniteSets, TLC\nASSUME {expression}\n====\n"
        );

        let got = check("E", &module);

        // TLC's line and exit status for an assumption it cannot evaluate,
        // whatever the error, a false Assert among them.
        let text = stdout(&got);
        let end = 7 + expression.chars().count();
        let first = format!(
            "Error: Evaluating assumption line 3, col 8 to line 3, col {end} of module E failed."
        );
        assert_eq!(got.status.code(), Some(10), "{expression}:\n{text}");
        assert!(text.contains(&first), "{expression}:\n{text}");
        assert!(text.contains(message), "{expression}:\n{text}");
        // No states: nothing was searched.
        assert!(!text.contains("states generated"), "{expression}:\n{text}");
    }
}

#[test]
fn assumption____false____is_reported_with_its_place() {
    // An EXCEPT outside the domain changes nothing, in TLC too.
    let module = "---- MODULE E ----\nEXTENDS Integers\n\
                  ASSUME [<<1, 2>> EXCEPT ![5] = 2] = <<>>\n====\n";

    let got = check("E", module);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(10), "{text}");
    assert!(
        text.contains("Error: Assumption line 3, col 8 to line 3, col 40 of module E is false."),
        "{text}"
    );
}

#[test]
fn result____an_assumption_that_fails____is_assumption_failed_in_the_json() {
    let dir = tempfile::tempdir().unwrap();
    let spec = dir.path().join("E.tla");
    let cfg = dir.path().join("E.cfg");
    let result = dir.path().join("r.json");
    std::fs::write(
        &spec,
        "---- MODULE E ----\nEXTENDS Integers\nASSUME 1 \\div 0 = 0\n====\n",
    )
    .unwrap();
    std::fs::write(&cfg, "").unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-result")
        .arg(&result)
        .arg("-config")
        .arg(&cfg)
        .arg(&spec)
        .output()
        .unwrap();

    assert_eq!(got.status.code(), Some(10));
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&result).unwrap()).unwrap();
    assert_eq!(json["verdict"], "assumption_failed");
    let name = json["name"].as_str().unwrap();
    assert!(
        name.starts_with("line 3, col 8 to line 3, col 19 of module E: "),
        "{name}"
    );
    assert!(
        name.contains("The second argument of \\div is 0."),
        "{name}"
    );
}

#[test]
fn union____empty_left_operand____is_the_right_one_as_it_is() {
    let module = "---- MODULE Unions ----\nEXTENDS TLC, Integers\n\
                  ASSUME PrintT({} \\cup (0..3))\nASSUME PrintT((0..3) \\cup {})\n====\n";

    let got = check("Unions", module);

    // TLC 2026.02.28: the interval as it is, then listed.
    let text = stdout(&got);
    assert!(text.contains("0..3\n{0, 1, 2, 3}\n"), "{text}");
}

#[test]
fn assumptions____a_let_and_a_function_applied_twice____are_evaluated_as_tlc_evaluates_them() {
    let module = "---- MODULE Lazy ----\nEXTENDS TLC, Naturals\n\
                  F[n \\in 0..2] == [x \\in 1..3 |-> IF n = 0 THEN PrintT(<<\"leaf\", x>>) ELSE F[n - 1][x]]\n\
                  ASSUME F[2][1]\n\
                  ASSUME LET y == PrintT(\"let\") IN y /\\ y /\\ y\n====\n";

    let got = check("Lazy", module);

    // TLC 2026.02.28: the one leaf asked for, the `LET` once.
    let text = stdout(&got);
    assert_eq!(text.matches("\"leaf\"").count(), 1, "{text}");
    assert_eq!(text.matches("\"let\"").count(), 1, "{text}");
}

#[test]
fn subset____of_the_empty_tuple____prints_as_tlc_lists_it() {
    let module = "---- MODULE Subsets ----\nEXTENDS TLC\nASSUME PrintT(SUBSET <<>>)\n====\n";

    let got = check("Subsets", module);

    // TLC 2026.02.28: the empty tuple listed as the empty set.
    let text = stdout(&got);
    assert!(text.contains("\n{{}}\n"), "{text}");
}
