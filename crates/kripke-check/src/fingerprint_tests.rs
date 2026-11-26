#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::Path;

use kripke_eval::Model;
use kripke_value::{Bump, Pairs, Symbol, Value, permute};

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

fn symmetric() -> Model {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let xml = std::fs::read_to_string(root.join("crates/kripke-sany/tests/fixtures/Symmetric.xml"))
        .unwrap();
    let config = kripke_cfg::read(&root.join("tests/specs/Symmetric.cfg")).unwrap();
    Model::new(kripke_sany::from_xml(&xml).unwrap(), &config).unwrap()
}

fn proc(model: &Model, name: &str) -> Value<'static> {
    Value::Model {
        name: model.symbols().get(name).unwrap(),
        typ: None,
    }
}

/// Every permutation of `p1`, `p2`, `p3` as a renaming.
fn all_perms(model: &Model) -> Vec<Vec<(Symbol, Value<'static>)>> {
    let names = ["p1", "p2", "p3"];
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    orders
        .iter()
        .map(|o| {
            (0..3)
                .map(|i| {
                    (
                        model.symbols().get(names[i]).unwrap(),
                        proc(model, names[o[i]]),
                    )
                })
                .collect()
        })
        .collect()
}

/// `[p1 |-> a, p2 |-> b, p3 |-> c]`.
fn pc<'v>(model: &Model, values: [i32; 3], arena: &'v Bump) -> Value<'v> {
    let mut pairs = Pairs::new_in(arena);
    for (i, v) in values.iter().enumerate() {
        pairs.push((proc(model, ["p1", "p2", "p3"][i]), Value::Int(*v)));
    }
    Value::function(pairs).unwrap()
}

#[test]
fn of____symmetric____is_the_least_fingerprint_of_the_whole_images() {
    let model = symmetric();
    let arena = Bump::new();
    let perms = all_perms(&model);
    let state = [pc(&model, [3, 1, 2], &arena), Value::Int(7)];
    let plain = Fingerprinter::new(0, Vec::new());
    let expected = perms
        .iter()
        .map(|perm| {
            let image: Vec<Value> = state
                .iter()
                .map(|v| permute(v, perm, &arena).unwrap())
                .collect();
            plain.of(&model, &image, &arena).unwrap()
        })
        .min()
        .unwrap();

    let got = Fingerprinter::new(0, perms)
        .of(&model, &state, &arena)
        .unwrap();

    assert_eq!(got, expected);
}

#[test]
fn of____symmetric____is_the_same_for_symmetric_states() {
    let model = symmetric();
    let arena = Bump::new();
    let fp = Fingerprinter::new(0, all_perms(&model));

    let got = (
        fp.of(&model, &[pc(&model, [3, 1, 2], &arena)], &arena)
            .unwrap(),
        fp.of(&model, &[pc(&model, [1, 2, 3], &arena)], &arena)
            .unwrap(),
        fp.of(&model, &[pc(&model, [1, 1, 3], &arena)], &arena)
            .unwrap(),
    );

    assert_eq!(got.0, got.1);
    assert_ne!(got.0, got.2);
}

#[test]
fn of_successor____symmetric_with_the_parents_images____equals_of() {
    let model = symmetric();
    let arena = Bump::new();
    let fp = Fingerprinter::new(0, all_perms(&model));
    let parent = [
        pc(&model, [1, 2, 3], &arena),
        Value::Int(7),
        proc(&model, "p2"),
    ];
    let images = fp.images(&model, &parent, None, &arena).unwrap();
    let successors = [
        [parent[0], Value::Int(8), parent[2]],
        [pc(&model, [2, 2, 3], &arena), parent[1], parent[2]],
        [parent[0], parent[1], proc(&model, "p3")],
        parent,
    ];

    for state in successors {
        let mut hashes = Vec::new();
        let got = fp
            .of_successor(&model, &parent, &images, &state, &mut hashes, &arena)
            .unwrap();

        assert_eq!(got, fp.of(&model, &state, &arena).unwrap());
        assert_eq!(hashes, fp.images(&model, &state, None, &arena).unwrap());
    }
}
