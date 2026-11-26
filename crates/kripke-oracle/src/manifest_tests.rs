#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;
use std::path::Path;

use super::{load, parse_manifest, select, selected};
use crate::error::OracleError;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

const MANIFEST: &str = r#"
name = "toy"
root_env = "KRIPKE_CORPUS_TOY_UNSET"

[[group]]
dir = "m"
spec = "Spec.tla"
configs = ["Safe*", "Live"]
exclude = ["SafeSim"]

[[group]]
dir = "m"
spec = "Spec.tla"
configs = ["SafeSim"]
options = ["-deadlock"]
"#;

fn toy_corpus(dir: &Path) {
    fs::create_dir_all(dir.join("m")).unwrap();
    for file in [
        "Spec.tla",
        "Safe1.cfg",
        "Safe2.cfg",
        "SafeSim.cfg",
        "Live.cfg",
        "Other.cfg",
    ] {
        fs::write(dir.join("m").join(file), "").unwrap();
    }
    fs::write(dir.join("toy.toml"), MANIFEST).unwrap();
}

#[test]
fn select____include_and_exclude____keep_order() {
    let names = strings(&["Live", "Other", "Safe1", "Safe2", "SafeSim"]);

    let got = select(&names, &strings(&["Safe*", "Live"]), &strings(&["SafeSim"]));

    assert_eq!(got, ["Live", "Safe1", "Safe2"]);
}

#[test]
fn parse_manifest____unknown_field____is_refused() {
    let text = "name = \"x\"\nroot_env = \"Y\"\ncolour = \"blue\"\n";

    let got = parse_manifest(text, Path::new("x.toml"));

    assert!(matches!(got, Err(OracleError::Manifest { .. })));
}

#[test]
fn load____toy_corpus____resolves_groups_with_their_options() {
    let dir = tempfile::tempdir().unwrap();
    toy_corpus(dir.path());

    let got = load(&dir.path().join("toy.toml"), Some(dir.path())).unwrap();

    let ids: Vec<_> = got
        .models
        .iter()
        .map(|m| (m.id.as_str(), m.options.clone()))
        .collect();
    assert_eq!(
        ids,
        [
            ("Live", vec![]),
            ("Safe1", vec![]),
            ("Safe2", vec![]),
            ("SafeSim", strings(&["-deadlock"])),
        ]
    );
    assert_eq!(got.models[0].config, dir.path().join("m/Live.cfg"));
    assert_eq!(got.models[0].spec, dir.path().join("m/Spec.tla"));
}

#[test]
fn load____config_in_two_groups____is_refused() {
    let dir = tempfile::tempdir().unwrap();
    toy_corpus(dir.path());
    let manifest = MANIFEST.replace("configs = [\"SafeSim\"]", "configs = [\"Safe1\"]");
    fs::write(dir.path().join("toy.toml"), manifest).unwrap();

    let got = load(&dir.path().join("toy.toml"), Some(dir.path()));

    assert!(matches!(got, Err(OracleError::DuplicateModel { model, .. }) if model == "Safe1"));
}

#[test]
fn load____missing_spec____is_refused() {
    let dir = tempfile::tempdir().unwrap();
    toy_corpus(dir.path());
    fs::remove_file(dir.path().join("m/Spec.tla")).unwrap();

    let got = load(&dir.path().join("toy.toml"), Some(dir.path()));

    assert!(matches!(got, Err(OracleError::Manifest { .. })));
}

#[test]
fn load____no_root_and_variable_unset____is_refused() {
    let dir = tempfile::tempdir().unwrap();
    toy_corpus(dir.path());

    let got = load(&dir.path().join("toy.toml"), None);

    assert!(
        matches!(got, Err(OracleError::RootUnset { env, .. }) if env == "KRIPKE_CORPUS_TOY_UNSET")
    );
}

#[test]
fn load____group_prefix____names_models_apart() {
    let dir = tempfile::tempdir().unwrap();
    toy_corpus(dir.path());
    let manifest = MANIFEST.replace(
        "configs = [\"SafeSim\"]",
        "configs = [\"Safe1\"]\nprefix = \"again.\"",
    );
    fs::write(dir.path().join("toy.toml"), manifest).unwrap();

    let got = load(&dir.path().join("toy.toml"), Some(dir.path())).unwrap();

    let ids: Vec<_> = got.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["Live", "Safe1", "Safe2", "again.Safe1"]);
}

#[test]
fn load____examples_format____reads_the_checkouts_manifests() {
    let tmp = tempfile::tempdir().unwrap();
    let spec = tmp.path().join("specifications/Toy");
    fs::create_dir_all(&spec).unwrap();
    fs::write(
        spec.join("manifest.json"),
        r#"{"modules": [{"path": "specifications/Toy/Toy.tla", "features": [],
            "models": [{"path": "specifications/Toy/Toy.cfg", "runtime": "00:00:01",
                        "mode": "exhaustive search", "result": "deadlock failure"}]}]}"#,
    )
    .unwrap();
    let manifest = tmp.path().join("examples.toml");
    fs::write(
        &manifest,
        "name = \"ex\"\nroot_env = \"KRIPKE_CORPUS_EX_UNSET\"\nformat = \"tlaplus-examples\"\n",
    )
    .unwrap();

    let got = load(&manifest, Some(tmp.path())).unwrap();

    assert_eq!(got.models.len(), 1);
    assert_eq!(got.models[0].id, "Toy.Toy");
    assert!(got.models[0].expected.is_some());
}

#[test]
fn load____examples_format_with_groups____is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    toy_corpus(tmp.path());
    let manifest = tmp.path().join("toy.toml");
    fs::write(
        &manifest,
        MANIFEST.replace("root_env", "format = \"tlaplus-examples\"\nroot_env"),
    )
    .unwrap();

    let got = load(&manifest, Some(tmp.path()));

    assert!(matches!(got, Err(OracleError::Manifest { .. })));
}

#[test]
fn selected____filters____match_text_or_with_equals_the_whole_name() {
    let f = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();

    let got = [
        selected("ewd998.EWD998Chan", &f(&[])),
        selected("ewd998.EWD998Chan", &f(&["EWD998"])),
        selected("ewd998.EWD998Chan", &f(&["=ewd998.EWD998"])),
        selected("ewd998.EWD998", &f(&["=ewd998.EWD998"])),
        selected("ewd998.EWD998", &f(&["Paxos", "=ewd998.EWD998"])),
    ];

    assert_eq!(got, [true, true, false, true, true]);
}
