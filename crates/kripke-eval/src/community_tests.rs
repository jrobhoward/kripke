#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{
    Cm, Json, bind, binomial, bitwise, chi_square_rejects, gcd, next_permutation, parse_int,
};

#[test]
fn bitwise____as_tlc_s_override____computes_on_32_bits() {
    let cases: &[(Cm, i32, i32, i32)] = &[
        (Cm::BitAnd, 12, 10, 8),
        (Cm::BitOr, 12, 10, 14),
        (Cm::BitXor, 12, 10, 6),
        (Cm::BitNot, 12, 0, 3),
        (Cm::BitNot, 0, 0, 0),
        (Cm::BitNot, -1, 0, 0),
        (Cm::BitNot, 1_073_741_824, 0, 1_073_741_823),
        (Cm::ShiftR, 12, 2, 3),
        (Cm::ShiftR, -8, 1, 2_147_483_644),
        (Cm::ShiftR, 1, 33, 0),
        (Cm::ShiftR, -1, 0, -1),
    ];

    for &(op, a, b, want) in cases {
        let got = bitwise(op, a, b);

        assert_eq!(got, want);
    }
}

#[test]
fn binomial____probed_values____are_tlc_s() {
    let cases: &[(i32, i32, Option<i32>)] = &[
        (5, 2, Some(10)),
        (2, 3, Some(0)),
        (0, 0, Some(1)),
        (0, 2, Some(0)),
        (5, 4, Some(5)),
        (33, 16, Some(1_166_803_110)),
        (30, 15, Some(155_117_520)),
        (40, 20, None),
        (100_000, 2, None),
    ];

    for &(n, k, want) in cases {
        let got = binomial(n, k);

        assert_eq!(got, want);
    }
}

#[test]
fn parse_int____as_java_reads_it____accepts_a_sign_and_digits() {
    let cases: &[(&str, Option<i32>)] = &[
        ("42", Some(42)),
        ("-17", Some(-17)),
        ("+5", Some(5)),
        ("-007", Some(-7)),
        ("-2147483648", Some(i32::MIN)),
        ("2147483648", None),
        (" 4", None),
        ("x", None),
        ("-", None),
        ("", None),
    ];

    for &(text, want) in cases {
        let got = parse_int(text);

        assert_eq!(got, want);
    }
}

#[test]
fn gcd____of_two_integers____is_never_negative() {
    let cases: &[(i32, i32, Option<i32>)] = &[
        (2, 0, Some(2)),
        (4, -2, Some(2)),
        (0, 0, Some(0)),
        (1_048_576, 2, Some(2)),
        (i32::MIN, 0, None),
    ];

    for &(a, b, want) in cases {
        let got = gcd(a, b);

        assert_eq!(got, want);
    }
}

#[test]
fn chi_square_rejects____probed_counts____decide_as_tlc() {
    let cases: &[(&[f64], &[i64], f64, bool)] = &[
        (&[10.0, 10.0], &[9, 11], 0.05, false),
        (&[10.0, 10.0], &[1, 19], 0.05, true),
        (&[1.0, 1.0, 1.0], &[30, 33, 37], 0.05, false),
        (&[1.0, 1.0, 1.0], &[10, 30, 60], 0.05, true),
        (&[5.0, 5.0], &[3, 7], 0.5, true),
        (&[50.0, 50.0], &[40, 60], 0.05, true),
        (&[50.0, 50.0], &[41, 59], 0.05, false),
        (&[50.0, 50.0], &[40, 60], 0.04, false),
    ];

    for &(expected, observed, alpha, want) in cases {
        let got = chi_square_rejects(expected, observed, alpha).unwrap();

        assert_eq!(got, want);
    }
}

#[test]
fn chi_square_rejects____bad_input____is_refused_in_commons_math_s_words() {
    let cases: &[(&[f64], &[i64], f64, &str)] = &[
        (
            &[10.0, 10.0],
            &[9, 11],
            0.6,
            "out of bounds significance level 0.6, must be between 0 and 0.5",
        ),
        (&[10.0], &[10], 0.05, "shape (0)"),
        (
            &[0.0, 10.0],
            &[1, 9],
            0.05,
            "0 is smaller than, or equal to, the minimum (0)",
        ),
    ];

    for &(expected, observed, alpha, want) in cases {
        let got = chi_square_rejects(expected, observed, alpha).unwrap_err();

        assert_eq!(got, want);
    }
}

#[test]
fn next_permutation____from_sorted____walks_every_order_once() {
    let mut order = vec![0, 1, 2];
    let mut seen = vec![order.clone()];

    while next_permutation(&mut order) {
        seen.push(order.clone());
    }

    assert_eq!(seen.len(), 6);
    assert_eq!(seen.last().unwrap(), &vec![2, 1, 0]);
}

#[test]
fn bind____module_name_and_arity____as_tlc_binds_its_overrides() {
    let cases: &[(&str, &str, usize, Option<Cm>)] = &[
        ("SequencesExt", "SetToSeq", 1, Some(Cm::SetToSeq)),
        ("Bitwise", "And", 4, Some(Cm::BitAnd)),
        ("Json", "ToJsonObject", 1, Some(Cm::ToJson(Json::Object))),
        ("Combinatorics", "factorial", 1, None),
        ("SequencesExt", "SetToSeq", 2, None),
        ("Spec", "SetToSeq", 1, None),
    ];

    for &(module, name, arity, want) in cases {
        let got = bind(module, name, arity);

        assert_eq!(got, want);
    }
}
