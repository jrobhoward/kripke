#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::matches;

#[test]
fn matches____literal____matches_only_itself() {
    let pattern = "Lock_Safe";

    let got = (
        matches(pattern, "Lock_Safe"),
        matches(pattern, "Lock_Safer"),
        matches(pattern, "Lock_Saf"),
    );

    assert_eq!(got, (true, false, false));
}

#[test]
fn matches____trailing_star____matches_any_suffix() {
    let pattern = "Queue_*";

    let got = (
        matches(pattern, "Queue_"),
        matches(pattern, "Queue_Crashes_Fixed1"),
        matches(pattern, "Lock_Safe"),
    );

    assert_eq!(got, (true, true, false));
}

#[test]
fn matches____inner_stars____backtrack() {
    let pattern = "Raft_*_Site*1";

    let got = (
        matches(pattern, "Raft_Apart_Site1"),
        matches(pattern, "Raft_Apart_Site_holds1"),
        matches(pattern, "Raft_Apart_Site1_Link"),
    );

    assert_eq!(got, (true, true, false));
}

#[test]
fn matches____lone_star____matches_everything() {
    let pattern = "*";

    let got = (matches(pattern, ""), matches(pattern, "anything"));

    assert_eq!(got, (true, true));
}
