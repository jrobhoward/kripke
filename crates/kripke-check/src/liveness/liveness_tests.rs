#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::components::tarjan;

#[test]
fn tarjan____cycle_and_tail____are_apart() {
    // 0 -> 1 -> 2 -> 1, 2 -> 3.
    let succ = |v: usize| match v {
        0 => vec![1],
        1 => vec![2],
        2 => vec![1, 3],
        _ => vec![],
    };

    let got = tarjan(4, succ);

    assert_eq!(got[1], got[2]);
    assert_ne!(got[0], got[1]);
    assert_ne!(got[3], got[1]);
    assert_ne!(got[0], got[3]);
}

#[test]
fn tarjan____long_chain____does_not_recurse() {
    let n = 200_000;

    let got = tarjan(n, |v| if v + 1 < n { vec![v + 1] } else { vec![] });

    assert!(got.iter().all(Option::is_some));
    assert_ne!(got[0], got[n - 1]);
}
