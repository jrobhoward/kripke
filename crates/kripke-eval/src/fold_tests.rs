#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::Path;

use kripke_ir::{Arg, Expr, ExprKind};

use crate::Model;

fn model(name: &str) -> Model {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let xml =
        std::fs::read_to_string(repo.join(format!("crates/kripke-sany/tests/fixtures/{name}.xml")))
            .unwrap();
    let config = kripke_cfg::read(&repo.join(format!("tests/specs/{name}.cfg"))).unwrap();
    Model::new(kripke_sany::from_xml(&xml).unwrap(), &config).unwrap()
}

/// The expressions under `e` that `model` keeps, as TLA+, into `out`.
fn kept(model: &Model, e: &Expr, out: &mut Vec<String>) {
    if model.folded.slot(e).is_some() {
        out.push(model.spec().show(e).to_string());
    }
    match &e.kind {
        ExprKind::Apply { args, bounds, .. } => {
            for arg in args {
                if let Arg::Expr(x) = arg {
                    kept(model, x, out);
                }
            }
            for bound in bounds {
                if let Some(domain) = &bound.domain {
                    kept(model, domain, out);
                }
            }
        }
        ExprKind::Let { body, .. }
        | ExprKind::Label { body, .. }
        | ExprKind::SubstIn { body, .. } => {
            kept(model, body, out);
        }
        _ => {}
    }
}

/// The expressions `model` keeps in the root module's definition `name`.
fn kept_in(model: &Model, name: &str) -> Vec<String> {
    let def = model.def(name).unwrap();
    let mut out = Vec::new();
    kept(model, &model.spec().def(def).body, &mut out);
    out
}

#[test]
fn of____constant_subexpressions____the_largest_closed_ones_are_kept() {
    let model = model("Folded");

    let got = (kept_in(&model, "Next"), kept_in(&model, "TypeOK"));

    assert_eq!(got.0, ["{0, 1, 2}"]);
    // Not `[i \in 1..2 |-> x]` (a function over its domain, of a
    // variable), nor `x + i` and `{i + 20}` (of a bound variable), nor the
    // quantifier around them; its domain, and each closed operand, is.
    assert_eq!(
        got.1,
        [
            "0 .. (N + 2)",
            "1 .. 2",
            "[1 .. 2 -> 0 .. (N + 2)]",
            "0 .. 9",
            "1 .. 2",
            "Cardinality({\"a\", \"b\"} \\union {\"c\"}) = 3",
        ]
    );
}

#[test]
fn of____a_function_over_a_set_that_cannot_be_listed____is_not_kept() {
    let model = model("Folded");

    let got = kept_in(&model, "Twice");

    assert_eq!(got, Vec::<String>::new());
}

#[test]
fn of____expressions_of_variables____are_not_kept_whatever_their_level_says() {
    // SANY's export gives `2 * x` level 0 in a definition it has not
    // level-checked as an expression.
    let model = model("Aliased");

    let got = kept_in(&model, "Show");

    assert_eq!(got, Vec::<String>::new());
    assert_eq!(model.folded.len(), 0);
}
