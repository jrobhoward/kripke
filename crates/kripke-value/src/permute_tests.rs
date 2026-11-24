#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::permute;
use crate::order::tlc_eq;
use crate::symbol::Symbols;
use crate::test_support::{arena, vfunction, vset, vtuple};
use crate::value::Value;

#[test]
fn permute____swap____renames_and_renormalizes() {
    let mut symbols = Symbols::new();
    let (a, b) = (
        Value::model(&mut symbols, "A"),
        Value::model(&mut symbols, "B"),
    );
    let (sa, sb) = (symbols.get("A").unwrap(), symbols.get("B").unwrap());
    let swap = [(sa, b), (sb, a)];
    let role = vfunction(vec![(a, Value::Int(1)), (b, Value::Int(2))]).unwrap();

    let got = permute(&role, &swap, arena()).unwrap();

    let expected = vfunction(vec![(a, Value::Int(2)), (b, Value::Int(1))]).unwrap();
    assert!(tlc_eq(&got, &expected, arena()).unwrap());
    assert!(
        tlc_eq(
            &permute(&vtuple(vec![a]), &swap, arena()).unwrap(),
            &vtuple(vec![b]),
            arena()
        )
        .unwrap()
    );
}

#[test]
fn permute____set_of_model_values____is_normalized_again() {
    let mut symbols = Symbols::new();
    let (a, b, c) = (
        Value::model(&mut symbols, "A"),
        Value::model(&mut symbols, "B"),
        Value::model(&mut symbols, "C"),
    );
    let (sa, sc) = (symbols.get("A").unwrap(), symbols.get("C").unwrap());
    let swap = [(sa, c), (sc, a)];
    let set = vset(vec![a, b]).unwrap();

    let got = permute(&set, &swap, arena()).unwrap();

    let Value::Set(items) = &got else {
        panic!("not a set")
    };
    assert!(tlc_eq(&items[0], &b, arena()).unwrap());
    assert!(tlc_eq(&items[1], &c, arena()).unwrap());
}
