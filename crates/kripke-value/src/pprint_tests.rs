#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{WIDTH, ppr};

#[test]
fn ppr____long_record____one_field_to_a_line_as_tlc() {
    let flat = "[alpha |-> 1, beta |-> 2, gamma |-> 3, delta |-> 4, epsilon |-> 5, zeta |-> 6, \
                eta |-> 7, theta |-> 8]";

    let got = ppr(flat, WIDTH);

    assert_eq!(
        got,
        "[ alpha |-> 1,\n  beta |-> 2,\n  gamma |-> 3,\n  delta |-> 4,\n  epsilon |-> 5,\n  \
         zeta |-> 6,\n  eta |-> 7,\n  theta |-> 8 ]"
    );
}

#[test]
fn ppr____long_set_of_tuples____elements_that_fit_stay_whole() {
    let flat = r#"{<<"ten">>, <<"one", "two", "three">>, <<"four", "five", "six">>, <<"seven", "eight", "nine">>}"#;

    let got = ppr(flat, WIDTH);

    assert_eq!(
        got,
        "{ <<\"ten\">>,\n  <<\"one\", \"two\", \"three\">>,\n  <<\"four\", \"five\", \"six\">>,\n  \
         <<\"seven\", \"eight\", \"nine\">> }"
    );
}

#[test]
fn ppr____field_too_long_for_its_line____value_below_its_name() {
    let flat = format!(
        "[a |-> {{{}}}, b |-> 2]",
        (1..=30)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );

    let got = ppr(&flat, 40);

    assert_eq!(
        got.lines().take(3).collect::<Vec<_>>(),
        ["[ a |->", "      { 1,", "        2,"]
    );
    assert!(got.ends_with("30 },\n  b |-> 2 ]"), "{got}");
}

#[test]
fn ppr____short_or_unreadable____printed_as_it_is() {
    let cases = [
        "[a |-> 1]",
        "[alpha_beta |-> 1, gamma_delta |-> 2, epsilon_zeta |-> 3, eta_theta |-> 4, iota |-> 5]",
        "[{1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20} -> BOOLEAN]",
    ];

    let got: Vec<String> = cases.iter().map(|flat| ppr(flat, WIDTH)).collect();

    assert_eq!(got, cases);
}

#[test]
fn ppr____long_function____pairs_joined_by_at_at() {
    let flat = (1..=12)
        .map(|i| format!("{i} :> \"value{i}\""))
        .collect::<Vec<_>>()
        .join(" @@ ");
    let flat = format!("({flat})");

    let got = ppr(&flat, WIDTH);

    assert!(
        got.starts_with("( 1 :> \"value1\" @@\n  2 :> \"value2\" @@\n"),
        "{got}"
    );
    assert!(got.ends_with("  12 :> \"value12\" )"), "{got}");
}
