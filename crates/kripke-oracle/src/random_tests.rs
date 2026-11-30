#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{Kind, Rng, expressions, instances, nested, specification, symmetric, write};

#[test]
fn rng____a_seed____gives_the_same_numbers_everywhere() {
    let mut rng = Rng::new(1);

    let got: Vec<u64> = (0..3).map(|_| rng.next_u64() % 1000).collect();

    // SplitMix64: fixed by the seed alone, so that a model's seed names it.
    let mut again = Rng::new(1);
    let want: Vec<u64> = (0..3).map(|_| again.next_u64() % 1000).collect();
    assert_eq!(got, want);
    assert_ne!(Rng::new(2).next_u64(), Rng::new(1).next_u64());
}

#[test]
fn rng____ranges____stay_inside_their_bounds() {
    let mut rng = Rng::new(7);

    let values: Vec<i64> = (0..1000).map(|_| rng.range(-3, 5)).collect();

    assert!(values.iter().all(|v| (-3..=5).contains(v)));
    assert!(values.contains(&-3) && values.contains(&5));
}

#[test]
fn expressions____a_seed____makes_one_module_with_its_items() {
    let (module, config) = expressions("RE7", 7, 5, (false, false), None);

    assert_eq!(expressions("RE7", 7, 5, (false, false), None).0, module);
    assert!(module.starts_with("---- MODULE RE7 ----\n"), "{module}");
    assert!(
        module.contains("Next == ~done /\\ done' = TRUE /\\ x' = <<\n"),
        "{module}"
    );
    assert_eq!(module.matches("\n    ").count(), 5, "{module}");
    assert!(config.contains("INVARIANT Shown"), "{config}");
}

#[test]
fn specification____with_liveness____has_properties_in_its_configuration() {
    let (module, config) = specification("RL3", 3, true);

    assert!(
        module.contains("Spec == Init /\\ [][Next]_vars"),
        "{module}"
    );
    assert!(module.contains("Prop0 == "), "{module}");
    assert!(config.contains("PROPERTY Prop0"), "{config}");
    let (plain, plain_config) = specification("RS3", 3, false);
    assert!(!plain.contains("Prop0") && !plain_config.contains("PROPERTY"));
}

#[test]
fn symmetric____a_seed____has_the_processes_permutations_as_symmetry() {
    let (module, config) = symmetric("RY1", 1);

    assert!(module.contains("Perms == Permutations(Procs)"), "{module}");
    assert!(module.contains("Next == \\E p \\in Procs : "), "{module}");
    assert!(config.contains("SYMMETRY Perms") && config.contains("Procs = {p1, p2, p3}"));
}

#[test]
fn expressions____only_one____keeps_that_expression_as_made() {
    let (all, _) = expressions("RE7", 7, 5, (false, false), None);

    let (one, _) = expressions("RE7", 7, 5, (false, false), Some(2));

    let items = |m: &str| {
        m.lines()
            .filter(|l| l.starts_with("    "))
            .map(|l| l.trim_end_matches(',').to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(items(&one), vec![items(&all)[2].clone()]);
}

#[test]
fn write____liveness_models____check_liveness_after_the_search_only() {
    let dir = tempfile::tempdir().unwrap();

    let n = write(Kind::Liveness, (1, 2), None, dir.path(), "X").unwrap();

    let manifest = std::fs::read_to_string(dir.path().join("random.toml")).unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        manifest
            .matches("options = [\"-lncheck\", \"final\"]")
            .count(),
        2,
        "{manifest}"
    );
}

#[test]
fn write____safety_models____have_no_options() {
    let dir = tempfile::tempdir().unwrap();

    write(Kind::Specs, (1, 2), None, dir.path(), "X").unwrap();

    let manifest = std::fs::read_to_string(dir.path().join("random.toml")).unwrap();
    assert!(!manifest.contains("options"), "{manifest}");
}

#[test]
fn specification____with_liveness____has_properties_through_definitions_with_parameters() {
    let modules: Vec<String> = (1..=20)
        .map(|seed| specification(&format!("RL{seed}"), seed, true).0)
        .collect();

    let through = modules.iter().filter(|m| m.contains("PropD")).count();
    assert!(through > 0 && through < modules.len(), "{through}");
    let m = modules.iter().find(|m| m.contains("PropD")).unwrap();
    assert!(
        m.contains("PropD0(p, q) == ") || m.contains("PropD1(p, q) == "),
        "{m}"
    );
}

#[test]
fn instances____of_a_seed____instantiate_the_module_beside_them() {
    let (module, config, inner) = instances("RN5", 5);

    assert!(inner.starts_with("---- MODULE RN5I ----"), "{inner}");
    assert!(
        module.contains("J(k) == INSTANCE RN5I WITH N <- k, a <- z, c <- y"),
        "{module}"
    );
    assert!(module.contains("INSTANCE RN5I WITH N <- "), "{module}");
    assert!(
        config.starts_with("SPECIFICATION Spec\nINVARIANT Inv\nPROPERTY Prop0"),
        "{config}"
    );
}

#[test]
fn write____instances____writes_each_module_beside_its_own() {
    let dir = tempfile::tempdir().unwrap();

    let n = write(Kind::Instances, (1, 2), None, dir.path(), "X").unwrap();

    assert_eq!(n, 2);
    assert!(dir.path().join("RN1I.tla").exists());
    assert!(dir.path().join("RN2.tla").exists());
}

#[test]
fn specification____of_some_seeds____has_an_action_enabled_in_its_invariant() {
    let modules: Vec<String> = (1..=20)
        .map(|seed| specification(&format!("RS{seed}"), seed, false).0)
        .collect();

    let enabled = modules
        .iter()
        .filter(|m| m.contains("Inv == (ENABLED A"))
        .count();
    assert!(enabled > 0 && enabled < modules.len(), "{enabled}");
}

#[test]
fn nested____of_a_seed____changes_its_values_by_except_paths() {
    let modules: Vec<String> = (1..=10)
        .map(|seed| nested(&format!("RX{seed}"), seed).0)
        .collect();

    assert!(modules.iter().all(|m| m.contains("VARIABLES r, g, q")));
    assert!(modules.iter().any(|m| m.contains("EXCEPT ![i][j] = @ + 1")));
    assert!(modules.iter().all(|m| m.contains("Next == A0")));
}

#[test]
fn specification____of_some_seeds____has_an_action_property() {
    let configs: Vec<String> = (1..=20)
        .map(|seed| specification(&format!("RS{seed}"), seed, false).1)
        .collect();

    let stepped = configs
        .iter()
        .filter(|c| c.contains("PROPERTY Step"))
        .count();
    assert!(stepped > 0 && stepped < configs.len(), "{stepped}");
}

#[test]
fn specification____of_some_seeds____has_an_invariant_that_holds_until_a_level() {
    let modules: Vec<String> = (1..=20)
        .map(|seed| specification(&format!("RS{seed}"), seed, false).0)
        .collect();

    let deeper = modules
        .iter()
        .filter(|m| m.contains("Inv == TLCGet(\"level\") < "))
        .count();
    assert!(deeper > 0 && deeper < modules.len(), "{deeper}");
}
