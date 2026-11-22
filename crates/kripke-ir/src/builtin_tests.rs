#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{BuiltIn, NAMES};

#[test]
fn sany_name____every_builtin____round_trips() {
    let names = NAMES;

    for (name, builtin) in names {
        assert_eq!(BuiltIn::from_sany_name(name), Some(*builtin), "{name}");
        assert_eq!(builtin.sany_name(), *name);
    }
}

#[test]
fn from_sany_name____proof_step____is_not_a_builtin() {
    let name = "$Qed";

    let got = BuiltIn::from_sany_name(name);

    assert_eq!(got, None);
}

#[test]
fn names____table____has_no_duplicates() {
    let names = NAMES;

    for (i, (a, x)) in names.iter().enumerate() {
        for (b, y) in &names[i + 1..] {
            assert!(a != b && x != y, "{a} and {b}");
        }
    }
}
