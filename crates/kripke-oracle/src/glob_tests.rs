#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::matches;

#[test]
fn matches____literal____matches_only_itself() {
    let pattern = "L1_Safe";

    let got = (
        matches(pattern, "L1_Safe"),
        matches(pattern, "L1_Safer"),
        matches(pattern, "L1_Saf"),
    );

    assert_eq!(got, (true, false, false));
}

#[test]
fn matches____trailing_star____matches_any_suffix() {
    let pattern = "L2_*";

    let got = (
        matches(pattern, "L2_"),
        matches(pattern, "L2_Crashes_Fixed1"),
        matches(pattern, "L1_Safe"),
    );

    assert_eq!(got, (true, true, false));
}

#[test]
fn matches____inner_stars____backtrack() {
    let pattern = "DrF_*_Site*1";

    let got = (
        matches(pattern, "DrF_Apart_Site1"),
        matches(pattern, "DrF_Apart_Site_holds1"),
        matches(pattern, "DrF_Apart_Site1_Link"),
    );

    assert_eq!(got, (true, true, false));
}

#[test]
fn matches____lone_star____matches_everything() {
    let pattern = "*";

    let got = (matches(pattern, ""), matches(pattern, "anything"));

    assert_eq!(got, (true, true));
}
