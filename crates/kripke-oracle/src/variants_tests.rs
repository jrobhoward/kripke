#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{Written, config, fail_at, manifest, wrapper, wrapper_name};

#[test]
fn fail_at____a_depth____is_half_of_it_and_at_least_two() {
    let got: Vec<u64> = [4, 5, 9, 40].into_iter().map(fail_at).collect();

    assert_eq!(got, vec![2, 2, 4, 20]);
}

#[test]
fn wrapper_name____of_a_configuration____is_an_identifier() {
    let got = wrapper_name("Safety-4-processors");

    assert_eq!(got, "C2_Safety_4_processors");
}

#[test]
fn wrapper____of_a_module____extends_it_with_the_invariant() {
    let got = wrapper("C2_MC", "MC", 5);

    assert_eq!(
        got,
        "---- MODULE C2_MC ----\n\\* MC with an invariant that fails at depth 5 (docs/ROADMAP.md, C2).\n\
         EXTENDS MC, TLC\nC2Level == TLCGet(\"level\") < 5\n====\n"
    );
}

#[test]
fn config____of_the_original____adds_the_invariant() {
    let got = config("SPECIFICATION Spec");

    assert_eq!(got, "SPECIFICATION Spec\nINVARIANT C2Level\n");
}

#[test]
fn manifest____of_variants____groups_each_with_its_properties() {
    let written = [
        Written {
            dir: "a.MC".to_owned(),
            name: "C2_MC".to_owned(),
            tlc_properties: vec![],
        },
        Written {
            dir: "b.MC".to_owned(),
            name: "C2_MC".to_owned(),
            tlc_properties: vec!["-Dx=true".to_owned()],
        },
    ];

    let got = manifest(&written, "ROOT");

    assert!(got.contains("root_env = \"ROOT\""), "{got}");
    assert!(
        got.contains(
            "dir = \"a.MC\"\nspec = \"C2_MC.tla\"\nconfigs = [\"C2_MC\"]\nprefix = \"a.MC.\"\n\n"
        ),
        "{got}"
    );
    assert!(
        got.contains("prefix = \"b.MC.\"\ntlc_properties = [\"-Dx=true\"]\n"),
        "{got}"
    );
}
