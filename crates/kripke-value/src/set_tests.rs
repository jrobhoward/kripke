#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{cardinality, contains, elements, elements_in_tlc_order};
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
    ];

    assert_eq!(got, [true, true, false]);
}

/// Sets kept as descriptions, each with a value of another kind than its
/// elements; TLC 2026.02.28 fails on each (`"a" \in Nat`, `1 \in SUBSET
/// {1}`, `<<1>> \in [a : {1}]`, `[a |-> 1] \in {1} \X {1}`).
fn other_kinds(symbols: &mut Symbols) -> Vec<(Value<'static>, Value<'static>)> {
    let a = Value::string(symbols, "a");
    let field = symbols.intern("a");
    let one = set(vec![int(1)]);
    let record = vrecord(vec![(field, int(1))]).unwrap();
    vec![
        (vlazy(LazySet::Nat), a),
        (vlazy(LazySet::Int), one),
        (vlazy(LazySet::Strings), int(1)),
        (vlazy(LazySet::Seq(one)), one),
        (vlazy(LazySet::Seq(one)), record),
        (vlazy(LazySet::Subset(one)), int(1)),
        (vlazy(LazySet::Subset(one)), vtuple(vec![int(1)])),
        (
            vlazy(LazySet::Functions {
                domain: one,
                range: one,
            }),
            int(1),
        ),
        (
            vlazy(LazySet::Records(arena().alloc_slice_copy(&[(field, one)]))),
            vtuple(vec![int(1)]),
        ),
        (
            vlazy(LazySet::Product(arena().alloc_slice_copy(&[one, one]))),
            record,
        ),
    ]
}

#[test]
fn contains____value_of_another_kind____is_an_error_as_in_tlc() {
    let mut symbols = Symbols::new();
    let cases = other_kinds(&mut symbols);

    let got: Vec<_> = cases.iter().map(|(s, e)| contains(s, e, arena())).collect();

    for (r, (s, e)) in got.iter().zip(&cases) {
        assert!(
            matches!(r, Err(ValueError::NotMember { .. })),
            "{e:?} in {s:?}: {r:?}"
        );
    }
}

#[test]
fn contains____typed_model_value____is_an_error_as_in_tlc() {
    let mut symbols = Symbols::new();
    let t = Value::model(&mut symbols, "t_a");
    let sets = [
        vlazy(LazySet::Nat),
        vlazy(LazySet::Strings),
        vlazy(LazySet::Seq(vlazy(LazySet::Nat))),
        vlazy(LazySet::Subset(set(vec![int(1)]))),
    ];

    let got: Vec<_> = sets.iter().map(|s| contains(s, &t, arena())).collect();

    assert!(
        got.iter()
            .all(|r| matches!(r, Err(ValueError::NotMember { .. }))),
        "{got:?}"
    );
}

#[test]
fn contains____untyped_model_value____is_in_no_description_but_an_error_in_subset() {
    let mut symbols = Symbols::new();
    let m = Value::model(&mut symbols, "m");
    let one = set(vec![int(1)]);
    let sets = [
        vlazy(LazySet::Nat),
        vlazy(LazySet::Strings),
        vlazy(LazySet::Seq(one)),
        vlazy(LazySet::Functions {
            domain: one,
            range: one,
        }),
        vlazy(LazySet::Product(arena().alloc_slice_copy(&[one]))),
    ];

    let got: Vec<_> = sets.iter().map(|s| contains(s, &m, arena())).collect();
    let in_subset = contains(&vlazy(LazySet::Subset(one)), &m, arena());

    assert!(got.iter().all(|r| *r == Ok(false)), "{got:?}");
    assert!(matches!(in_subset, Err(ValueError::NotMember { .. })));
}

#[test]
fn contains____empty_tuple_in_records____is_false_as_in_tlc() {
    let mut symbols = Symbols::new();
    let field = symbols.intern("a");
    let records = vlazy(LazySet::Records(
        arena().alloc_slice_copy(&[(field, set(vec![int(1)]))]),
    ));

    let got = contains(&records, &vtuple(vec![]), arena());

    assert_eq!(got, Ok(false));
}

