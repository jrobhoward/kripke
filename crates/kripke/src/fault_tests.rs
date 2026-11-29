#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{out_of_memory, report};

#[test]
fn report____a_fault____says_whose_it_is_and_where_to_send_it() {
    let text = report("0.9.0", "https://example.org/kripke");

    assert!(text.contains("kripke 0.9.0 stopped on a fault of its own"));
    assert!(text.contains("https://example.org/kripke/issues"));
    assert!(text.contains("-recover"));
}

#[test]
fn out_of_memory____an_arena_that_cannot_grow____is_not_reported_as_a_fault() {
    let text = out_of_memory();

    assert!(text.contains("ran out of memory"));
    assert!(!text.contains("fault"));
    assert!(text.contains("-recover"));
}
