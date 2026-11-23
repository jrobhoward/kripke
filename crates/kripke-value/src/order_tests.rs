#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::cmp::Ordering;

use proptest::prelude::*;

use super::{tlc_cmp, tlc_eq, try_sort};
use crate::error::ValueError;
use crate::symbol::{Symbol, Symbols};
use crate::value::{LazySet, Value};

fn int(n: i32) -> Value {
    Value::Int(n)
}

fn set(elements: Vec<Value>) -> Value {
    Value::set(elements).unwrap()
}

#[test]
fn tlc_cmp____strings____compare_by_intern_order_not_text() {
    let mut symbols = Symbols::new();
    let standby = Value::string(&mut symbols, "Standby");
    let primary = Value::string(&mut symbols, "Primary");

    let got = tlc_cmp(&standby, &primary).unwrap();

    assert_eq!(got, Ordering::Less);
}

#[test]
fn tlc_cmp____untyped_model_value____is_below_other_kinds() {
    let mut symbols = Symbols::new();
    let a = Value::model(&mut symbols, "A");

    let got = [
        tlc_cmp(&a, &int(0)).unwrap(),
        tlc_cmp(&set(vec![]), &a).unwrap(),
    ];

    assert_eq!(got, [Ordering::Less, Ordering::Greater]);
}

#[test]
fn tlc_cmp____typed_model_values____compare_only_with_their_type() {
    let mut symbols = Symbols::new();
    let (ax, ay, bx) = (
        Value::model(&mut symbols, "A_x"),
        Value::model(&mut symbols, "A_y"),
        Value::model(&mut symbols, "B_x"),
    );
    let untyped = Value::model(&mut symbols, "C");

    assert_eq!(tlc_cmp(&ax, &ay).unwrap(), Ordering::Less);
    assert_eq!(tlc_cmp(&ax, &untyped).unwrap(), Ordering::Less);
    assert!(tlc_cmp(&ax, &bx).is_err());
    assert!(tlc_cmp(&ax, &int(1)).is_err());
}

#[test]
fn tlc_cmp____different_kinds____are_an_error() {
    let mut symbols = Symbols::new();
    let s = Value::string(&mut symbols, "a");

    let got = tlc_cmp(&int(1), &s);

    assert_eq!(
        got,
        Err(ValueError::Incomparable {
            left: "integer",
            right: "string"
        })
    );
}

#[test]
fn tlc_eq____integer_and_string____is_an_error_as_in_tlc() {
    let mut symbols = Symbols::new();
    let s = Value::string(&mut symbols, "1");

    let got = tlc_eq(&int(1), &s);

    assert!(got.is_err());
}

#[test]
fn tlc_eq____untyped_model_value_and_integer____is_false() {
    let mut symbols = Symbols::new();
    let a = Value::model(&mut symbols, "A");

    let got = (tlc_eq(&a, &int(1)).unwrap(), tlc_eq(&int(1), &a).unwrap());

    assert_eq!(got, (false, false));
}

#[test]
fn tlc_cmp____sets____compare_by_size_first() {
    let small = set(vec![int(9)]);
    let large = set(vec![int(1), int(2)]);

    let got = tlc_cmp(&small, &large).unwrap();

    assert_eq!(got, Ordering::Less);
}

#[test]
fn tlc_cmp____interval_and_set____compare_as_sets() {
    let interval = Value::Interval(1, 3);
    let enumerated = set(vec![int(3), int(1), int(2)]);

    let got = (
        tlc_cmp(&interval, &enumerated).unwrap(),
        tlc_eq(&interval, &enumerated).unwrap(),
    );

    assert_eq!(got, (Ordering::Equal, true));
}

#[test]
fn tlc_cmp____empty_intervals____are_equal_whatever_their_bounds() {
    let (a, b) = (Value::Interval(5, 1), Value::Interval(9, 0));

    let got = tlc_cmp(&a, &b).unwrap();

    assert_eq!(got, Ordering::Equal);
}

#[test]
fn tlc_cmp____functions____compare_domain_size_then_domain_then_values() {
    let mut symbols = Symbols::new();
    let (a, b) = (symbols.intern("a"), symbols.intern("b"));
    let short = Value::record(vec![(b, int(0))]).unwrap();
    let ab = Value::record(vec![(a, int(9)), (b, int(9))]).unwrap();
    let ab_smaller = Value::record(vec![(a, int(1)), (b, int(9))]).unwrap();

    assert_eq!(tlc_cmp(&short, &ab).unwrap(), Ordering::Less);
    assert_eq!(tlc_cmp(&ab_smaller, &ab).unwrap(), Ordering::Less);
}

#[test]
fn tlc_cmp____tuple_and_record____is_an_error() {
    let mut symbols = Symbols::new();
    let a = symbols.intern("a");
    let record = Value::record(vec![(a, int(1))]).unwrap();
    let tuple = Value::tuple(vec![int(1)]);

    let got = tlc_cmp(&tuple, &record);

    assert!(got.is_err());
}

#[test]
fn tlc_eq____infinite_sets____equal_themselves() {
    let (nat, int_set) = (Value::lazy(LazySet::Nat), Value::lazy(LazySet::Int));

    let got = (tlc_eq(&nat, &nat).unwrap(), tlc_eq(&nat, &int_set));

    assert!(got.0);
    assert!(got.1.is_err());
}