#[test]
fn contains____union____tests_its_left_operand_first() {
    let mut symbols = Symbols::new();
    let (a, b) = (
        Value::string(&mut symbols, "a"),
        Value::string(&mut symbols, "b"),
    );
    let holds_a = vlazy(LazySet::Cup(set(vec![a]), vlazy(LazySet::Nat)));
    let holds_b = vlazy(LazySet::Cup(set(vec![b]), vlazy(LazySet::Nat)));
    let nat_first = vlazy(LazySet::Cup(vlazy(LazySet::Nat), set(vec![a])));

    let got = (
        contains(&holds_a, &a, arena()),
        contains(&holds_b, &a, arena()),
        contains(&nat_first, &a, arena()),
    );

    assert_eq!(got.0, Ok(true));
    assert!(matches!(got.1, Err(ValueError::NotMember { .. })));
    assert!(matches!(got.2, Err(ValueError::NotMember { .. })));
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

/// `{p \in domain : p[1] is even}` for a filter over a description.
#[derive(Debug)]
struct FirstEven;

impl crate::value::FilterTest for FirstEven {
    fn holds<'x>(&self, element: &Value<'x>, _arena: &'x bumpalo::Bump) -> Result<bool, ValueError>
    where
        Self: 'x,
    {
        Ok(matches!(element, Value::Tuple([Value::Int(n), ..]) if n % 2 == 0))
    }
}

/// Whether `got` lists exactly `expected`'s elements, in its order.
fn lists(got: &[Value<'static>], expected: Value<'static>) -> bool {
    let a = arena();
    let want = elements(&expected, a).unwrap();
    got.len() == want.len() && got.iter().zip(want).all(|(g, w)| tlc_eq(g, w, a).unwrap())
}

#[test]
fn elements____records____are_each_choice_of_fields_in_tlc_order() {
    let mut symbols = Symbols::new();
    let (f, g) = (symbols.intern("f"), symbols.intern("g"));
    let strings = set(vec![
        Value::Str(symbols.intern("x")),
        Value::Str(symbols.intern("y")),
    ]);
    let fields: &'static [(crate::symbol::Symbol, Value<'static>)] =
        arena().alloc_slice_copy(&[(f, set(vec![int(2), int(1)])), (g, strings)]);
    let records = LazySet::Records(fields);

    let got = elements(&vlazy(records), arena()).unwrap();

    assert_eq!(got.len(), 4);
    made_in_order(LazySet::Records(fields));
    for r in got {
        assert!(contains(&vlazy(LazySet::Records(fields)), r, arena()).unwrap());
    }
}

#[test]
fn elements____union_intersection_and_difference_of_finite_sets____are_the_finite_result() {
    let (s, t) = (set(vec![int(1), int(2), int(3)]), set(vec![int(3), int(4)]));
    let cases = [
        (
            LazySet::Cup(s, t),
            set(vec![int(1), int(2), int(3), int(4)]),
        ),
        (LazySet::Cap(s, t), set(vec![int(3)])),
        (LazySet::Diff(s, t), set(vec![int(1), int(2)])),
        (
            LazySet::Union(set(vec![s, t, set(vec![])])),
            set(vec![int(1), int(2), int(3), int(4)]),
        ),
    ];

    let got: Vec<_> = cases
        .iter()
        .map(|(lazy, _)| elements(&vlazy(*lazy), arena()).unwrap())
        .collect();

    for (listed, (_, expected)) in got.iter().zip(&cases) {
        assert!(lists(listed, *expected), "{listed:?}");
    }
}

#[test]
fn elements____filter_over_a_description____keeps_the_elements_that_hold() {
    let product: &'static [Value<'static>] =
        arena().alloc_slice_copy(&[set(vec![int(1), int(2), int(3), int(4)]), set(vec![int(0)])]);
    let filter = LazySet::Filter {
        domain: vlazy(LazySet::Product(product)),
        test: arena().alloc(FirstEven),
    };

    let got = elements(&vlazy(filter), arena()).unwrap();

    let expected = set(vec![
        vtuple(vec![int(2), int(0)]),
        vtuple(vec![int(4), int(0)]),
    ]);
    assert!(lists(got, expected), "{got:?}");
}

