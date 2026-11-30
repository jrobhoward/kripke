#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;
use std::path::Path;

use super::{inputs, parts};
use crate::manifest::Model;

fn model_in(dir: &Path) -> Model {
    fs::write(dir.join("Spec.tla"), "---- MODULE Spec ----\n====\n").unwrap();
    fs::write(dir.join("Helper.tla"), "---- MODULE Helper ----\n====\n").unwrap();
    fs::write(dir.join("A.cfg"), "INIT Init\n").unwrap();
    Model {
        id: "A".to_owned(),
        spec: dir.join("Spec.tla"),
        config: dir.join("A.cfg"),
        options: vec![],
        tlc_properties: Vec::new(),
        expected: None,
        workdir: None,
    }
}

#[test]
fn parts____moved_boundary____changes_digest() {
    let one = parts([b"ab".as_slice(), b"c".as_slice()]);

    let other = parts([b"a".as_slice(), b"bc".as_slice()]);

    assert_ne!(one, other);
}

#[test]
fn inputs____unchanged_files____give_same_digest() {
    let dir = tempfile::tempdir().unwrap();
    let model = model_in(dir.path());

    let got = (inputs(&model).unwrap(), inputs(&model).unwrap());

    assert_eq!(got.0, got.1);
    assert_eq!(got.0.len(), 64);
}

#[test]
fn inputs____neighbouring_module_changed____changes_digest() {
    let dir = tempfile::tempdir().unwrap();
    let model = model_in(dir.path());
    let before = inputs(&model).unwrap();

    fs::write(
        dir.path().join("Helper.tla"),
        "---- MODULE Helper ----\nX == 1\n====\n",
    )
    .unwrap();

    assert_ne!(inputs(&model).unwrap(), before);
}

#[test]
fn inputs____configuration_changed____changes_digest() {
    let dir = tempfile::tempdir().unwrap();
    let model = model_in(dir.path());
    let before = inputs(&model).unwrap();

    fs::write(dir.path().join("A.cfg"), "INIT Init2\n").unwrap();

    assert_ne!(inputs(&model).unwrap(), before);
}
