#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use kripke_check::LassoEnd;

use super::{Location, label_parts, lasso_json};

fn at(line: u32, column: u32, end_line: u32, end_column: u32) -> Location {
    Location {
        line,
        column,
        end_line,
        end_column,
    }
}

#[test]
fn label_parts____a_located_label____gives_action_module_and_location() {
    let cases = [
        (
            "<Next line 13, col 9 to line 13, col 39 of module Counter>",
            ("Next", "Counter", at(13, 9, 13, 39)),
        ),
        (
            "<Bump(b) line 30, col 9 to line 33, col 25 of module Shapes>",
            ("Bump(b)", "Shapes", at(30, 9, 33, 25)),
        ),
        // An argument that holds the label's own words.
        (
            "<Send(\"x line 1, col 2 to line 3, col 4 of module N\") line 5, col 6 to line 7, col 8 of module M>",
            (
                "Send(\"x line 1, col 2 to line 3, col 4 of module N\")",
                "M",
                at(5, 6, 7, 8),
            ),
        ),
    ];

    for (label, (action, module, location)) in cases {
        let got = label_parts(label);

        assert_eq!(
            got,
            (action.to_owned(), Some(module.to_owned()), Some(location)),
            "{label}"
        );
    }
}

#[test]
fn label_parts____a_label_without_a_location____is_the_action_alone() {
    let cases = [
        ("<Initial predicate>", "Initial predicate"),
        ("<Next>", "Next"),
        ("Stuttering", "Stuttering"),
        (
            "<A line x, col 1 to line 2, col 3 of module M>",
            "A line x, col 1 to line 2, col 3 of module M",
        ),
    ];

    for (label, action) in cases {
        let got = label_parts(label);

        assert_eq!(got, (action.to_owned(), None, None), "{label}");
    }
}

#[test]
fn lasso_json____back_to_a_state____names_the_state_and_the_action() {
    let end = LassoEnd::Back {
        to: 3,
        label: "<Wrap line 11, col 9 to line 11, col 38 of module Live>".to_owned(),
    };

    let got = serde_json::to_value(lasso_json(&end)).unwrap();

    assert_eq!(
        got,
        serde_json::json!({
            "stuttering": false,
            "back_to": 3,
            "label": "<Wrap line 11, col 9 to line 11, col 38 of module Live>",
            "action": "Wrap",
        })
    );
}

#[test]
fn lasso_json____stuttering____has_no_state_to_go_back_to() {
    let got = serde_json::to_value(lasso_json(&LassoEnd::Stuttering)).unwrap();

    assert_eq!(
        got,
        serde_json::json!({"stuttering": true, "back_to": null, "label": null, "action": null})
    );
}
