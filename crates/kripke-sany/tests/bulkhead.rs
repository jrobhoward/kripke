//! Every specification of the `bulkhead` corpus (ROADMAP "Test suites")
//! exports through SANY and converts, and every definition of its root
//! module prints. Runs when `KRIPKE_CORPUS_BULKHEAD` names a bulkhead
//! checkout and `KRIPKE_TLC_JAR` names tla2tools.jar (with `java` on
//! `PATH`); skips, saying so, otherwise.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::env;
use std::path::PathBuf;

use kripke_sany::Sany;

/// The bulkhead corpus's specifications.
const SPECS: [&str; 7] = [
    "docs/tla/FailoverL1.tla",
    "docs/tla/FailoverL2.tla",
    "docs/tla/DrFailover.tla",
    "docs/tla/DrReplication.tla",
    "spikes/s12/RemoteLinks.tla",
    "spikes/s16/Failover.tla",
    "spikes/s20/PairReplication.tla",
];

#[test]
fn bulkhead_corpus____every_spec____converts_and_prints() {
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

    for spec_path in SPECS {
        let spec = sany.load(&root.join(spec_path), &[]).unwrap();

        let module = spec.root_module();
        let own: Vec<_> = module
            .defs
            .iter()
            .filter(|&&d| spec.def(d).module == spec.root)
            .collect();
        for &&def in &own {
            assert!(!spec.show_def(def).to_string().is_empty());
        }
        assert!(!module.variables.is_empty(), "{spec_path}: no variables");
        assert!(!own.is_empty(), "{spec_path}: no definitions");
        eprintln!(
            "{spec_path}: {} constants, {} variables, {} definitions of its own, {} in all, {} modules",
            module.constants.len(),
            module.variables.len(),
            own.len(),
            spec.defs.len(),
            spec.modules.len()
        );
    }
}