#[test]
fn elements____infinite_descriptions____are_errors_not_lists() {
    let nat = vlazy(LazySet::Nat);
    let infinite = [
        LazySet::Nat,
        LazySet::Int,
        LazySet::Strings,
        LazySet::Seq(set(vec![int(1)])),
        LazySet::Cup(nat, set(vec![int(1)])),
        LazySet::Union(set(vec![nat])),
        LazySet::Functions {
            domain: set(vec![int(1)]),
            range: nat,
        },
    ];

    let got: Vec<bool> = infinite
        .iter()
        .map(|lazy| elements(&vlazy(*lazy), arena()).is_err())
        .collect();

    assert!(got.iter().all(|e| *e), "{got:?}");
}

#[test]
fn set____empty_record_and_empty_tuple____keeps_the_first_as_tlc() {
    let symbols = Symbols::new();
    let (record, tuple) = (Value::EMPTY_RECORD, vtuple(vec![]));

    let got = [
        vset(vec![record, tuple])
            .unwrap()
            .show(&symbols)
            .to_string(),
        vset(vec![tuple, record])
            .unwrap()
            .show(&symbols)
            .to_string(),
    ];

    assert_eq!(got, ["{[]}", "{<<>>}"]);
}

#[test]
fn contains____empty_record_in_seq____is_true_as_in_tlc() {
    let seqs = vlazy(LazySet::Seq(set(vec![int(1)])));

    let got = contains(&seqs, &Value::EMPTY_RECORD, arena());

    assert_eq!(got, Ok(true));
}

fn ksubset(k: i32, n: i32) -> Value<'static> {
    vlazy(LazySet::KSubset {
        k,
        base: Value::Interval(1, n),
    })
}

fn sets(of: &[&[i32]]) -> Vec<Value<'static>> {
    of.iter()
        .map(|s| set(s.iter().map(|&n| int(n)).collect()))
        .collect()
}

fn same(got: &[Value<'static>], want: &[Value<'static>]) -> bool {
    got.len() == want.len()
        && got
            .iter()
            .zip(want)
            .all(|(a, b)| tlc_eq(a, b, arena()).unwrap())
}

#[test]
fn elements_in_tlc_order____ksubset____lists_by_largest_element_first() {
    let given = ksubset(2, 4);

    let got = elements_in_tlc_order(&given, arena()).unwrap();

    let want = sets(&[&[1, 2], &[1, 3], &[2, 3], &[1, 4], &[2, 4], &[3, 4]]);
    assert!(same(got, &want));
}

#[test]
fn elements____ksubset____lists_in_the_order_of_sets() {
    let given = ksubset(3, 5);

    let got = elements(&given, arena()).unwrap();

    let want = sets(&[
        &[1, 2, 3],
        &[1, 2, 4],
        &[1, 2, 5],
        &[1, 3, 4],
        &[1, 3, 5],
        &[1, 4, 5],
        &[2, 3, 4],
        &[2, 3, 5],
        &[2, 4, 5],
        &[3, 4, 5],
    ]);
    assert!(same(got, &want));
}

#[test]
fn elements_in_tlc_order____other_sets____are_normalized() {
    let given = set(vec![int(3), int(1), int(2)]);

    let got = elements_in_tlc_order(&given, arena()).unwrap();

    assert!(same(got, &[int(1), int(2), int(3)]));
}

#[test]
fn cardinality____ksubset____is_the_binomial_coefficient() {
    let given = [ksubset(2, 4), ksubset(0, 3), ksubset(3, 3), ksubset(10, 20)];

    let got: Vec<_> = given.iter().map(|s| cardinality(s).unwrap()).collect();

    assert_eq!(got, [Some(6), Some(1), Some(1), Some(184_756)]);
}

#[test]
fn cardinality____ksubset_past_its_set____is_refused_as_tlc_words_it() {
    let given = [ksubset(4, 3), ksubset(-1, 3)];

    let got: Vec<_> = given
        .iter()
        .map(|s| cardinality(s).unwrap_err().to_string())
        .collect();

    assert_eq!(got, ["k=4 and n=3", "k=-1 and n=3"]);
}

#[test]
fn contains____ksubset____checks_size_and_members() {
    let given = ksubset(2, 3);

    let got = [
        contains(&given, &set(vec![int(1), int(3)]), arena()).unwrap(),
        contains(&given, &set(vec![int(1)]), arena()).unwrap(),
        contains(&given, &set(vec![int(1), int(7)]), arena()).unwrap(),
        contains(&ksubset(4, 3), &set(vec![int(1)]), arena()).unwrap(),
    ];

    assert_eq!(got, [true, false, false, false]);
}
