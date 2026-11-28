#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use kripke_value::{Bump, LazySet, Pairs, Value, tlc_eq};

use super::{StdOp, apply};

thread_local! {
    static ARENA: &'static Bump = Box::leak(Box::new(Bump::new()));
}

/// The test thread's arena.
fn arena() -> &'static Bump {
    ARENA.with(|a| *a)
}

fn run(op: StdOp, args: &[Value<'static>]) -> Result<Value<'static>, String> {
    apply(op, args, arena(), &mut |_| {}, &|v| format!("{v:?}")).map_err(|e| e.to_string())
}

fn int(n: i32) -> Value<'static> {
    Value::Int(n)
}

fn seq(items: &[i32]) -> Value<'static> {
    Value::Tuple(arena().alloc_slice_fill_iter(items.iter().copied().map(Value::Int)))
}

fn function(pairs: Vec<(Value<'static>, Value<'static>)>) -> Value<'static> {
    Value::function(Pairs::from_iter_in(pairs, arena())).unwrap()
}

#[test]
fn from_name____standard_names____are_recognized_by_name_and_arity() {
    let names = [
        ("+", 2),
        ("-", 2),
        ("-.", 1),
        ("Len", 1),
        ("\\o", 2),
        ("Cardinality", 1),
        ("JavaTime", 0),
    ];

    let got: Vec<StdOp> = names.iter().map(|(n, a)| StdOp::from_name(n, *a)).collect();

    assert_eq!(
        got,
        [
            StdOp::Plus,
            StdOp::Minus,
            StdOp::Neg,
            StdOp::Len,
            StdOp::Concat,
            StdOp::Cardinality,
            StdOp::Unsupported
        ]
    );
}

#[test]
fn apply____div_and_mod____floor_as_tlc_does() {
    let cases = [
        (StdOp::Div, -7, 2, -4),
        (StdOp::Div, 7, -2, -4),
        (StdOp::Div, 7, 2, 3),
        (StdOp::Mod, -7, 2, 1),
        (StdOp::Mod, 7, 3, 1),
    ];

    for (op, a, b, expected) in cases {
        let got = run(op, &[int(a), int(b)]).unwrap();

        assert!(
            tlc_eq(&got, &int(expected), arena()).unwrap(),
            "{op:?}({a}, {b})"
        );
    }
}

#[test]
fn apply____mod_by_non_positive____is_an_error() {
    let args = [int(7), int(0)];

    let got = run(StdOp::Mod, &args);

    assert!(got.unwrap_err().contains("positive"));
}

#[test]
fn apply____overflow____is_an_error_as_in_tlc() {
    let args = [int(i32::MAX), int(1)];

    let got = run(StdOp::Plus, &args);

    assert_eq!(got.unwrap_err(), "Overflow when computing 2147483647+1");
}

#[test]
fn apply____sequences____behave_as_tlc() {
    let s = seq(&[1, 2, 3]);

    let got = [
        run(StdOp::Len, std::slice::from_ref(&s)).unwrap(),
        run(StdOp::Head, std::slice::from_ref(&s)).unwrap(),
        run(StdOp::Tail, std::slice::from_ref(&s)).unwrap(),
        run(StdOp::Append, &[s, int(4)]).unwrap(),
        run(StdOp::SubSeq, &[s, int(2), int(3)]).unwrap(),
        run(StdOp::SubSeq, &[s, int(3), int(2)]).unwrap(),
        run(StdOp::Concat, &[s, seq(&[9])]).unwrap(),
    ];

    let expected = [
        int(3),
        int(1),
        seq(&[2, 3]),
        seq(&[1, 2, 3, 4]),
        seq(&[2, 3]),
        seq(&[]),
        seq(&[1, 2, 3, 9]),
    ];
    for (g, e) in got.iter().zip(expected.iter()) {
        assert!(tlc_eq(g, e, arena()).unwrap());
    }
}

#[test]
fn apply____head_of_empty____is_an_error() {
    let args = [seq(&[])];

    let got = run(StdOp::Head, &args);

    assert!(got.is_err());
}

#[test]
fn apply____merge____keeps_the_left_function_first() {
    let f = function(vec![(int(1), int(10))]);
    let g = function(vec![(int(1), int(99)), (int(2), int(20))]);

    let got = run(StdOp::Merge, &[f, g]).unwrap();

    assert!(tlc_eq(&got, &seq(&[10, 20]), arena()).unwrap());
}

#[test]
fn apply____permutations____gives_every_bijection() {
    let set = Value::set(kripke_value::Values::from_iter_in(
        [int(1), int(2), int(3)],
        arena(),
    ))
    .unwrap();

    let got = run(StdOp::Permutations, &[set]).unwrap();

    assert_eq!(kripke_value::cardinality(&got).unwrap(), Some(6));
}

#[test]
fn apply____empty_record____is_the_empty_sequence_as_in_tlc() {
    let empty = Value::EMPTY_RECORD;

    let got = (
        run(StdOp::Len, &[empty]).unwrap(),
        run(StdOp::Append, &[empty, int(1)]).unwrap(),
    );

    assert!(tlc_eq(&got.0, &int(0), arena()).unwrap(), "{:?}", got.0);
    assert!(
        matches!(got.1, Value::Tuple([Value::Int(1)])),
        "{:?}",
        got.1
    );
}

#[test]
fn apply____print_of_a_set_tlc_cannot_list____is_an_error_printing_nothing() {
    let nat = Value::Lazy(arena().alloc(LazySet::Nat));
    let one = Value::Set(arena().alloc_slice_copy(&[int(1)]));
    let cup = Value::Lazy(arena().alloc(LazySet::Cup(nat, one)));
    let mut printed = 0;
    let mut count = |_: &[Value<'static>]| printed += 1;

    let got = [
        apply(StdOp::PrintT, &[cup], arena(), &mut count, &|_| {
            String::new()
        })
        .is_err(),
        apply(StdOp::Print, &[one, cup], arena(), &mut count, &|_| {
            String::new()
        })
        .is_err(),
        apply(StdOp::PrintT, &[nat], arena(), &mut count, &|_| {
            String::new()
        })
        .is_err(),
    ];

    assert_eq!((got, printed), ([true, true, false], 1));
}