#[test]
fn try_sort____failing_comparison____returns_the_error() {
    let items = vec![3, 1, 2];

    let got: Result<Vec<i32>, &str> = try_sort(items, |a, b| {
        if *a == 2 || *b == 2 {
            Err("no")
        } else {
            Ok(a.cmp(b))
        }
    });

    assert_eq!(got, Err("no"));
}

#[test]
fn try_sort____equal_keys____keep_their_order() {
    let items = vec![(1, 'a'), (0, 'b'), (1, 'c'), (0, 'd')];

    let got: Result<Vec<_>, ()> = try_sort(items, |a, b| Ok(a.0.cmp(&b.0)));

    assert_eq!(got.unwrap(), [(0, 'b'), (0, 'd'), (1, 'a'), (1, 'c')]);
}

/// The shapes of generated values: values of one shape are always
/// comparable, so the properties below can expect `Ok`.
#[derive(Debug, Clone)]
enum Shape {
    Int,
    Str,
    Bool,
    SetOf(Box<Shape>),
    SeqOf(Box<Shape>),
    Record(Box<Shape>, Box<Shape>),
}

fn shape() -> impl Strategy<Value = Shape> {
    let leaf = prop_oneof![Just(Shape::Int), Just(Shape::Str), Just(Shape::Bool)];
    leaf.prop_recursive(3, 12, 2, |inner| {
        prop_oneof![
            inner.clone().prop_map(|s| Shape::SetOf(Box::new(s))),
            inner.clone().prop_map(|s| Shape::SeqOf(Box::new(s))),
            (inner.clone(), inner).prop_map(|(a, b)| Shape::Record(Box::new(a), Box::new(b))),
        ]
    })
}

/// A value of `shape`; strings are symbols 0 to 3 of a table interned in
/// order, and records have fields 4 and 5.
fn value_of(shape: &Shape) -> BoxedStrategy<Value> {
    match shape {
        Shape::Int => (-3..4i32).prop_map(Value::Int).boxed(),
        Shape::Str => (0..4u32)
            .prop_map(|i| Value::Str(Symbol::from_index(i)))
            .boxed(),
        Shape::Bool => any::<bool>().prop_map(Value::Bool).boxed(),
        Shape::SetOf(s) => proptest::collection::vec(value_of(s), 0..4)
            .prop_map(|v| Value::set(v).unwrap())
            .boxed(),
        Shape::SeqOf(s) => proptest::collection::vec(value_of(s), 0..3)
            .prop_map(Value::tuple)
            .boxed(),
        Shape::Record(a, b) => (value_of(a), value_of(b))
            .prop_map(|(x, y)| {
                Value::record(vec![(Symbol::from_index(4), x), (Symbol::from_index(5), y)]).unwrap()
            })
            .boxed(),
    }
}

fn three_of_a_shape() -> impl Strategy<Value = (Value, Value, Value)> {
    shape().prop_flat_map(|s| (value_of(&s), value_of(&s), value_of(&s)))
}

proptest! {
    #[test]
    fn tlc_cmp____same_shape____is_antisymmetric((a, b, _) in three_of_a_shape()) {
        let ab = tlc_cmp(&a, &b).unwrap();

        let ba = tlc_cmp(&b, &a).unwrap();

        prop_assert_eq!(ab, ba.reverse());
    }

    #[test]
    fn tlc_cmp____same_shape____is_transitive((a, b, c) in three_of_a_shape()) {
        let mut sorted = vec![a, b, c];
        sorted = try_sort(sorted, tlc_cmp).unwrap();

        let (x, y, z) = (&sorted[0], &sorted[1], &sorted[2]);

        prop_assert_ne!(tlc_cmp(x, y).unwrap(), Ordering::Greater);
        prop_assert_ne!(tlc_cmp(y, z).unwrap(), Ordering::Greater);
        prop_assert_ne!(tlc_cmp(x, z).unwrap(), Ordering::Greater);
    }

    #[test]
    fn tlc_eq____same_shape____agrees_with_tlc_cmp((a, b, _) in three_of_a_shape()) {
        let equal = tlc_eq(&a, &b).unwrap();

        let ordering = tlc_cmp(&a, &b).unwrap();

        prop_assert_eq!(equal, ordering == Ordering::Equal);
    }
}

#[test]
fn function_sorted____pairs_in_order____equal_function_of_them() {
    let pairs = vec![
        (
            Value::tuple(vec![Value::Int(1), Value::Int(2)]),
            Value::Int(7),
        ),
        (
            Value::tuple(vec![Value::Int(2), Value::Int(1)]),
            Value::Int(8),
        ),
    ];

    let got = Value::function_sorted(pairs.clone());

    assert!(tlc_eq(&got, &Value::function(pairs).unwrap()).unwrap());
}

#[test]
fn tlc_eq____tuples_with_untyped_model_value_and_integer____are_unequal_as_in_tlc() {
    let mut symbols = Symbols::new();
    let a = Value::model(&mut symbols, "A");

    let got = tlc_eq(&Value::tuple(vec![a]), &Value::tuple(vec![int(1)]));

    assert!(!got.unwrap());
}

#[test]
fn tlc_eq____tuples_of_different_lengths____are_unequal() {
    let got = tlc_eq(
        &Value::tuple(vec![int(1)]),
        &Value::tuple(vec![int(1), int(2)]),
    );

    assert!(!got.unwrap());
}
