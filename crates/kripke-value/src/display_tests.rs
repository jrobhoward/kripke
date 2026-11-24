#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use crate::symbol::Symbols;
use crate::test_support::{vfunction, vlazy, vrecord, vset, vtuple};
use crate::value::BOOLEAN;
use crate::value::{LazySet, Value};

#[test]
fn show____state_values____print_as_tlc_prints_them() {
    let mut symbols = Symbols::new();
    let (a, b) = (
        Value::model(&mut symbols, "A"),
        Value::model(&mut symbols, "B"),
    );
    let epoch = vfunction(vec![(a, Value::Int(1)), (b, Value::Int(1))]).unwrap();
    let mode = Value::string(&mut symbols, "sync");
    let (kind, e) = (symbols.intern("kind"), symbols.intern("e"));
    let msg = vrecord(vec![(e, Value::Int(2)), (kind, mode)]).unwrap();
    let q = vtuple(vec![a, b]);

    let got = [
        epoch.show(&symbols).to_string(),
        msg.show(&symbols).to_string(),
        q.show(&symbols).to_string(),
        vtuple(vec![]).show(&symbols).to_string(),
        vset(vec![b, a]).unwrap().show(&symbols).to_string(),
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
    let functions = vlazy(LazySet::Functions {
        domain: Value::Interval(1, 2),
        range: BOOLEAN,
    });

    let got = [
        functions.show(&symbols).to_string(),
        vlazy(LazySet::Nat).show(&symbols).to_string(),
    ];

    assert_eq!(got, ["[1..2 -> {FALSE, TRUE}]", "Nat"]);
}
