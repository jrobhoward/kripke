//! The `tests/specs` models, explored with kripke-eval and compared with
//! TLC's results for them (TLC 2026.02.28, one worker, 2026-11-22).

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

mod common;

use common::{Explored, explore, fixture};
use kripke_eval::{BindError, EvalError};
use kripke_value::{Bump, Value};

#[test]
fn explore____counter____gives_tlc_counts() {
    let (model, config) = fixture("Counter");

    let got = explore(&model, &config, true).unwrap();

    // TLC: 5 states generated, 4 distinct states found, depth 4.
    assert_eq!(
        got,
        Explored {
            initial: 1,
            distinct: 4,
            generated: 5,
            depth: 4,
            violation: None
        }
    );
}

#[test]
fn explore____constant_subexpressions_kept____gives_tlc_counts() {
    let (model, config) = fixture("Folded");

    let got = explore(&model, &config, true).unwrap();

    // TLC: 5 states generated, 4 distinct states found, depth 4, no error:
    // the sets kept are the ones evaluated, and what is of `x` or of a
    // bound variable is evaluated in each state.
    assert_eq!(
        got,
        Explored {
            initial: 1,
            distinct: 4,
            generated: 5,
            depth: 4,
            violation: None
        }
    );
}

#[test]
fn explore____shapes_without_deadlock____gives_tlc_counts() {
    let (model, config) = fixture("Shapes");

    let got = explore(&model, &config, false).unwrap();

    // TLC -deadlock: 4 initial, 108 states generated, 48 distinct states
    // found, depth 5.
    assert_eq!(
        got,
        Explored {
            initial: 4,
            distinct: 48,
            generated: 108,
            depth: 5,
            violation: None
        }
    );
}

#[test]
fn explore____shapes____reaches_tlc_deadlock() {
    let (model, config) = fixture("Shapes");

    let got = explore(&model, &config, true).unwrap();

    assert_eq!(got.violation.as_deref(), Some("deadlock"));
}

#[test]
fn init_states____counter____is_x_equals_zero() {
    let (model, config) = fixture("Counter");
    let behavior = model.behavior(&config).unwrap();

    let mut states = Vec::new();
    model
        .init_states(&behavior.init, &Bump::new(), &mut |s| {
            states.push(model.show_state(s));
            Ok(())
        })
        .unwrap();

    assert_eq!(states, ["x = 0"]);
}

#[test]
fn next_states____counter_at_n____wraps_to_zero() {
    let (model, config) = fixture("Counter");
    let behavior = model.behavior(&config).unwrap();
    let at_n = [Value::Int(3)];

    let mut states = Vec::new();
    model
        .next_states(behavior.next.unwrap(), &at_n, &Bump::new(), &mut |s| {
            states.push(model.show_state(s));
            Ok(())
        })
        .unwrap();

    assert_eq!(states, ["x = 0"]);
}

#[test]
fn behavior____counter_spec____splits_init_next_and_fairness() {
    let (model, config) = fixture("Counter");

    let got = model.behavior(&config).unwrap();

    assert_eq!(got.init.len(), 1);
    assert_eq!(model.spec().show(got.next.unwrap()).to_string(), "Next");
    assert_eq!(model.spec().show(got.vars.unwrap()).to_string(), "x");
    assert_eq!(got.fairness.len(), 1);
}

#[test]
fn new____constant_without_value____is_refused() {
    let xml = std::fs::read_to_string(
        common::repo().join("crates/kripke-sany/tests/fixtures/Counter.xml"),
    )
    .unwrap();
    let spec = kripke_sany::from_xml(&xml).unwrap();
    let config = kripke_cfg::parse("SPECIFICATION Spec\n").unwrap();

    let got = kripke_eval::Model::new(spec, &config);

    assert!(matches!(got, Err(EvalError::Config(BindError::Unassigned(n))) if n == "N"));
}

fn counter_with(config: &str) -> Result<kripke_eval::Model, EvalError> {
    let xml = std::fs::read_to_string(
        common::repo().join("crates/kripke-sany/tests/fixtures/Counter.xml"),
    )
    .unwrap();
    let spec = kripke_sany::from_xml(&xml).unwrap();
    kripke_eval::Model::new(spec, &kripke_cfg::parse(config).unwrap())
}

#[test]
fn new____value_for_an_unknown_name____is_ignored_as_in_tlc() {
    let got = counter_with("SPECIFICATION Spec\nCONSTANT N = 3 M = 4\n");

    assert!(got.is_ok());
}

#[test]
fn new____unknown_name_replaced____is_refused_as_in_tlc() {
    let got = counter_with("SPECIFICATION Spec\nCONSTANT N = 3 M <- Spec\n");

    assert!(
        matches!(got, Err(EvalError::Config(BindError::NotInSpecification { name, .. })) if name == "M")
    );
}

#[test]
fn explore____counter_with_type_error____reports_evaluation_error() {
    let xml = std::fs::read_to_string(
        common::repo().join("crates/kripke-sany/tests/fixtures/Counter.xml"),
    )
    .unwrap();
    let spec = kripke_sany::from_xml(&xml).unwrap();
    let config =
        kripke_cfg::parse("SPECIFICATION Spec\nCONSTANT N = \"three\"\nINVARIANT TypeOK\n")
            .unwrap();
    let model = kripke_eval::Model::new(spec, &config).unwrap();

    let got = explore(&model, &config, true);

    assert!(matches!(got, Err(EvalError::Eval { .. })), "{got:?}");
}

#[test]
fn explore____walk____gives_tlc_counts() {
    let (model, config) = fixture("Walk");

    let got = explore(&model, &config, false).unwrap();

    // TLC -deadlock: 3 initial, 8871 states generated, 1323 distinct
    // states found, depth 13. A LET definition cached across applications
    // gives fewer distinct states; guards evaluated rather than walked
    // give fewer generated.
    assert_eq!(
        got,
        Explored {
            initial: 3,
            distinct: 1323,
            generated: 8871,
            depth: 13,
            violation: None
        }
    );
}
