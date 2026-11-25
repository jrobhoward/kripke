#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{cardinality, contains, elements};
use crate::error::ValueError;
use crate::order::tlc_eq;
use crate::symbol::Symbols;
use crate::test_support::{arena, vfunction, vlazy, vrecord, vset, vtuple};
use crate::value::BOOLEAN;
use crate::value::{LazySet, Value};

fn int(n: i32) -> Value<'static> {
    Value::Int(n)
}

fn set(elements: Vec<Value<'static>>) -> Value<'static> {
    vset(elements).unwrap()
}

#[test]
fn set____duplicates_and_order____are_normalized() {
    let given = vec![int(3), int(1), int(3), int(2)];

    let got = set(given);

    assert!(tlc_eq(&got, &set(vec![int(1), int(2), int(3)]), arena()).unwrap());
    assert_eq!(elements(&got, arena()).unwrap().len(), 3);
}

#[test]
fn set____mixed_kinds____is_refused_as_in_tlc() {
    let mut symbols = Symbols::new();
    let given = vec![int(1), Value::string(&mut symbols, "a")];

    let got = vset(given);

    assert!(matches!(got, Err(ValueError::Incomparable { .. })));
}

#[test]
fn cardinality____lazy_sets____multiply_out() {
    let nodes = set(vec![int(1), int(2), int(3)]);
    let roles = BOOLEAN;

    let got = [
        cardinality(&vlazy(LazySet::Subset(nodes))).unwrap(),
        cardinality(&vlazy(LazySet::Functions {
            domain: nodes,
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
    let nat = vlazy(LazySet::Nat);

    let got = cardinality(&nat);

    assert_eq!(got, Err(ValueError::Infinite("Nat")));
}

#[test]
fn elements____subset____lists_subsets_in_tlc_order() {
    let subsets = vlazy(LazySet::Subset(set(vec![int(1), int(2)])));

    let got = elements(&subsets, arena()).unwrap();

    let expected = [
        set(vec![]),
        set(vec![int(1)]),
        set(vec![int(2)]),
        set(vec![int(1), int(2)]),
    ];
    assert_eq!(got.len(), expected.len());
    for (g, e) in got.iter().zip(expected.iter()) {
        assert!(tlc_eq(g, e, arena()).unwrap());
    }
}

#[test]
fn elements____function_set____lists_every_function() {
    let functions = vlazy(LazySet::Functions {
        domain: set(vec![int(1), int(2)]),
        range: BOOLEAN,
    });

    let got = elements(&functions, arena()).unwrap();

    assert_eq!(got.len(), 4);
    // Domain 1..2: each is a tuple, the smallest <<FALSE, FALSE>>.
    assert!(tlc_eq(&got[0], &vtuple(vec![Value::FALSE, Value::FALSE]), arena()).unwrap());
}

#[test]
fn contains____function_set____checks_without_enumerating() {
    let mut symbols = Symbols::new();
    let (a, b) = (
        Value::model(&mut symbols, "A"),
        Value::model(&mut symbols, "B"),
    );
    let nodes = set(vec![a, b]);
    let roles = set(vec![
        Value::string(&mut symbols, "Primary"),
        Value::string(&mut symbols, "Standby"),
    ]);
    let role = vfunction(vec![
        (a, Value::string(&mut symbols, "Primary")),
        (b, Value::string(&mut symbols, "Standby")),
    ])
    .unwrap();
    let partial = vfunction(vec![(a, Value::string(&mut symbols, "Primary"))]).unwrap();
    let functions = vlazy(LazySet::Functions {
        domain: nodes,
        range: roles,
    });

    let got = (
        contains(&functions, &role, arena()).unwrap(),
        contains(&functions, &partial, arena()).unwrap(),
    );

    assert_eq!(got, (true, false));
}

#[test]
fn contains____nat_and_interval____check_integers() {
    let nat = vlazy(LazySet::Nat);

    let got = [
        contains(&nat, &int(0), arena()).unwrap(),
        contains(&nat, &int(-1), arena()).unwrap(),
        contains(&Value::Interval(1, 3), &int(3), arena()).unwrap(),
        contains(&Value::Interval(1, 3), &int(4), arena()).unwrap(),
    ];

    assert_eq!(got, [true, false, true, false]);
}

#[test]
fn contains____untyped_model_value____is_not_in_an_interval() {
    let mut symbols = Symbols::new();
    let a = Value::model(&mut symbols, "A");

    let got = contains(&Value::Interval(1, 3), &a, arena()).unwrap();

    assert!(!got);
}

#[test]
fn contains____string_in_interval____is_an_error() {
    let mut symbols = Symbols::new();
    let s = Value::string(&mut symbols, "a");

    let got = contains(&Value::Interval(1, 3), &s, arena());

    assert!(got.is_err());
}

#[test]
fn contains____records_set____checks_fields_and_values() {
    let mut symbols = Symbols::new();
    let (kind, e) = (symbols.intern("kind"), symbols.intern("e"));
    let beat = Value::string(&mut symbols, "beat");
    let msgs = vlazy(LazySet::Records(arena().alloc_slice_copy(&[
        (kind, set(vec![beat])),
        (e, Value::Interval(0, 2)),
    ])));
    let msg = vrecord(vec![(e, int(1)), (kind, beat)]).unwrap();
    let too_big = vrecord(vec![(e, int(3)), (kind, beat)]).unwrap();

    let got = (
        contains(&msgs, &msg, arena()).unwrap(),
        contains(&msgs, &too_big, arena()).unwrap(),
    );

    assert_eq!(got, (true, false));
}

#[test]
fn function____domain_one_to_n____is_a_tuple() {
    let pairs = vec![(int(2), int(20)), (int(1), int(10))];

    let got = vfunction(pairs).unwrap();

    assert!(matches!(&got, Value::Tuple(t) if t.len() == 2));
    assert!(tlc_eq(&got, &vtuple(vec![int(10), int(20)]), arena()).unwrap());
}

#[test]
fn function____string_domain____is_a_record() {
    let mut symbols = Symbols::new();
    let pairs = vec![(Value::string(&mut symbols, "a"), int(1))];

    let got = vfunction(pairs).unwrap();

    assert!(matches!(got, Value::Record(_)));
}

#[test]
fn function____empty_domain____is_the_empty_tuple() {
    let pairs = vec![];

    let got = vfunction(pairs).unwrap();

    assert!(matches!(&got, Value::Tuple(t) if t.is_empty()));
}

#[test]
fn function____argument_twice____is_refused() {
    let pairs = vec![(int(5), int(1)), (int(5), int(2))];

    let got = vfunction(pairs);

    assert!(matches!(got, Err(ValueError::DuplicateArgument)));
}

#[test]
fn record____field_twice____is_refused() {
    let mut symbols = Symbols::new();
    let a = symbols.intern("a");

    let got = vrecord(vec![(a, int(1)), (a, int(2))]);

    assert!(matches!(got, Err(ValueError::DuplicateField)));
}

#[test]
fn contains____seq____checks_each_element() {
    let seqs = vlazy(LazySet::Seq(Value::Interval(0, 2)));

    let got = [
        contains(&seqs, &vtuple(vec![]), arena()).unwrap(),
        contains(&seqs, &vtuple(vec![int(0), int(2)]), arena()).unwrap(),
        contains(&seqs, &vtuple(vec![int(3)]), arena()).unwrap(),
        contains(&seqs, &int(1), arena()).unwrap(),
    ];

    assert_eq!(got, [true, true, false, false]);
}

#[test]
fn contains____difference_from_an_infinite_set____is_decided_without_listing() {
    let positive = vlazy(LazySet::Diff(vlazy(LazySet::Nat), set(vec![int(0)])));

    let got = (
        contains(&positive, &int(3), arena()).unwrap(),
        contains(&positive, &int(0), arena()).unwrap(),
        contains(&positive, &int(-1), arena()).unwrap(),
    );

    assert_eq!(got, (true, false, false));
    assert!(matches!(
        cardinality(&positive),
        Err(ValueError::Infinite(_))
    ));
}

#[test]
fn elements____intersection_with_a_finite_set____lists_it_filtered() {
    let small = set(vec![int(-2), int(1), int(5)]);
    let cap = vlazy(LazySet::Cap(vlazy(LazySet::Nat), small));
    let union = vlazy(LazySet::Cup(vlazy(LazySet::Int), small));

    let got = elements(&cap, arena()).unwrap();

    assert!(tlc_eq(&Value::Set(got), &set(vec![int(1), int(5)]), arena()).unwrap());
    assert_eq!(cardinality(&cap), Ok(Some(2)));
    assert!(contains(&union, &int(-7), arena()).unwrap());
    assert!(elements(&union, arena()).is_err());
}

#[test]
fn contains____union_of_an_infinite_set____decides_set_by_set() {
    let mut symbols = Symbols::new();
    let null = Value::model(&mut symbols, "NULL");
    let with_null = vlazy(LazySet::Cup(vlazy(LazySet::Int), set(vec![null])));
    // One set of sets: building one of two would compare an infinite set,
    // which TLC refuses too.
    let union = vlazy(LazySet::Union(set(vec![with_null])));

    let got = (
        contains(&union, &int(-4), arena()).unwrap(),
        contains(&union, &null, arena()).unwrap(),
        contains(&vlazy(LazySet::Int), &null, arena()).unwrap(),
    );

    assert_eq!(got, (true, true, false));
    assert!(elements(&union, arena()).is_err());
}

/// The elements of `lazy` as made, against the same elements sorted and
/// with duplicates removed: equal, element by element.
fn made_in_order(lazy: LazySet<'static>) {
    let a = arena();
    let made = elements(&vlazy(lazy), a).unwrap();
    let mut sorted = made.to_vec();
    let n = crate::value::normalize(&mut sorted, a).unwrap();

    assert_eq!(n, made.len(), "duplicates among the elements made");
    for (m, s) in made.iter().zip(&sorted) {
        assert!(
            tlc_eq(m, s, a).unwrap(),
            "{m:?} where TLC's order has {s:?}"
        );
    }
}

#[test]
fn elements____subsets_functions_and_products____are_made_in_tlc_order() {
    let mut symbols = Symbols::new();
    let mv: Vec<Value<'static>> = ["a", "b", "c"]
        .iter()
        .map(|n| Value::model(&mut symbols, n))
        .collect();
    let strings: Vec<Value<'static>> = ["x", "y"]
        .iter()
        .map(|n| Value::Str(symbols.intern(n)))
        .collect();
    let pairs = set(vec![
        vtuple(vec![int(1), int(2)]),
        vtuple(vec![int(2), int(1)]),
        vtuple(vec![int(1), int(1)]),
    ]);
    let sets = set(vec![
        set(vec![]),
        set(vec![int(1)]),
        set(vec![int(1), int(2)]),
    ]);
    let bases = [
        set(vec![int(3), int(1), int(2), int(4)]),
        set(mv.clone()),
        set(strings.clone()),
        pairs,
        sets,
    ];

    for base in &bases {
        made_in_order(LazySet::Subset(*base));
        made_in_order(LazySet::Functions {
            domain: set(vec![int(1), int(2)]),
            range: *base,
        });
        made_in_order(LazySet::Functions {
            domain: set(strings.clone()),
            range: *base,
        });
        made_in_order(LazySet::Functions {
            domain: set(mv.clone()),
            range: *base,
        });
        let product: &'static [Value<'static>] =
            arena().alloc_slice_copy(&[*base, set(vec![int(0), int(1)]), *base]);
        made_in_order(LazySet::Product(product));
    }
}

#[test]
fn contains____finite_sets____agrees_with_a_scan_for_members_and_others() {
    let a = arena();
    let mut symbols = Symbols::new();
    let mv: Vec<Value<'static>> = ["a", "b", "c"]
        .iter()
        .map(|n| Value::model(&mut symbols, n))
        .collect();
    let tuples = vec![
        vtuple(vec![int(1), int(2)]),
        vtuple(vec![int(2), int(1)]),
        vtuple(vec![int(1), int(1)]),
    ];
    let sets = vec![
        set(vec![]),
        set(vec![int(1)]),
        set(vec![int(1), int(2)]),
        set(vec![int(3)]),
    ];
    let kinds = [vec![int(5), int(-1), int(3), int(9)], mv, tuples, sets];

    for values in &kinds {
        let whole = set(values.clone());
        for (i, _) in values.iter().enumerate() {
            let fewer = set(values
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, v)| *v)
                .collect());
            for probe in values {
                let scan = elements(&fewer, a)
                    .unwrap()
                    .iter()
                    .any(|e| tlc_eq(e, probe, a).unwrap());
                assert_eq!(
                    contains(&fewer, probe, a).unwrap(),
                    scan,
                    "{probe:?} in {fewer:?}"
                );
                assert!(contains(&whole, probe, a).unwrap());
            }
        }
    }
}
