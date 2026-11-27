#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use crate::test_support::{arena, vfunction, vlazy, vset, vtuple};
use crate::value::BOOLEAN;

use proptest::prelude::*;

use super::{read, read_len, write, write_len};
use crate::error::ValueError;
use crate::order::tlc_eq;
use crate::symbol::Symbols;
use crate::value::{LazySet, Value};

fn table() -> Symbols {
    let mut symbols = Symbols::new();
    for text in ["a", "b", "A_x", "B"] {
        symbols.intern(text);
    }
    symbols
}

fn bytes(value: &Value<'static>) -> Vec<u8> {
    let mut out = Vec::new();
    write(value, &mut out);
    out
}

fn round_trip(value: &Value<'static>, symbols: &Symbols) -> (Value<'static>, usize) {
    let written = bytes(value);
    let mut input = written.as_slice();
    let got = read(&mut input, symbols, &arena()).unwrap();
    (got, input.len())
}

fn value() -> impl Strategy<Value = Value<'static>> {
    let leaf = prop_oneof![
        (-300..300i32).prop_map(Value::Int),
        any::<bool>().prop_map(Value::Bool),
        (0..2usize).prop_map(|i| Value::Str(table().at(i).unwrap())),
        prop::sample::select(vec!["x", "yz", "q\"r"]).prop_map(Value::Text),
        (2..4usize).prop_map(|i| {
            let symbols = table();
            let name = symbols.at(i).unwrap();
            Value::Model {
                name,
                typ: crate::symbol::model_type(symbols.text(name)),
            }
        }),
        (-2..3i32, -2..3i32).prop_map(|(lo, hi)| Value::Interval(lo, hi)),
    ];
    leaf.prop_recursive(3, 16, 3, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..3).prop_map(vtuple),
            proptest::collection::vec(inner.clone(), 0..3).prop_map(|v| vset(v).unwrap_or(BOOLEAN)),
            proptest::collection::vec(inner.clone(), 1..3).prop_map(|v| {
                let pairs = v
                    .into_iter()
                    .enumerate()
                    .map(|(i, x)| (Value::Int(i32::try_from(i).unwrap() + 5), x));
                vfunction(pairs.collect()).unwrap()
            }),
            (inner.clone(), inner).prop_map(|(x, y)| {
                let symbols = table();
                Value::Record(
                    arena().alloc_slice_copy(&[
                        (symbols.at(0).unwrap(), x),
                        (symbols.at(1).unwrap(), y),
                    ]),
                )
            }),
        ]
    })
}

proptest! {
    #[test]
    fn read____what_write_wrote____is_the_same_value_and_representation(v in value()) {
        let symbols = table();

        let (got, left) = round_trip(&v, &symbols);

        prop_assert_eq!(left, 0);
        prop_assert_eq!(bytes(&got), bytes(&v));
        if let Ok(equal) = tlc_eq(&got, &v, arena()) {
            prop_assert!(equal);
        }
    }

    #[test]
    fn read____any_bytes____are_a_value_or_an_error_never_a_panic(
        input in proptest::collection::vec(any::<u8>(), 0..300),
    ) {
        let symbols = table();
        let mut rest = input.as_slice();

        let got = read(&mut rest, &symbols, &arena());

        prop_assert!(got.is_ok() || got.is_err());
    }

    #[test]
    fn read____a_written_value_cut_short____is_an_error(v in value(), keep in 0.0f64..1.0) {
        let symbols = table();
        let whole = bytes(&v);
        let cut = ((whole.len() as f64) * keep) as usize;
        let mut rest = &whole[..cut.min(whole.len().saturating_sub(1))];

        let got = read(&mut rest, &symbols, &arena());

        prop_assert!(got.is_err(), "{:?} read from {} of {} bytes", got, cut, whole.len());
    }

    #[test]
    fn read_len____what_write_len_wrote____is_the_length(n in any::<u64>()) {
        let n = usize::try_from(n).unwrap();
        let mut out = Vec::new();
        write_len(n, &mut out);

        let got = read_len(&mut out.as_slice());

        prop_assert_eq!(got, Ok(n));
    }
}

