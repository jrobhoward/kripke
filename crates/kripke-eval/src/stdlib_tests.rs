#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use kripke_value::{Value, tlc_eq};

use super::{StdOp, apply};

fn run(op: StdOp, args: &[Value]) -> Result<Value, String> {
    apply(op, args, &mut |_| {})
}

fn int(n: i32) -> Value {
    Value::Int(n)
}

fn seq(items: &[i32]) -> Value {
    Value::tuple(items.iter().copied().map(Value::Int).collect())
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

        assert!(tlc_eq(&got, &int(expected)).unwrap(), "{op:?}({a}, {b})");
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

    assert!(got.unwrap_err().contains("overflow"));
}

#[test]
fn apply____sequences____behave_as_tlc() {
    let s = seq(&[1, 2, 3]);

    let got = [
        run(StdOp::Len, std::slice::from_ref(&s)).unwrap(),
        run(StdOp::Head, std::slice::from_ref(&s)).unwrap(),
        run(StdOp::Tail, std::slice::from_ref(&s)).unwrap(),
        run(StdOp::Append, &[s.clone(), int(4)]).unwrap(),
        run(StdOp::SubSeq, &[s.clone(), int(2), int(3)]).unwrap(),
        run(StdOp::SubSeq, &[s.clone(), int(3), int(2)]).unwrap(),
        run(StdOp::Concat, &[s.clone(), seq(&[9])]).unwrap(),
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
        assert!(tlc_eq(g, e).unwrap());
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
    let f = Value::function(vec![(int(1), int(10))]).unwrap();
    let g = Value::function(vec![(int(1), int(99)), (int(2), int(20))]).unwrap();

    let got = run(StdOp::Merge, &[f, g]).unwrap();

    assert!(tlc_eq(&got, &seq(&[10, 20])).unwrap());
}

#[test]
fn apply____permutations____gives_every_bijection() {
    let set = Value::set(vec![int(1), int(2), int(3)]).unwrap();

    let got = run(StdOp::Permutations, &[set]).unwrap();

    assert_eq!(kripke_value::cardinality(&got).unwrap(), Some(6));
}
