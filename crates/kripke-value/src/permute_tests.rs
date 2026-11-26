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

/// Two model values and the swap of them.
fn swapped() -> (
    Symbols,
    Value<'static>,
    Value<'static>,
    Vec<(crate::symbol::Symbol, Value<'static>)>,
) {
    let mut symbols = Symbols::new();
    let (a, b) = (
        Value::model(&mut symbols, "A"),
        Value::model(&mut symbols, "B"),
    );
    let (sa, sb) = (symbols.get("A").unwrap(), symbols.get("B").unwrap());
    (symbols, a, b, vec![(sa, b), (sb, a)])
}

#[test]
fn permute____values_without_model_values____are_unchanged() {
    let (mut symbols, _, _, swap) = swapped();
    let c = Value::model(&mut symbols, "C");
    let text = Value::string(&mut symbols, "A");
    let values = [
        Value::Bool(true),
        Value::Int(7),
        text,
        Value::Interval(1, 3),
        // A model value the permutation does not name.
        c,
        vtuple(vec![Value::Int(1), c]),
    ];

    for v in values {
        let got = permute(&v, &swap, arena()).unwrap();

        assert_eq!(got.show(&symbols).to_string(), v.show(&symbols).to_string());
    }
}

#[test]
fn permute____record____renames_its_values_and_keeps_its_fields() {
    let (mut symbols, a, b, swap) = swapped();
    let (leader, n) = (symbols.intern("leader"), symbols.intern("n"));
    let record = crate::test_support::vrecord(vec![(leader, a), (n, Value::Int(1))]).unwrap();

    let got = permute(&record, &swap, arena()).unwrap();

    let expected = crate::test_support::vrecord(vec![(leader, b), (n, Value::Int(1))]).unwrap();
    assert!(tlc_eq(&got, &expected, arena()).unwrap());
}

#[test]
fn permute____sets_kept_as_descriptions____rename_what_they_are_built_from() {
    use crate::test_support::vlazy;
    use crate::value::LazySet;
    let (mut symbols, a, b, swap) = swapped();
    let c = Value::model(&mut symbols, "C");
    let f = symbols.intern("f");
    let (only_a, a_and_c) = (vset(vec![a]).unwrap(), vset(vec![a, c]).unwrap());
    let nat = vlazy(LazySet::Nat);
    let cases = [
        (vlazy(LazySet::Subset(only_a)), "SUBSET {B}"),
        (vlazy(LazySet::Seq(only_a)), "Seq({B})"),
        (
            vlazy(LazySet::Functions {
                domain: only_a,
                range: a_and_c,
            }),
            "[{B} -> {B, C}]",
        ),
        (
            vlazy(LazySet::Records(arena().alloc_slice_copy(&[(f, only_a)]))),
            "[f : {B}]",
        ),
        (
            vlazy(LazySet::Product(
                arena().alloc_slice_copy(&[only_a, a_and_c]),
            )),
            "{B} \\X {B, C}",
        ),
        (vlazy(LazySet::Cup(nat, only_a)), "(Nat \\cup {B})"),
        (vlazy(LazySet::Cap(nat, only_a)), "(Nat \\cap {B})"),
        (vlazy(LazySet::Diff(nat, only_a)), "(Nat \\ {B})"),
        (
            vlazy(LazySet::Union(vset(vec![only_a]).unwrap())),
            "UNION {{B}}",
        ),
        // Nothing to rename.
        (nat, "Nat"),
        (vlazy(LazySet::Strings), "STRING"),
    ];

    for (value, expected) in cases {
        let got = permute(&value, &swap, arena()).unwrap();

        assert_eq!(got.show(&symbols).to_string(), expected);
    }
    // Used: `b` is what `a` becomes.
    assert_eq!(b.show(&symbols).to_string(), "B");
}
