#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use proptest::prelude::*;

use super::read;

fn u64s(values: &[u64]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn read____a_state_with_billions_of_steps_and_no_bytes____is_none_not_an_abort() {
    // No table entries, one state's steps, of a count the bytes cannot hold.
    let bytes = u64s(&[0, 1, u64::MAX - 1]);

    let got = read(&bytes);

    assert!(got.is_none());
}

#[test]
fn read____an_empty_graph____is_a_graph() {
    let bytes = u64s(&[0, 0, 0, 0]);

    let got = read(&bytes);

    assert!(got.is_some());
}

#[test]
fn read____bytes_left_over____is_none() {
    let mut bytes = u64s(&[0, 0, 0, 0]);
    bytes.push(7);

    let got = read(&bytes);

    assert!(got.is_none());
}

proptest! {
    #[test]
    fn read____any_bytes____never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = read(&bytes);
    }

    #[test]
    fn read____counts_then_any_bytes____never_panic(
        counts in proptest::collection::vec(prop_oneof![Just(0u64), Just(1), Just(2), Just(u64::MAX - 1), any::<u64>()], 1..8),
        tail in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        let mut bytes = u64s(&counts);
        bytes.extend(tail);
        let _ = read(&bytes);
    }
}
