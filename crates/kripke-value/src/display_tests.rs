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
        Value::EMPTY_RECORD.show(&symbols).to_string(),
        Value::Interval(3, 1).show(&symbols).to_string(),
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
            "[]",
            "{}",
            "{A, B}",
            "TRUE",
        ]
    );
}

#[test]
fn show____lazy_sets____are_listed_as_tlc_lists_them_or_written() {
    let symbols = Symbols::new();
    let functions = vlazy(LazySet::Functions {
        domain: Value::Interval(1, 2),
        range: BOOLEAN,
    });

    let got = [
        functions.show(&symbols).to_string(),
        vlazy(LazySet::Nat).show(&symbols).to_string(),
    ];

    assert_eq!(
        got,
        [
            "{<<FALSE, FALSE>>, <<FALSE, TRUE>>, <<TRUE, FALSE>>, <<TRUE, TRUE>>}",
            "Nat"
        ]
    );
}

#[test]
fn show____record_with_a_key_that_is_not_a_name____prints_as_a_function() {
    let mut symbols = Symbols::new();
    let (k, spaced, digits) = (
        symbols.intern("k"),
        symbols.intern("a b"),
        symbols.intern("12"),
    );
    let names = vrecord(vec![
        (k, Value::Int(1)),
        (symbols.intern("_x1"), Value::Int(2)),
    ])
    .unwrap();
    let mixed = vrecord(vec![(k, Value::Int(3)), (spaced, Value::Int(1))]).unwrap();
    let number = vrecord(vec![(digits, Value::Int(4))]).unwrap();

    let got = [names, mixed, number].map(|v| v.show(&symbols).to_string());

    assert_eq!(
        got,
        [
            "[k |-> 1, _x1 |-> 2]",
            "(\"k\" :> 3 @@ \"a b\" :> 1)",
            "(\"12\" :> 4)",
        ]
    );
}

#[test]
fn show____string_with_escapes____prints_them_escaped_as_tlc() {
    let mut symbols = Symbols::new();
    let s = Value::string(&mut symbols, "q\"b\\n\nt\tr\rf\u{c}");

    let got = s.show(&symbols).to_string();

    assert_eq!(got, "\"q\\\"b\\\\n\\nt\\tr\\rf\\f\"");
}

#[test]
fn show____every_set_kept_as_a_description____prints_as_tlc_prints_it() {
    let mut symbols = Symbols::new();
    let f = symbols.intern("f");
    let one = vset(vec![Value::Int(1)]).unwrap();
    let two = vset(vec![Value::Int(1), Value::Int(2)]).unwrap();
    let nat = vlazy(LazySet::Nat);
    let fields: &'static [_] = Box::leak(Box::new([(f, one)]));
    let sets: &'static [_] = Box::leak(Box::new([one, two]));
    let wide: &'static [_] =
        Box::leak(Box::new([Value::Interval(1, 100), Value::Interval(1, 100)]));
    let wide_fields: &'static [_] = Box::leak(Box::new([(f, Value::Interval(1, 3000))]));
    // Listed where TLC lists it (a set of functions, records or tuples
    // below 2000 elements, a `SUBSET` of fewer than 7, any other set that
    // can be listed), written where it is infinite or at the bound, as TLC
    // writes it (probed against TLC 2026.02.28).
    let cases = [
        (nat, "Nat"),
        (vlazy(LazySet::Int), "Int"),
        (vlazy(LazySet::Strings), "STRING"),
        (vlazy(LazySet::Seq(one)), "Seq({1})"),
        (vlazy(LazySet::Subset(two)), "{{}, {1}, {2}, {1, 2}}"),
        (
            vlazy(LazySet::Subset(Value::Interval(1, 11))),
            "SUBSET (1..11)",
        ),
        (
            vlazy(LazySet::Subset(Value::Interval(1, 7))),
            "SUBSET (1..7)",
        ),
        (
            vlazy(LazySet::KSubset {
                k: 2,
                base: Value::Interval(1, 7),
            }),
            "SUBSET (1..7)",
        ),
        (vlazy(LazySet::Records(wide_fields)), "[f: 1..3000]"),
        (vlazy(LazySet::Product(wide)), "(1..100 \\X 1..100)"),
        (
            vlazy(LazySet::Functions {
                domain: one,
                range: two,
            }),
            "{<<1>>, <<2>>}",
        ),
        (vlazy(LazySet::Records(fields)), "{[f |-> 1]}"),
        (vlazy(LazySet::Product(sets)), "{<<1, 1>>, <<1, 2>>}"),
        (vlazy(LazySet::Cup(nat, one)), "(Nat \\cup {1})"),
        (vlazy(LazySet::Cap(nat, one)), "{1}"),
        (vlazy(LazySet::Diff(nat, one)), "(Nat \\ {1})"),
        (
            vlazy(LazySet::Union(vset(vec![one, two]).unwrap())),
            "{1, 2}",
        ),
        (vlazy(LazySet::Unkept), "{x \\in ... : ...}"),
    ];

    for (value, expected) in cases {
        assert_eq!(value.show(&symbols).to_string(), expected);
    }
}

#[test]
fn printable____sets_tlc_cannot_list_or_count____are_errors() {
    let nat = vlazy(LazySet::Nat);
    let one = vset(vec![Value::Int(1)]).unwrap();
    let cases = [
        vlazy(LazySet::Cup(nat, one)),
        vlazy(LazySet::Diff(nat, one)),
        vlazy(LazySet::Subset(vlazy(LazySet::Strings))),
        vlazy(LazySet::KSubset { k: 2, base: nat }),
        vlazy(LazySet::Functions {
            domain: nat,
            range: one,
        }),
        vlazy(LazySet::Unkept),
        vset(vec![vlazy(LazySet::Cup(nat, one))]).unwrap(),
        vtuple(vec![
            Value::Int(1),
            vlazy(LazySet::Seq(vlazy(LazySet::Diff(nat, one)))),
        ]),
    ];

    let got: Vec<bool> = cases.iter().map(|v| v.printable().is_err()).collect();

    assert_eq!(got, vec![true; cases.len()]);
}

#[test]
fn printable____sets_tlc_prints____are_accepted() {
    let nat = vlazy(LazySet::Nat);
    let one = vset(vec![Value::Int(1)]).unwrap();
    let cases = [
        nat,
        vlazy(LazySet::Seq(nat)),
        vlazy(LazySet::Cap(nat, one)),
        vlazy(LazySet::Subset(Value::Interval(1, 40))),
        vlazy(LazySet::Functions {
            domain: Value::Interval(1, 20),
            range: Value::Interval(1, 20),
        }),
        vtuple(vec![one, vlazy(LazySet::Subset(one))]),
    ];

    let got: Vec<bool> = cases.iter().map(|v| v.printable().is_ok()).collect();

    assert_eq!(got, vec![true; cases.len()]);
}

#[test]
fn show____function_over_other_values____prints_each_pair() {
    let symbols = Symbols::new();
    let f = vfunction(vec![
        (Value::Int(3), Value::Bool(true)),
        (Value::Int(5), Value::Bool(false)),
    ])
    .unwrap();

    assert_eq!(f.show(&symbols).to_string(), "(3 :> TRUE @@ 5 :> FALSE)");
}
