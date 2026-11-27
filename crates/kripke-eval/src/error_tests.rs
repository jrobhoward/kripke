#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::sync::Arc;

use kripke_ir::Loc;

use super::{EvalError, Raised};

fn loc() -> Loc {
    Loc {
        module: Arc::from("M"),
        begin_line: 5,
        begin_column: 24,
        end_line: 5,
        end_column: 45,
    }
}

#[test]
fn display____an_error_by_tlcs_evaluator_with_its_place____has_the_place_on_the_next_line() {
    let error = EvalError::raised(
        "CASE with no true guard.",
        Some(&loc()),
        Raised::EvaluatorAt,
    );

    assert_eq!(
        error.to_string(),
        "CASE with no true guard.\nline 5, col 24 to line 5, col 45 of module M"
    );
}

#[test]
fn display____other_errors____have_the_place_in_parentheses() {
    let operator = EvalError::eval("Head of the empty sequence.", Some(&loc()));
    let evaluator = EvalError::raised("Outside the domain.", Some(&loc()), Raised::Evaluator);

    assert_eq!(
        operator.to_string(),
        "Head of the empty sequence. (line 5, col 24 to line 5, col 45 of module M)"
    );
    assert_eq!(
        evaluator.to_string(),
        "Outside the domain. (line 5, col 24 to line 5, col 45 of module M)"
    );
}

#[test]
fn by_evaluator____tlcs_evaluator_and_an_unassigned_variable____not_an_operator() {
    let operator = EvalError::eval("Head of the empty sequence.", None);
    let evaluator = EvalError::raised("Outside the domain.", None, Raised::Evaluator);
    let at = EvalError::raised("No element.", None, Raised::EvaluatorAt);
    let unassigned = EvalError::Unassigned {
        variable: "y".to_owned(),
        primed: true,
        loc: None,
    };

    assert!(!operator.by_evaluator());
    assert!(evaluator.by_evaluator());
    assert!(at.by_evaluator());
    assert!(unassigned.by_evaluator());
}
