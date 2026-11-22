#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{cardinality, contains, elements};
use crate::error::ValueError;
use crate::order::tlc_eq;
use crate::symbol::Symbols;
use crate::value::{LazySet, Value};

fn int(n: i32) -> Value {
    Value::Int(n)
}

fn set(elements: Vec<Value>) -> Value {
    Value::set(elements).unwrap()
}

#[test]
fn set____duplicates_and_order____are_normalized() {
    let given = vec![int(3), int(1), int(3), int(2)];

    let got = set(given);

    assert!(tlc_eq(&got, &set(vec![int(1), int(2), int(3)])).unwrap());
    assert_eq!(elements(&got).unwrap().len(), 3);
}

#[test]
fn set____mixed_kinds____is_refused_as_in_tlc() {
    let mut symbols = Symbols::new();
    let given = vec![int(1), Value::string(&mut symbols, "a")];

    let got = Value::set(given);

    assert!(matches!(got, Err(ValueError::Incomparable { .. })));
}

#[test]
fn cardinality____lazy_sets____multiply_out() {
    let nodes = set(vec![int(1), int(2), int(3)]);
    let roles = Value::boolean();

    let got = [
        cardinality(&Value::lazy(LazySet::Subset(nodes.clone()))).unwrap(),
        cardinality(&Value::lazy(LazySet::Functions {
            domain: nodes.clone(),
            range: roles,
        }))
        .unwrap(),
        cardinality(&Value::Interval(0, 9)).unwrap(),
        cardinality(&Value::Interval(1, 0)).unwrap(),
        cardinality(&int(1)).unwrap(),
    ];

    assert_eq!(got, [Some(8), Some(8), Some(10), Some(0), None]);
}

#[test]
fn cardinality____infinite_set____is_an_error() {
    let nat = Value::lazy(LazySet::Nat);

    let got = cardinality(&nat);

    assert_eq!(got, Err(ValueError::Infinite("Nat")));
}

#[test]
fn elements____subset____lists_subsets_in_tlc_order() {
    let subsets = Value::lazy(LazySet::Subset(set(vec![int(1), int(2)])));

    let got = elements(&subsets).unwrap().into_owned();

    let expected = [
        set(vec![]),
        set(vec![int(1)]),
        set(vec![int(2)]),
        set(vec![int(1), int(2)]),
    ];
    assert_eq!(got.len(), expected.len());
    for (g, e) in got.iter().zip(expected.iter()) {
        assert!(tlc_eq(g, e).unwrap());
    }
}

#[test]
fn elements____function_set____lists_every_function() {
    let functions = Value::lazy(LazySet::Functions {
        domain: set(vec![int(1), int(2)]),
        range: Value::boolean(),
    });

    let got = elements(&functions).unwrap();

    assert_eq!(got.len(), 4);
    // Domain 1..2: each is a tuple, the smallest <<FALSE, FALSE>>.
    assert!(tlc_eq(&got[0], &Value::tuple(vec![Value::FALSE, Value::FALSE])).unwrap());
}

#[test]
fn contains____function_set____checks_without_enumerating() {
    let mut symbols = Symbols::new();
    let (a, b) = (
        Value::model(&mut symbols, "A"),
        Value::model(&mut symbols, "B"),
    );
    let nodes = set(vec![a.clone(), b.clone()]);
    let roles = set(vec![
        Value::string(&mut symbols, "Primary"),
        Value::string(&mut symbols, "Standby"),
    ]);
    let role = Value::function(vec![
        (a.clone(), Value::string(&mut symbols, "Primary")),
        (b, Value::string(&mut symbols, "Standby")),
    ])
    .unwrap();
    let partial = Value::function(vec![(a, Value::string(&mut symbols, "Primary"))]).unwrap();
    let functions = Value::lazy(LazySet::Functions {
        domain: nodes,
        range: roles,
    });

    let got = (
        contains(&functions, &role).unwrap(),
        contains(&functions, &partial).unwrap(),
    );

    assert_eq!(got, (true, false));
}

#[test]
fn contains____nat_and_interval____check_integers() {
    let nat = Value::lazy(LazySet::Nat);

    let got = [
        contains(&nat, &int(0)).unwrap(),
        contains(&nat, &int(-1)).unwrap(),
        contains(&Value::Interval(1, 3), &int(3)).unwrap(),
        contains(&Value::Interval(1, 3), &int(4)).unwrap(),
    ];

    assert_eq!(got, [true, false, true, false]);
}

#[test]
fn contains____untyped_model_value____is_not_in_an_interval() {
    let mut symbols = Symbols::new();
    let a = Value::model(&mut symbols, "A");

    let got = contains(&Value::Interval(1, 3), &a).unwrap();

    assert!(!got);
}

#[test]
fn contains____string_in_interval____is_an_error() {
    let mut symbols = Symbols::new();
    let s = Value::string(&mut symbols, "a");

    let got = contains(&Value::Interval(1, 3), &s);

    assert!(got.is_err());
}

#[test]
fn contains____records_set____checks_fields_and_values() {
    let mut symbols = Symbols::new();
    let (kind, e) = (symbols.intern("kind"), symbols.intern("e"));
    let beat = Value::string(&mut symbols, "beat");
    let msgs = Value::lazy(LazySet::Records(
        vec![(kind, set(vec![beat.clone()])), (e, Value::Interval(0, 2))].into(),
    ));
    let msg = Value::record(vec![(e, int(1)), (kind, beat.clone())]).unwrap();
    let too_big = Value::record(vec![(e, int(3)), (kind, beat)]).unwrap();

    let got = (
        contains(&msgs, &msg).unwrap(),
        contains(&msgs, &too_big).unwrap(),
    );

    assert_eq!(got, (true, false));
}

#[test]
fn function____domain_one_to_n____is_a_tuple() {
    let pairs = vec![(int(2), int(20)), (int(1), int(10))];

    let got = Value::function(pairs).unwrap();

    assert!(matches!(&got, Value::Tuple(t) if t.len() == 2));
    assert!(tlc_eq(&got, &Value::tuple(vec![int(10), int(20)])).unwrap());
}

#[test]
fn function____string_domain____is_a_record() {
    let mut symbols = Symbols::new();
    let pairs = vec![(Value::string(&mut symbols, "a"), int(1))];

    let got = Value::function(pairs).unwrap();

    assert!(matches!(got, Value::Record(_)));
}

#[test]
fn function____empty_domain____is_the_empty_tuple() {
    let pairs = vec![];

    let got = Value::function(pairs).unwrap();

    assert!(matches!(&got, Value::Tuple(t) if t.is_empty()));
}

#[test]
fn function____argument_twice____is_refused() {
    let pairs = vec![(int(5), int(1)), (int(5), int(2))];

    let got = Value::function(pairs);

    assert!(matches!(got, Err(ValueError::DuplicateArgument)));
}

#[test]
fn record____field_twice____is_refused() {
    let mut symbols = Symbols::new();
    let a = symbols.intern("a");

    let got = Value::record(vec![(a, int(1)), (a, int(2))]);

    assert!(matches!(got, Err(ValueError::DuplicateField)));
}

#[test]
fn contains____seq____checks_each_element() {
    let seqs = Value::lazy(LazySet::Seq(Value::Interval(0, 2)));

    let got = [
        contains(&seqs, &Value::tuple(vec![])).unwrap(),
        contains(&seqs, &Value::tuple(vec![int(0), int(2)])).unwrap(),
        contains(&seqs, &Value::tuple(vec![int(3)])).unwrap(),
        contains(&seqs, &int(1)).unwrap(),
    ];

    assert_eq!(got, [true, true, false, false]);
}
