#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{Symbols, model_type};

#[test]
fn intern____same_text____gives_same_symbol() {
    let mut symbols = Symbols::new();

    let (a, b) = (symbols.intern("Primary"), symbols.intern("Primary"));

    assert_eq!(a, b);
    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols.text(a), "Primary");
}

#[test]
fn intern____order____decides_comparison_not_text() {
    let mut symbols = Symbols::new();

    let z = symbols.intern("z");
    let a = symbols.intern("a");

    assert!(z < a);
}

#[test]
fn model_type____names____follow_tlc_rule() {
    let names = ["A_x", "AB", "A_", "Ax_y", "a_bc", "A"];

    let got: Vec<_> = names.iter().map(|n| model_type(n)).collect();

    assert_eq!(got, [Some(b'A'), None, None, None, Some(b'a'), None]);
}
