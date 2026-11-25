#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::time::Duration;

use proptest::prelude::*;

use super::{about, bytes, count, duration, rate};

#[test]
fn count____below_a_thousand____has_no_separator() {
    let got = [count(0), count(7), count(999)];

    assert_eq!(got, ["0", "7", "999"]);
}

#[test]
fn count____billions____groups_by_three() {
    let got = count(5_786_226_695);

    assert_eq!(got, "5,786,226,695");
}

#[test]
fn rate____fraction_and_negative____round_and_clamp() {
    let got = [rate(1_234.6), rate(-3.0)];

    assert_eq!(got, ["1,235", "0"]);
}

#[test]
fn bytes____each_scale____uses_its_unit() {
    let got = [
        bytes(512),
        bytes(1536),
        bytes(21_436_188 * 1024),
        bytes(182_038_941_456),
    ];

    assert_eq!(got, ["512 B", "1.5 KiB", "20.4 GiB", "169.5 GiB"]);
}

#[test]
fn duration____each_scale____shows_its_units() {
    let got = [
        duration(Duration::from_secs(42)),
        duration(Duration::from_secs(245)),
        duration(Duration::from_secs(3 * 3600 + 5 * 60 + 40)),
        duration(Duration::from_secs(2 * 86_400 + 3 * 3600 + 10 * 60 + 9)),
    ];

    assert_eq!(got, ["42s", "4m 05s", "3h 05m 40s", "2d 03h 10m"]);
}

#[test]
fn about____each_scale____uses_its_word() {
    let got = [
        about(950),
        about(12_345),
        about(4_100_000),
        about(5_786_226_695),
    ];

    assert_eq!(got, ["950", "12.3 thousand", "4.1 million", "5.8 billion"]);
}

proptest! {
    #[test]
    fn count____any_number____reads_back_without_its_separators(n in any::<u64>()) {
        let got = count(n);

        prop_assert_eq!(got.replace(',', "").parse::<u64>().unwrap(), n);
        prop_assert!(got.split(',').skip(1).all(|g| g.len() == 3));
    }
}
