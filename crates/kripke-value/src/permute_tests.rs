#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::permute;
use crate::order::tlc_eq;
use crate::symbol::Symbols;
use crate::value::Value;

#[test]
fn permute____swap____renames_and_renormalizes() {
    let mut symbols = Symbols::new();
    let (a, b) = (
        Value::model(&mut symbols, "A"),
        Value::model(&mut symbols, "B"),
    );
    let (sa, sb) = (symbols.get("A").unwrap(), symbols.get("B").unwrap());
    let swap = [(sa, b.clone()), (sb, a.clone())];
    let role =
        Value::function(vec![(a.clone(), Value::Int(1)), (b.clone(), Value::Int(2))]).unwrap();

    let got = permute(&role, &swap).unwrap();

    let expected =
        Value::function(vec![(a.clone(), Value::Int(2)), (b.clone(), Value::Int(1))]).unwrap();
    assert!(tlc_eq(&got, &expected).unwrap());
    assert!(
        tlc_eq(
            &permute(&Value::tuple(vec![a.clone()]), &swap).unwrap(),
            &Value::tuple(vec![b])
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
    let swap = [(sa, c.clone()), (sc, a.clone())];
    let set = Value::set(vec![a, b.clone()]).unwrap();

    let got = permute(&set, &swap).unwrap();

    let Value::Set(items) = &got else {
        panic!("not a set")
    };
    assert!(tlc_eq(&items[0], &b).unwrap());
    assert!(tlc_eq(&items[1], &c).unwrap());
}
