#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use crate::test_support::{arena, vfunction, vlazy, vrecord, vset, vtuple};
use std::cmp::Ordering;

use proptest::prelude::*;

use super::{tlc_cmp, tlc_eq, try_sort};
use crate::error::ValueError;
use crate::symbol::{Symbol, Symbols};
use crate::value::{LazySet, Value};

fn int(n: i32) -> Value<'static> {
    Value::Int(n)
}

fn set(elements: Vec<Value<'static>>) -> Value<'static> {
    vset(elements).unwrap()
}

#[test]
fn tlc_eq____empty_record_and_empty_tuple____are_equal_as_in_tlc() {
    let (record, tuple) = (Value::EMPTY_RECORD, vtuple(vec![]));

    let got = (
        tlc_eq(&record, &tuple, arena()),
        tlc_eq(&tuple, &record, arena()),
        tlc_cmp(&record, &tuple, arena()),
    );

    assert_eq!(got, (Ok(true), Ok(true), Ok(Ordering::Equal)));
}

#[test]
fn tlc_cmp____strings____compare_by_intern_order_not_text() {
    let mut symbols = Symbols::new();
    let standby = Value::string(&mut symbols, "Standby");
    let primary = Value::string(&mut symbols, "Primary");

    let got = tlc_cmp(&standby, &primary, arena()).unwrap();

    assert_eq!(got, Ordering::Less);
}

#[test]
fn tlc_cmp____untyped_model_value____is_below_other_kinds() {
    let mut symbols = Symbols::new();
    let a = Value::model(&mut symbols, "A");

    let got = [
        tlc_cmp(&a, &int(0), arena()).unwrap(),
        tlc_cmp(&set(vec![]), &a, arena()).unwrap(),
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

    assert_eq!(tlc_cmp(&ax, &ay, arena()).unwrap(), Ordering::Less);
    assert_eq!(tlc_cmp(&ax, &untyped, arena()).unwrap(), Ordering::Less);
    assert!(tlc_cmp(&ax, &bx, arena()).is_err());
    assert!(tlc_cmp(&ax, &int(1), arena()).is_err());
}

#[test]
fn tlc_cmp____different_kinds____are_an_error() {
    let mut symbols = Symbols::new();
    let s = Value::string(&mut symbols, "a");

    let got = tlc_cmp(&int(1), &s, arena());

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

    let got = tlc_eq(&int(1), &s, arena());

    assert!(got.is_err());
}

#[test]
fn tlc_eq____untyped_model_value_and_integer____is_false() {
    let mut symbols = Symbols::new();
    let a = Value::model(&mut symbols, "A");

    let got = (
        tlc_eq(&a, &int(1), arena()).unwrap(),
        tlc_eq(&int(1), &a, arena()).unwrap(),
    );

    assert_eq!(got, (false, false));
}

#[test]
fn tlc_cmp____sets____compare_by_size_first() {
    let small = set(vec![int(9)]);
    let large = set(vec![int(1), int(2)]);

    let got = tlc_cmp(&small, &large, arena()).unwrap();

    assert_eq!(got, Ordering::Less);
}

#[test]
fn tlc_cmp____interval_and_set____compare_as_sets() {
    let interval = Value::Interval(1, 3);
    let enumerated = set(vec![int(3), int(1), int(2)]);

    let got = (
        tlc_cmp(&interval, &enumerated, arena()).unwrap(),
        tlc_eq(&interval, &enumerated, arena()).unwrap(),
    );

    assert_eq!(got, (Ordering::Equal, true));
}

#[test]
fn tlc_cmp____empty_intervals____are_equal_whatever_their_bounds() {
    let (a, b) = (Value::Interval(5, 1), Value::Interval(9, 0));

    let got = tlc_cmp(&a, &b, arena()).unwrap();

    assert_eq!(got, Ordering::Equal);
}

#[test]
fn tlc_cmp____functions____compare_domain_size_then_domain_then_values() {
    let mut symbols = Symbols::new();
    let (a, b) = (symbols.intern("a"), symbols.intern("b"));
    let short = vrecord(vec![(b, int(0))]).unwrap();
    let ab = vrecord(vec![(a, int(9)), (b, int(9))]).unwrap();
    let ab_smaller = vrecord(vec![(a, int(1)), (b, int(9))]).unwrap();

    assert_eq!(tlc_cmp(&short, &ab, arena()).unwrap(), Ordering::Less);
    assert_eq!(tlc_cmp(&ab_smaller, &ab, arena()).unwrap(), Ordering::Less);
}

#[test]
fn tlc_cmp____tuple_and_record____is_an_error() {
    let mut symbols = Symbols::new();
    let a = symbols.intern("a");
    let record = vrecord(vec![(a, int(1))]).unwrap();
    let tuple = vtuple(vec![int(1)]);

    let got = tlc_cmp(&tuple, &record, arena());

    assert!(got.is_err());
}

#[test]
fn tlc_eq____infinite_sets____equal_themselves() {
    let (nat, int_set) = (vlazy(LazySet::Nat), vlazy(LazySet::Int));

    let got = (
        tlc_eq(&nat, &nat, arena()).unwrap(),
        tlc_eq(&nat, &int_set, arena()),
    );

    assert!(got.0);
    assert!(got.1.is_err());
}

#[test]
fn try_sort____failing_comparison____returns_the_error() {
    let mut items = vec![3, 1, 2];

    let got: Result<(), &str> = try_sort(&mut items, |a: &i32, b: &i32| {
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
    let mut items = vec![(1, 'a'), (0, 'b'), (1, 'c'), (0, 'd')];

    let got: Result<(), ()> = try_sort(&mut items, |a: &(i32, char), b: &(i32, char)| {
        Ok(a.0.cmp(&b.0))
    });

    got.unwrap();
    assert_eq!(items, [(0, 'b'), (0, 'd'), (1, 'a'), (1, 'c')]);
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
fn value_of(shape: &Shape) -> BoxedStrategy<Value<'static>> {
    match shape {
        Shape::Int => (-3..4i32).prop_map(Value::Int).boxed(),
        Shape::Str => (0..4u32)
            .prop_map(|i| Value::Str(Symbol::from_index(i)))
            .boxed(),
        Shape::Bool => any::<bool>().prop_map(Value::Bool).boxed(),
        Shape::SetOf(s) => proptest::collection::vec(value_of(s), 0..4)
            .prop_map(|v| vset(v).unwrap())
            .boxed(),
        Shape::SeqOf(s) => proptest::collection::vec(value_of(s), 0..3)
            .prop_map(vtuple)
            .boxed(),
        Shape::Record(a, b) => (value_of(a), value_of(b))
            .prop_map(|(x, y)| {
                vrecord(vec![(Symbol::from_index(4), x), (Symbol::from_index(5), y)]).unwrap()
            })
            .boxed(),
    }
}

fn three_of_a_shape() -> impl Strategy<Value = (Value<'static>, Value<'static>, Value<'static>)> {
    shape().prop_flat_map(|s| (value_of(&s), value_of(&s), value_of(&s)))
}

proptest! {
    #[test]
    fn tlc_cmp____same_shape____is_antisymmetric((a, b, _) in three_of_a_shape()) {
        let ab = tlc_cmp(&a, &b, arena()).unwrap();

        let ba = tlc_cmp(&b, &a, arena()).unwrap();

        prop_assert_eq!(ab, ba.reverse());
    }

    #[test]
    fn tlc_cmp____same_shape____is_transitive((a, b, c) in three_of_a_shape()) {
        let mut sorted = vec![a, b, c];
        try_sort(&mut sorted, |x, y| tlc_cmp(x, y, arena())).unwrap();

        let (x, y, z) = (&sorted[0], &sorted[1], &sorted[2]);

        prop_assert_ne!(tlc_cmp(x, y, arena()).unwrap(), Ordering::Greater);
        prop_assert_ne!(tlc_cmp(y, z, arena()).unwrap(), Ordering::Greater);
        prop_assert_ne!(tlc_cmp(x, z, arena()).unwrap(), Ordering::Greater);
    }

    #[test]
    fn tlc_eq____same_shape____agrees_with_tlc_cmp((a, b, _) in three_of_a_shape()) {
        let equal = tlc_eq(&a, &b, arena()).unwrap();

        let ordering = tlc_cmp(&a, &b, arena()).unwrap();

        prop_assert_eq!(equal, ordering == Ordering::Equal);
    }
}

#[test]
fn function_sorted____pairs_in_order____equal_function_of_them() {
    let pairs = vec![
        (vtuple(vec![Value::Int(1), Value::Int(2)]), Value::Int(7)),
        (vtuple(vec![Value::Int(2), Value::Int(1)]), Value::Int(8)),
    ];

    let got = Value::function_sorted(&pairs, arena());

    assert!(tlc_eq(&got, &vfunction(pairs).unwrap(), arena()).unwrap());
}

#[test]
fn tlc_eq____tuples_with_untyped_model_value_and_integer____are_unequal_as_in_tlc() {
    let mut symbols = Symbols::new();
    let a = Value::model(&mut symbols, "A");

    let got = tlc_eq(&vtuple(vec![a]), &vtuple(vec![int(1)]), arena());

    assert!(!got.unwrap());
}

#[test]
fn tlc_eq____tuples_of_different_lengths____are_unequal() {
    let got = tlc_eq(
        &vtuple(vec![int(1)]),
        &vtuple(vec![int(1), int(2)]),
        arena(),
    );

    assert!(!got.unwrap());
}

#[test]
fn tlc_cmp____strings_made_during_the_search____after_the_specifications_by_text() {
    let mut symbols = Symbols::new();
    let (z, a) = (
        Value::string(&mut symbols, "z"),
        Value::string(&mut symbols, "a"),
    );
    let bump = arena();
    let (bz, ab) = (
        Value::text("bz", &symbols, bump),
        Value::text("ab", &symbols, bump),
    );
    let known = Value::text("z", &symbols, bump);

    let mut items = vec![bz, z, ab, a];
    try_sort(&mut items, |x, y| tlc_cmp(x, y, bump)).unwrap();

    let shown: Vec<String> = items.iter().map(|v| v.show(&symbols).to_string()).collect();
    assert_eq!(shown, ["\"z\"", "\"a\"", "\"ab\"", "\"bz\""]);
    assert!(matches!(known, Value::Str(_)) && tlc_eq(&known, &z, bump).unwrap());
    assert!(matches!(bz, Value::Text("bz")));
}

/// `[n \in Nat |-> n + 1]`'s body, for the tests of [`Value::Lambda`].
#[derive(Debug)]
struct Succ;

impl crate::value::LambdaBody for Succ {
    fn apply<'x>(&self, arg: &Value<'x>, _: &'x bumpalo::Bump) -> Result<Value<'x>, ValueError>
    where
        Self: 'x,
    {
        match arg {
            Value::Int(n) => Ok(Value::Int(n + 1)),
            _ => Err(ValueError::Filter("not a number".to_owned())),
        }
    }
}

static SUCC: Succ = Succ;

fn succ() -> Value<'static> {
    Value::Lambda(arena().alloc(crate::value::Lambda {
        domain: vlazy(LazySet::Nat),
        excepts: &[],
        shown: "[n \\in Nat |-> <expression>]",
        body: &SUCC,
    }))
}

#[test]
fn tlc_eq____function_over_nat____cannot_be_compared_even_with_itself() {
    let f = succ();

    assert_eq!(tlc_eq(&f, &f, arena()), Err(ValueError::Infinite("Nat")));
    assert_eq!(
        tlc_cmp(&f, &int(1), arena()),
        Err(ValueError::Infinite("Nat"))
    );
}

#[test]
fn encode____function_over_nat____is_refused() {
    let mut out = Vec::new();

    let got = crate::encode(&succ(), &Symbols::new(), arena(), &mut out);

    assert_eq!(got, Err(ValueError::Infinite("Nat")));
}

#[test]
fn holds_filter____function_over_nat____is_kept_from_caches() {
    assert!(succ().holds_filter());
    assert!(vtuple(vec![succ()]).holds_filter());
    assert!(succ().is_function());
    assert_eq!(succ().kind(), "function");
}

#[test]
fn copied____function_over_nat____keeps_its_form_but_applies_no_more() {
    let to = bumpalo::Bump::new();
    let Value::Lambda(kept) = succ().copied(&&to, None) else {
        panic!("not a function");
    };

    assert_eq!(kept.shown, "[n \\in Nat |-> <expression>]");
    assert_eq!(
        kept.body.apply(&Value::Int(1), &to).err(),
        Some(ValueError::UnkeptFunction)
    );
}
