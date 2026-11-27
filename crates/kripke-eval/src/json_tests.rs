#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use kripke_value::{Bump, Symbols, Value, tlc_eq};

use super::read;

fn symbols() -> Symbols {
    let mut s = Symbols::new();
    for name in ["a", "b", "x"] {
        s.intern(name);
    }
    s
}

#[test]
fn read____each_form____gives_tlcs_values() {
    let (s, arena) = (symbols(), Bump::new());

    let got = read(r#"{"a": 1, "b": ["x", true]}"#, false, &s, &arena).unwrap();

    let b =
        Value::Tuple(arena.alloc_slice_copy(&[Value::text("x", &s, &arena), Value::Bool(true)]));
    let want = Value::record(kripke_value::Fields::from_iter_in(
        [
            (s.get("a").unwrap(), Value::Int(1)),
            (s.get("b").unwrap(), b),
        ],
        &arena,
    ))
    .unwrap();
    assert!(tlc_eq(&got, &want, &arena).unwrap(), "{got:?}");
}

#[test]
fn read____numbers____are_cut_and_wrapped_as_tlcs() {
    let (s, arena) = (symbols(), Bump::new());

    let got = read(
        "[1.5, -1.5, 1e3, 3000000000, 18446744073709551615]",
        false,
        &s,
        &arena,
    )
    .unwrap();

    let Value::Tuple(items) = got else {
        panic!("{got:?}")
    };
    let ints: Vec<i32> = items
        .iter()
        .map(|v| match v {
            Value::Int(n) => *n,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(ints, [1, -1, 1000, -1_294_967_296, -1]);
}

#[test]
fn read____lines____skips_blank_ones_and_gives_a_tuple() {
    let (s, arena) = (symbols(), Bump::new());

    let got = read("1\n\n  \n\"x\"\n{}\n", true, &s, &arena).unwrap();

    let Value::Tuple(items) = got else {
        panic!("{got:?}")
    };
    assert_eq!(items.len(), 3);
    assert!(matches!(items[0], Value::Int(1)));
    assert!(tlc_eq(&items[1], &Value::text("x", &s, &arena), &arena).unwrap());
    assert!(tlc_eq(&items[2], &Value::Tuple(&[]), &arena).unwrap());
}

#[test]
fn read____null____is_refused_as_tlc_words_it() {
    let (s, arena) = (symbols(), Bump::new());

    let got = read(r#"{"a": null}"#, false, &s, &arena);

    assert_eq!(
        got.unwrap_err(),
        "Cannot convert value: unsupported JSON value null"
    );
}

#[test]
fn read____a_key_the_spec_never_names____is_a_function_of_it() {
    let (s, arena) = (symbols(), Bump::new());

    let got = read(r#"{"unnamed": 2}"#, false, &s, &arena).unwrap();

    assert!(matches!(got, Value::Fcn(_)), "{got:?}");
}

#[test]
fn read____malformed____is_an_error() {
    let (s, arena) = (symbols(), Bump::new());

    let got = read("{\"a\": ", false, &s, &arena);

    assert!(got.unwrap_err().starts_with("Cannot parse JSON"));
}

#[test]
fn read____empty_object____is_the_empty_record_as_in_tlc() {
    let (s, arena) = (symbols(), Bump::new());

    let got = read(r#"{"a": {}}"#, false, &s, &arena).unwrap();

    assert_eq!(got.show(&s).to_string(), "[a |-> []]");
}
