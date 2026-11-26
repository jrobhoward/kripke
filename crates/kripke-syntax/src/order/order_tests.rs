#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::lexer::{Kind, tokenize};
use super::tlc_string_order;
use crate::error::OrderError;

fn position(order: &[String], text: &str) -> usize {
    order
        .iter()
        .position(|t| t == text)
        .unwrap_or_else(|| panic!("{text:?} not interned"))
}

fn no_modules(_: &str) -> Option<String> {
    None
}

const STRINGS: &str = include_str!("../../../../tests/specs/Strings.tla");

#[test]
fn tlc_string_order____strings_spec____ranks_tokens_before_literal_contents() {
    let order = tlc_string_order(STRINGS, &[], &mut no_modules).unwrap();

    let ranks = ["apple", "fruit", "zebra", "mango"].map(|t| position(&order, t));

    // `apple` is a token (a definition's name) before any literal's
    // contents are interned; the contents follow in the module's order.
    assert!(
        ranks[0] < ranks[1] && ranks[1] < ranks[2] && ranks[2] < ranks[3],
        "{ranks:?}"
    );
}

#[test]
fn tlc_string_order____configuration_values____come_first() {
    let config = vec!["Zed".to_owned(), "Alpha".to_owned()];

    let order = tlc_string_order(STRINGS, &config, &mut no_modules).unwrap();

    assert_eq!(&order[..2], ["Zed", "Alpha"]);
    assert!(position(&order, "STRING") > 1);
}

#[test]
fn tlc_string_order____literals____are_first_interned_as_written() {
    let order = tlc_string_order(STRINGS, &[], &mut no_modules).unwrap();

    let written = position(&order, "\"zebra\"");

    assert!(written < position(&order, "zebra"));
}

#[test]
fn tlc_string_order____extended_standard_module____follows_the_root() {
    let order = tlc_string_order(STRINGS, &[], &mut no_modules).unwrap();

    // TLC's own definitions (from the embedded TLC.tla) follow the root
    // module's tokens.
    assert!(position(&order, "ChoseApple") < position(&order, "PrintT"));
}

#[test]
fn tlc_string_order____missing_module____is_an_error() {
    let source = "---- MODULE M ----\nEXTENDS Nowhere\n====\n";

    let got = tlc_string_order(source, &[], &mut no_modules);

    assert_eq!(
        got,
        Err(OrderError::NotFound {
            module: "Nowhere".to_owned(),
            importer: "M".to_owned(),
        })
    );
}

#[test]
fn tlc_string_order____module_beside_the_spec____is_loaded() {
    let source = "---- MODULE M ----\nEXTENDS Helper\nX == 1\n====\n";
    let mut load = |name: &str| {
        (name == "Helper").then(|| "---- MODULE Helper ----\nHelped == 2\n====\n".to_owned())
    };

    let order = tlc_string_order(source, &[], &mut load).unwrap();

    assert!(position(&order, "X") < position(&order, "Helped"));
}

#[test]
fn tokenize____operators_comments_and_strings____read_as_sany() {
    let source = "---- MODULE M ----\n(* a (* nested *) comment *)\nX == S \\union T \\* to the end\nY == \"a\\\"b\" /\\ WF_v(A)\n====\n";

    let tokens = tokenize(source).unwrap();

    let texts: Vec<&str> = tokens.iter().map(|t| t.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "----", "MODULE", "M", "----", "X", "==", "S", "\\cup", "T", "Y", "==", "a\"b", "/\\",
            "WF_", "v", "(", "A", ")", "===="
        ]
    );
    assert_eq!(tokens[11].kind, Kind::String);
}
