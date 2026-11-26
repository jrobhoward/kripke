//! Bulkhead's layer-1 failover models (docs/tla and spike S16) and a
//! vacuity configuration of each other specification, explored
//! with kripke-eval and compared with TLC's results: TLC 2026.02.28, one
//! worker, 2026-11-22 (kripke-oracle's records). Runs when
//! `KRIPKE_CORPUS_BULKHEAD` names a bulkhead checkout and `KRIPKE_TLC_JAR`
//! names tla2tools.jar (with `java` on `PATH`); skips, saying so,
//! otherwise. Liveness properties are not checked here (`kripke-check` does).

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

mod common;

use std::env;
use std::path::PathBuf;

use common::{Explored, explore};
use kripke_eval::Model;
use kripke_sany::Sany;

/// (directory, spec, config, check deadlock, TLC's result).
fn cases() -> Vec<(&'static str, &'static str, &'static str, bool, Explored)> {
    let pass = |initial, distinct, generated, depth| Explored {
        initial,
        distinct,
        generated,
        depth,
        violation: None,
    };
    let mut cases = Vec::new();
    for (dir, spec, prefix) in [
        ("docs/tla", "FailoverL1.tla", "L1_"),
        ("spikes/s16", "Failover.tla", ""),
    ] {
        let name = |n: &'static str| -> &'static str {
            if prefix.is_empty() {
                n
            } else {
                Box::leak(format!("{prefix}{n}").into_boxed_str())
            }
        };
        cases.push((dir, spec, name("Safe"), true, pass(1, 2728, 20821, 27)));
        cases.push((
            dir,
            spec,
            name("Adversarial"),
            true,
            pass(1, 6096, 47681, 32),
        ));
        cases.push((
            dir,
            spec,
            name("NoLeaseSafe"),
            true,
            pass(1, 2456, 18489, 27),
        ));
        cases.push((dir, spec, name("Crashes"), false, pass(1, 12, 19, 6)));
        cases.push((dir, spec, name("Links"), false, pass(1, 95, 273, 11)));
        cases.push((
            dir,
            spec,
            name("NoLease"),
            true,
            Explored {
                initial: 1,
                distinct: 648,
                generated: 3416,
                depth: 8,
                violation: Some("AtMostOneRunning".to_owned()),
            },
        ));
    }
    // Vacuity configurations across the other specifications: each stops at
    // its predicate's violation, with TLC's counts at that moment. None is
    // run with deadlock checking but L2_Vacuity, as the manifest says.
    let stop = |name: &str, distinct, generated, depth| Explored {
        initial: 1,
        distinct,
        generated,
        depth,
        violation: Some(name.to_owned()),
    };
    cases.push((
        "docs/tla",
        "FailoverL2.tla",
        "L2_Vacuity",
        true,
        stop("NoLeasedRunner", 12619, 15795, 40),
    ));
    cases.push((
        "docs/tla",
        "DrFailover.tla",
        "DrF_Vac_OperatorRun",
        false,
        stop("NoDrRun", 79, 150, 4),
    ));
    cases.push((
        "docs/tla",
        "DrReplication.tla",
        "DrR_Vac_DrWrite",
        false,
        stop("NoDrWrite", 769, 1578, 6),
    ));
    cases.push((
        "docs/tla",
        "DrReplication.tla",
        "DrR_Vac_Loss",
        false,
        stop("NoLoss", 1050, 2126, 7),
    ));
    cases.push((
        "spikes/s20",
        "PairReplication.tla",
        "SyncVac_WriteAfterFailover",
        false,
        stop("NoWriteAfterFailover", 822, 1747, 6),
    ));
    cases.push((
        "spikes/s20",
        "PairReplication.tla",
        "Vac_Truncate",
        false,
        stop("NoTruncate", 7060, 17043, 9),
    ));
    cases.push((
        "spikes/s20",
        "PairReplication.tla",
        "SyncVac_AloneCommit",
        false,
        stop("NoAloneCommit", 52, 77, 4),
    ));
    cases
}

#[test]
fn bulkhead_corpus____layer_one_and_vacuity_configs____give_tlc_counts() {
    let (Some(root), Some(jar)) = (
        env::var_os("KRIPKE_CORPUS_BULKHEAD"),
        env::var_os("KRIPKE_TLC_JAR"),
    ) else {
        eprintln!("skipped: KRIPKE_CORPUS_BULKHEAD and KRIPKE_TLC_JAR are not both set");
        return;
    };
    let root = PathBuf::from(root);
    let sany = Sany {
        java: PathBuf::from("java"),
        jar: PathBuf::from(jar),
    };

    let mut failures = Vec::new();
    for (dir, spec, cfg, check_deadlock, expected) in cases() {
        let config = kripke_cfg::read(&root.join(dir).join(format!("{cfg}.cfg"))).unwrap();
        let model =
            Model::new(sany.load(&root.join(dir).join(spec), &[]).unwrap(), &config).unwrap();

        let got = explore(&model, &config, check_deadlock).unwrap();

        eprintln!("{dir}/{cfg}: {got:?}");
        if got != expected {
            failures.push(format!("{dir}/{cfg}: got {got:?}, TLC {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
