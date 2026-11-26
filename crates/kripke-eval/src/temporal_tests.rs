#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::Path;

use super::Live;
use crate::{EvalError, Model};

/// `tests/specs/Temporal.tla`, through its SANY export.
fn model() -> Model {
    let xml = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../kripke-sany/tests/fixtures/Temporal.xml"),
    )
    .unwrap();
    let spec = kripke_sany::from_xml(&xml).unwrap();
    Model::new(spec, &kripke_cfg::parse("").unwrap()).unwrap()
}

/// A formula's shape: its predicates as TLA+, `TRUE` and `FALSE` the empty
/// conjunction and disjunction.
fn shape(f: &Live<'_>) -> String {
    let join = |parts: &[Live<'_>], op: &str, empty: &str| {
        if parts.is_empty() {
            empty.to_owned()
        } else {
            format!("({})", parts.iter().map(shape).collect::<Vec<_>>().join(op))
        }
    };
    match f {
        Live::Pred(p) => format!("{{{}}}", p.text),
        Live::Not(x) => format!("~{}", shape(x)),
        Live::And(parts) => join(parts, " /\\ ", "TRUE"),
        Live::Or(parts) => join(parts, " \\/ ", "FALSE"),
        Live::Always(x) => format!("[]{}", shape(x)),
        Live::Eventually(x) => format!("<>{}", shape(x)),
    }
}

/// The expansion of definition `name` of the model.
fn expanded(model: &Model, name: &str) -> Result<String, EvalError> {
    let spec = model.spec();
    let id = spec
        .module(spec.root)
        .defs
        .iter()
        .copied()
        .find(|&d| spec.def(d).name == name)
        .unwrap();
    model.temporal(&spec.def(id).body).map(|f| shape(&f))
}

#[test]
fn temporal____each_form____expands_as_tlc_reads_it() {
    let model = model();
    let cases = [
        ("LeadsTo", "[](~{x = 0} \\/ <>{x = 2})"),
        ("EachEventually", "(<>{x = i} /\\ <>{x = i})"),
        ("NoneEventually", "FALSE"),
        ("ConstantIf", "[]{x < 3}"),
        ("ConstantImplies", "TRUE"),
        ("Mixed", "([]<>{x = 0} /\\ <>[]{x /= 1})"),
        ("Let", "<>{Two}"),
    ];

    let got: Vec<(&str, String)> = cases
        .iter()
        .map(|(name, _)| (*name, expanded(&model, name).unwrap()))
        .collect();

    for ((name, shape), (_, expected)) in got.iter().zip(&cases) {
        assert_eq!(shape, expected, "{name}");
    }
}

#[test]
fn temporal____fairness____expands_to_enabled_and_angle_predicates() {
    let model = model();

    let weak = expanded(&model, "Weak").unwrap();
    let strong = expanded(&model, "Strong").unwrap();

    assert!(
        weak.starts_with("[]<>(~{") && weak.contains(" \\/ {"),
        "{weak}"
    );
    assert!(
        strong.starts_with("(<>[]~{") && strong.contains(" \\/ []<>{"),
        "{strong}"
    );
}

#[test]
fn temporal____equivalence____is_both_implications() {
    let model = model();

    let got = expanded(&model, "Same").unwrap();

    assert!(
        got.contains("<>{x = 2}") && got.contains("[]{x < 3}"),
        "{got}"
    );
}

#[test]
fn temporal____temporal_existential____is_refused_by_name() {
    let model = model();

    let got = expanded(&model, "Hidden");

    assert!(matches!(got, Err(EvalError::Unsupported { .. })), "{got:?}");
}
