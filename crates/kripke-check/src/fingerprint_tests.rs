#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::Path;

use kripke_eval::Model;
use kripke_value::{Bump, Value};

use super::Fingerprinter;

fn counter() -> Model {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let xml = std::fs::read_to_string(root.join("crates/kripke-sany/tests/fixtures/Counter.xml"))
        .unwrap();
    let config = kripke_cfg::read(&root.join("tests/specs/Counter.cfg")).unwrap();
    Model::new(kripke_sany::from_xml(&xml).unwrap(), &config).unwrap()
}

#[test]
fn of____equal_states____give_equal_fingerprints() {
    let model = counter();
    let fp = Fingerprinter::new(0, Vec::new());

    let got = (
        fp.of(&model, &[Value::Int(1)], &Bump::new()).unwrap(),
        fp.of(&model, &[Value::Int(1)], &Bump::new()).unwrap(),
        fp.of(&model, &[Value::Int(2)], &Bump::new()).unwrap(),
    );

    assert_eq!(got.0, got.1);
    assert_ne!(got.0, got.2);
}

#[test]
fn of____other_seed____gives_other_fingerprints() {
    let model = counter();

    let got = (
        Fingerprinter::new(0, Vec::new())
            .of(&model, &[Value::Int(1)], &Bump::new())
            .unwrap(),
        Fingerprinter::new(7, Vec::new())
            .of(&model, &[Value::Int(1)], &Bump::new())
            .unwrap(),
    );

    assert_ne!(got.0, got.1);
}

#[test]
fn collision_estimate____billions____is_negligible_at_128_bits() {
    let n = 8_400_000_000;

    let got = Fingerprinter::collision_estimate(n, 128);

    assert!(got < 1e-18, "{got}");
}

#[test]
fn of_successor____unchanged_variables____give_the_full_fingerprint() {
    let model = counter();
    let fp = Fingerprinter::new(3, Vec::new());
    let parent = [Value::Int(1)];
    let hashes = fp.variables(&model, &parent, &Bump::new()).unwrap();

    let got = (
        fp.of_successor(
            &model,
            &parent,
            &hashes,
            &[Value::Int(1)],
            &mut Vec::new(),
            &Bump::new(),
        )
        .unwrap(),
        fp.of_successor(
            &model,
            &parent,
            &hashes,
            &[Value::Int(2)],
            &mut Vec::new(),
            &Bump::new(),
        )
        .unwrap(),
    );

    assert_eq!(
        got.0,
        fp.of(&model, &[Value::Int(1)], &Bump::new()).unwrap()
    );
    assert_eq!(
        got.1,
        fp.of(&model, &[Value::Int(2)], &Bump::new()).unwrap()
    );
}
