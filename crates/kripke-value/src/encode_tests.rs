#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use crate::test_support::{arena, vfunction, vlazy, vset, vtuple};
use crate::value::BOOLEAN;
use proptest::prelude::*;

use super::encode;
use crate::order::tlc_eq;
use crate::symbol::Symbols;
use crate::value::{LazySet, Value};

fn bytes(value: &Value<'static>, symbols: &Symbols) -> Vec<u8> {
    let mut out = Vec::new();
    encode(value, symbols, arena(), &mut out).unwrap();
    out
}

fn int(n: i32) -> Value<'static> {
    Value::Int(n)
}

#[test]
fn encode____interval_and_enumerated_set____encode_alike() {
    let symbols = Symbols::new();
    let enumerated = vset(vec![int(1), int(2), int(3)]).unwrap();

    let got = (
        bytes(&Value::Interval(1, 3), &symbols),
        bytes(&enumerated, &symbols),
    );

    assert_eq!(got.0, got.1);
}

#[test]
fn encode____empty_record_and_empty_tuple____encode_alike() {
    let symbols = Symbols::new();

    let got = (
        bytes(&Value::EMPTY_RECORD, &symbols),
        bytes(&vtuple(vec![]), &symbols),
    );

    assert_eq!(got.0, got.1);
}

#[test]
fn encode____tuple_and_function_on_one_to_n____encode_alike() {
    let symbols = Symbols::new();
    let function = vfunction(vec![(int(1), int(7))]).unwrap();

    let got = (
        bytes(&vtuple(vec![int(7)]), &symbols),
        bytes(&function, &symbols),
    );

    assert_eq!(got.0, got.1);
}

#[test]
fn encode____lazy_set____encodes_as_its_elements() {
    let symbols = Symbols::new();
    let base = vset(vec![int(1)]).unwrap();
    let subsets = vlazy(LazySet::Subset(base));
    let listed = vset(vec![vset(vec![]).unwrap(), base]).unwrap();

    let got = (bytes(&subsets, &symbols), bytes(&listed, &symbols));

    assert_eq!(got.0, got.1);
}

#[test]
fn encode____strings____use_text_not_intern_order() {
    let mut first = Symbols::new();
    first.intern("x");
    let a_in_first = Value::string(&mut first, "a");
    let mut second = Symbols::new();
    let a_in_second = Value::string(&mut second, "a");

    let got = (bytes(&a_in_first, &first), bytes(&a_in_second, &second));

    assert_eq!(got.0, got.1);
}

#[test]
fn encode____string_and_model_value_of_one_name____differ() {
    let mut symbols = Symbols::new();
    let (s, m) = (
        Value::string(&mut symbols, "A"),
        Value::model(&mut symbols, "A"),
    );

    let got = (bytes(&s, &symbols), bytes(&m, &symbols));

    assert_ne!(got.0, got.1);
}

#[test]
fn encode____nested_lengths____tell_structures_apart() {
    let symbols = Symbols::new();
    let flat = vtuple(vec![int(1), int(2)]);
    let nested = vtuple(vec![vtuple(vec![int(1), int(2)])]);

    let got = (bytes(&flat, &symbols), bytes(&nested, &symbols));

    assert_ne!(got.0, got.1);
}

fn small_value() -> impl Strategy<Value = Value<'static>> {
    let leaf = prop_oneof![
        (-2..3i32).prop_map(Value::Int),
        any::<bool>().prop_map(Value::Bool)
    ];
    leaf.prop_recursive(3, 10, 3, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..3).prop_map(vtuple),
            proptest::collection::vec(inner, 0..3).prop_map(|v| vset(v).unwrap_or(BOOLEAN)),
        ]
    })
}

proptest! {
    #[test]
    fn encode____two_values____encode_alike_exactly_when_equal(a in small_value(), b in small_value()) {
        let symbols = Symbols::new();

        let same_bytes = bytes(&a, &symbols) == bytes(&b, &symbols);

        if let Ok(equal) = tlc_eq(&a, &b, arena()) {
            prop_assert_eq!(same_bytes, equal);
        } else {
            // Incomparable values are of different kinds, so differ.
            prop_assert!(!same_bytes);
        }
    }
}
