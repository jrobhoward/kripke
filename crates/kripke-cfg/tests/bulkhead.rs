//! Every configuration file of the `bulkhead` corpus (ROADMAP "Test suites")
//! parses. Runs when `KRIPKE_CORPUS_BULKHEAD` names a bulkhead checkout;
//! skips, saying so, otherwise.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// The directories of a bulkhead checkout that hold TLA+ models.
const MODEL_DIRS: [&str; 4] = ["docs/tla", "spikes/s12", "spikes/s16", "spikes/s20"];

fn cfg_files(root: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = MODEL_DIRS
        .iter()
        .flat_map(|dir| fs::read_dir(root.join(dir)).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "cfg"))
        .collect();
    files.sort();
    files
}

#[test]
fn bulkhead_corpus____every_cfg_file____parses() {
    let Some(root) = env::var_os("KRIPKE_CORPUS_BULKHEAD").map(PathBuf::from) else {
        eprintln!("skipped: KRIPKE_CORPUS_BULKHEAD is not set");
        return;
    };
    let files = cfg_files(&root);

    let failures: Vec<String> = files
        .iter()
        .filter_map(|path| {
            kripke_cfg::read(path)
                .err()
                .map(|e| format!("{}: {e}", path.display()))
        })
        .collect();

    assert!(!files.is_empty(), "no .cfg files under {}", root.display());
    assert!(
        failures.is_empty(),
        "{} of {} failed:\n{}",
        failures.len(),
        files.len(),
        failures.join("\n")
    );
    eprintln!("{} configuration files parsed", files.len());
}