#[test]
fn read____lazy_sets____come_back_as_written() {
    let symbols = table();
    let base = vset(vec![Value::Int(1), Value::Int(2)]).unwrap();
    let lazies = [
        LazySet::Nat,
        LazySet::Int,
        LazySet::Strings,
        LazySet::Seq(base),
        LazySet::Subset(base),
        LazySet::Functions {
            domain: base,
            range: base,
        },
        LazySet::Records(arena().alloc_slice_copy(&[(symbols.at(0).unwrap(), base)])),
        LazySet::Product(arena().alloc_slice_copy(&[base, base])),
    ];

    for lazy in lazies {
        let v = vlazy(lazy);

        let (got, left) = round_trip(&v, &symbols);

        assert_eq!((bytes(&got), left), (bytes(&v), 0), "{v:?}");
    }
}

#[test]
fn read____empty_record____comes_back_as_the_empty_record() {
    let symbols = table();

    let (got, left) = round_trip(&Value::EMPTY_RECORD, &symbols);

    assert!(matches!(got, Value::Record([])), "{got:?}");
    assert_eq!(left, 0);
}

#[test]
fn read____symbol_past_the_table____is_refused() {
    let mut big = table();
    let far = big.intern("far");
    let written = bytes(&Value::Str(far));

    let got = read(&mut written.as_slice(), &table(), &arena());

    assert_eq!(
        got.unwrap_err(),
        ValueError::Snapshot("a symbol past the table")
    );
}

#[test]
fn read____input_cut_short____is_refused() {
    let written = bytes(&vtuple(vec![Value::Int(1), Value::Int(2)]));

    let got = read(&mut &written[..written.len() - 1], &table(), &arena());

    assert_eq!(got.unwrap_err(), ValueError::Snapshot("cut short"));
}

#[test]
fn read____unknown_tag____is_refused() {
    let got = read(&mut [200u8].as_slice(), &table(), &arena());

    assert_eq!(got.unwrap_err(), ValueError::Snapshot("an unknown tag"));
}

#[test]
fn read____set_operations_on_infinite_sets____come_back_as_written() {
    let symbols = table();
    let nat = vlazy(LazySet::Nat);
    let finite = vset(vec![Value::Int(0)]).unwrap();
    for lazy in [
        LazySet::Cup(nat, finite),
        LazySet::Cap(finite, nat),
        LazySet::Diff(nat, finite),
    ] {
        let v = vlazy(lazy);

        let (got, left) = round_trip(&v, &symbols);

        assert_eq!(left, 0);
        assert_eq!(bytes(&got), bytes(&v));
    }
}

#[test]
fn read____values_not_in_their_normal_form____are_refused() {
    let symbols = table();
    // SET, FCN, RECORD and lazy RECORDS hold what `write` gives only in
    // normal form; bytes of each out of it (the first found by the
    // `snapshot` fuzz target: a product of a set with repeats).
    let order = "a set or a domain not in TLC's order";
    let form = "a function in a tuple's or a record's form";
    let cases: [(&[u8], &str); 6] = [
        (&[17, 1, 5, 5, 0, 0, 0, 0, 0], order),
        (&[5, 2, 2, 2, 0, 0, 0, 2, 1, 0, 0, 0], order),
        (&[9, 0], form),
        (&[9, 2, 2, 1, 0, 0, 0, 0, 2, 2, 0, 0, 0, 1], form),
        (&[9, 1, 3, 0, 0], form),
        (&[8, 2, 1, 0, 0, 0], "a record's fields out of order"),
    ];

    for (input, message) in cases {
        let got = read(&mut &input[..], &symbols, &arena());

        assert_eq!(got.unwrap_err(), ValueError::Snapshot(message), "{input:?}");
    }
}
