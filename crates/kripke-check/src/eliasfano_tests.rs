#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::collections::BTreeSet;

use proptest::prelude::*;

use super::{contains, encode};

fn coded(keys: &[u128]) -> Vec<u8> {
    let mut out = Vec::new();
    encode(keys, &mut out);
    out
}

#[test]
fn encode____consecutive_keys____take_no_low_bits_and_about_two_bits_each() {
    let keys: Vec<u128> = (1000..2024).collect();

    let bytes = coded(&keys);

    assert_eq!(bytes[0], 0);
    // The byte of low bits, 15 samples of two bytes, about two bits a key.
    assert!(
        bytes.len() <= 1 + 2 * 15 + (2usize * 1023).div_ceil(8),
        "{}",
        bytes.len()
    );
}

#[test]
fn contains____one_key_block____only_that_key() {
    let bytes = coded(&[42]);

    let got = [41, 42, 43].map(|k| contains(&bytes, 42, 1, k).unwrap());

    assert_eq!(got, [false, true, false]);
}

#[test]
fn encode____keys_spread_over_81_bits____take_about_their_spacing_plus_two_bits() {
    // 1,024 keys a step of 2^55 apart: 55 low bits and about 2 high bits
    // each, against the 11 bytes a fixed width takes.
    let keys: Vec<u128> = (0..1024u128)
        .map(|i| (i << 55) + i * 7 + (1 << 80))
        .collect();

    let bytes = coded(&keys);

    let per_key = bytes.len() as f64 / 1023.0;
    assert!(per_key < 7.4, "{per_key}");
    assert_eq!(super::keys(&bytes, keys[0], keys.len()).unwrap(), keys);
}

proptest! {
    #[test]
    fn encode____any_sorted_block____decodes_to_itself_and_answers_as_a_set(
        set in prop::collection::btree_set(0u128..(1u128 << 87), 1..1100),
        probes in prop::collection::vec(0u128..(1u128 << 87), 0..50),
        spread in 0u32..80,
    ) {
        // Keys squeezed into a narrower range too, for blocks with few
        // low bits and long unary runs.
        let keys: Vec<u128> = set.iter().map(|k| k >> spread).collect::<BTreeSet<_>>().into_iter().collect();
        let bytes = coded(&keys);
        let (first, n) = (keys[0], keys.len());

        prop_assert_eq!(super::keys(&bytes, first, n).unwrap(), keys.clone());
        for &k in &keys {
            prop_assert!(contains(&bytes, first, n, k).unwrap());
        }
        let held: BTreeSet<u128> = keys.iter().copied().collect();
        for p in probes.iter().map(|p| p >> spread).chain(keys.iter().map(|k| k + 1)) {
            prop_assert_eq!(contains(&bytes, first, n, p).unwrap(), held.contains(&p));
        }
    }
}

#[test]
fn encode____every_low_bit_width____is_chosen_and_decodes_to_itself() {
    // A run's keys are at most b + 55 = 95 bits.
    let widths = 0..=94u32;

    let got: Vec<(u32, u8, bool)> = widths
        .map(|l| {
            // As many keys as fit under 2^95 at that spacing, up to a
            // sample and one.
            let step = 1u128 << l;
            let n = (1u128 << (95 - l)).min(65);
            let first = 7;
            let keys: Vec<u128> = (0..n).map(|i| first + i * step + i % 2).collect();
            let bytes = coded(&keys);
            let round = super::keys(&bytes, first, keys.len()).as_deref() == Some(&keys[..])
                && keys
                    .iter()
                    .all(|&k| contains(&bytes, first, keys.len(), k) == Some(true));
            (l, bytes[0], round)
        })
        .collect();

    for (l, low, round) in got {
        assert_eq!(u32::from(low), l, "width {l}");
        assert!(round, "width {l}");
    }
}
