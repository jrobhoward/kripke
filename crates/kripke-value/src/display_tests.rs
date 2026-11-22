#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use crate::symbol::Symbols;
use crate::value::{LazySet, Value};

#[test]
fn show____state_values____print_as_tlc_prints_them() {
    let mut symbols = Symbols::new();
    let (a, b) = (
        Value::model(&mut symbols, "A"),
        Value::model(&mut symbols, "B"),
    );
    let epoch =
        Value::function(vec![(a.clone(), Value::Int(1)), (b.clone(), Value::Int(1))]).unwrap();
    let mode = Value::string(&mut symbols, "sync");
    let (kind, e) = (symbols.intern("kind"), symbols.intern("e"));
    let msg = Value::record(vec![(e, Value::Int(2)), (kind, mode.clone())]).unwrap();
    let q = Value::tuple(vec![a.clone(), b.clone()]);

    let got = [
        epoch.show(&symbols).to_string(),
        msg.show(&symbols).to_string(),
        q.show(&symbols).to_string(),
        Value::tuple(vec![]).show(&symbols).to_string(),
        Value::set(vec![b, a]).unwrap().show(&symbols).to_string(),
        Value::TRUE.show(&symbols).to_string(),
    ];

    assert_eq!(
        got,
        [
            "(A :> 1 @@ B :> 1)",
            "[kind |-> \"sync\", e |-> 2]",
            "<<A, B>>",
            "<<>>",
            "{A, B}",
            "TRUE",
        ]
    );
}

#[test]
fn show____lazy_sets____print_their_description() {
    let symbols = Symbols::new();
    let functions = Value::lazy(LazySet::Functions {
        domain: Value::Interval(1, 2),
        range: Value::boolean(),
    });

    let got = [
        functions.show(&symbols).to_string(),
        Value::lazy(LazySet::Nat).show(&symbols).to_string(),
    ];

    assert_eq!(got, ["[1..2 -> {FALSE, TRUE}]", "Nat"]);
}
