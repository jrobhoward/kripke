//! Every configuration file of tlaplus/Examples (ROADMAP "Test suites")
//! parses, and so does every one under the directories
//! `KRIPKE_CORPUS_OTHER` names, separated as in `PATH`: specifications of
//! the reader's own. Runs when `KRIPKE_CORPUS_EXAMPLES` names a checkout or
//! `KRIPKE_CORPUS_OTHER` is set; skips, saying so, otherwise.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// The `.cfg` files under `dir`, at any depth.
fn cfg_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            cfg_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "cfg") {
            out.push(path);
        }
    }
}

/// Configurations of tlaplus/Examples written for Apalache, which TLC's
/// own reader refuses as kripke's does: a negative number (`NULL = -1`;
/// TLC 2026.02.28: "It was expecting = or <-, but did not find it").
const NOT_TLCS: [&str; 2] = ["APDisruptor_MPMC.cfg", "APDisruptor_SPMC.cfg"];

/// The corpora's roots: the examples' checkout, then the reader's own.
fn roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = env::var_os("KRIPKE_CORPUS_EXAMPLES")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    if let Some(other) = env::var_os("KRIPKE_CORPUS_OTHER") {
        roots.extend(env::split_paths(&other));
    }
    roots
}

#[test]
fn corpora____every_cfg_file____parses() {
    let roots = roots();
    if roots.is_empty() {
        eprintln!("skipped: neither KRIPKE_CORPUS_EXAMPLES nor KRIPKE_CORPUS_OTHER is set");
        return;
    }
    let mut files = Vec::new();
    for root in &roots {
        cfg_files(root, &mut files);
    }
    files.retain(|path| {
        !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| NOT_TLCS.contains(&name))
    });
    files.sort();

    let failures: Vec<String> = files
        .iter()
        .filter_map(|path| {
            kripke_cfg::read(path)
                .err()
                .map(|e| format!("{}: {e}", path.display()))
        })
        .collect();

    assert!(!files.is_empty(), "no .cfg files under {roots:?}");
    assert!(
        failures.is_empty(),
        "{} of {} failed:\n{}",
        failures.len(),
        files.len(),
        failures.join("\n")
    );
    eprintln!("{} configuration files parsed", files.len());
}
