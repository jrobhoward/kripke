#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{
    Written, config, deadlock_config, extends, fail_at, manifest, replace_specification,
    smaller_config, specification_name, strip_comments, unfair_spec, wrapper, wrapper_name,
};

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
            spec: "C2_MC".to_owned(),
            name: "C2_MC".to_owned(),
            tlc_properties: vec![],
        },
        Written {
            dir: "b.MC".to_owned(),
            spec: "MC".to_owned(),
            name: "C2D_MC".to_owned(),
            tlc_properties: vec!["-Dx=true".to_owned()],
        },
    ];

    let got = manifest(&written, "ROOT");

    assert!(got.contains("root_env = \"ROOT\""), "{got}");
    assert!(
        got.contains(
            "dir = \"a.MC\"\nspec = \"C2_MC.tla\"\nconfigs = [\"C2_MC\"]\nprefix = \"a.MC.\"\n\
             options = [\"-lncheck\", \"final\"]\n\n"
        ),
        "{got}"
    );
    assert!(
        got.contains(
            "spec = \"MC.tla\"\nconfigs = [\"C2D_MC\"]\nprefix = \"b.MC.\"\n\
             options = [\"-lncheck\", \"final\"]\ntlc_properties = [\"-Dx=true\"]\n"
        ),
        "{got}"
    );
}

#[test]
fn deadlock_config____turned_off____is_turned_on() {
    let got = deadlock_config("SPECIFICATION Spec\nCHECK_DEADLOCK\n  FALSE\nINVARIANT Inv\n");

    assert_eq!(
        got.as_deref(),
        Some("SPECIFICATION Spec\nCHECK_DEADLOCK\n  TRUE\nINVARIANT Inv\n")
    );
}

#[test]
fn deadlock_config____only_in_comments____is_none() {
    let got = deadlock_config(
        "SPECIFICATION Spec\n\\* CHECK_DEADLOCK FALSE\n(* CHECK_DEADLOCK FALSE *)\n",
    );

    assert_eq!(got, None);
}

#[test]
fn deadlock_config____turned_on_or_absent____is_none() {
    let got = [
        deadlock_config("SPECIFICATION Spec\nCHECK_DEADLOCK TRUE\n"),
        deadlock_config("SPECIFICATION Spec\n"),
    ];

    assert_eq!(got, [None, None]);
}

#[test]
fn smaller_config____integer_constants____are_one_less() {
    let got = smaller_config("CONSTANTS\n  N = 3\n  M=10 Procs = {1, 2}\n  K = 1\nINIT Init\n");

    assert_eq!(
        got.as_deref(),
        Some("CONSTANTS\n  N = 2\n  M=9 Procs = {1, 2}\n  K = 1\nINIT Init\n")
    );
}

#[test]
fn smaller_config____in_comments_or_none____is_none() {
    let got = [
        smaller_config("\\* N = 3\n(* M = 4 *)\nCONSTANT K = 1\n"),
        smaller_config("CONSTANT P = p\n"),
    ];

    assert_eq!(got, [None, None]);
}

#[test]
fn unfair_spec____fairness_conjuncts____are_taken_out() {
    let module = strip_comments(
        "---- MODULE M ----\nFairness == WF_vars(Next) /\\ SF_vars(A)\n\
         Spec == /\\ Init \\* the start\n        /\\ [][Next]_vars\n        /\\ Fairness\n\
         Other == 1\n====\n",
    );

    let got = unfair_spec("Spec", &[module]);

    assert_eq!(got.as_deref(), Some("(Init) /\\ ([][Next]_vars)"));
}

#[test]
fn unfair_spec____without_fairness____is_none() {
    let module = "Spec == Init /\\ [][Next]_<<x, y>>\n".to_owned();

    let got = unfair_spec("Spec", &[module]);

    assert_eq!(got, None);
}

#[test]
fn replace_specification____of_a_configuration____names_the_new_one() {
    let config = "SPECIFICATION\n    Spec\nPROPERTY Live\n";

    let got = (
        specification_name(config),
        replace_specification(config, "Spec"),
    );

    assert_eq!(got.0.as_deref(), Some("Spec"));
    assert_eq!(got.1, "SPECIFICATION\n    C2FSpec\nPROPERTY Live\n");
}

#[test]
fn extends____a_module____names_the_modules_of_its_extends() {
    let got = extends("---- MODULE M ----\nEXTENDS Naturals, Inner,\n    TLC\nVARIABLE x\n");

    assert_eq!(got, ["Naturals", "Inner", "TLC"]);
}
