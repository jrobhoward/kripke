//! Modules found in library directories, and SANY's own message when one
//! is not. Runs when `KRIPKE_TLC_JAR` names tla2tools.jar (with `java` on
//! `PATH`); skips, saying so, otherwise.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::env;
use std::fs;
use std::path::PathBuf;

use kripke_sany::Sany;

#[test]
fn export____module_in_a_library____is_found_there_and_named_when_not() {
    let Some(jar) = env::var_os("KRIPKE_TLC_JAR") else {
        eprintln!("skipped: KRIPKE_TLC_JAR is not set");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let (spec_dir, library) = (tmp.path().join("spec"), tmp.path().join("lib"));
    fs::create_dir_all(&spec_dir).unwrap();
    fs::create_dir_all(&library).unwrap();
    fs::write(
        spec_dir.join("Main.tla"),
        "---- MODULE Main ----\nEXTENDS Lib\nVARIABLE x\nInit == x = Two\n====\n",
    )
    .unwrap();
    fs::write(
        library.join("Lib.tla"),
        "---- MODULE Lib ----\nTwo == 2\n====\n",
    )
    .unwrap();
    let sany = Sany {
        java: PathBuf::from("java"),
        jar: PathBuf::from(jar),
    };
    let main = spec_dir.join("Main.tla");

    let without = sany.export(&main, &[]);
    let with = sany.export(&main, std::slice::from_ref(&library));

    let message = without.unwrap_err().to_string();
    assert!(
        message.contains("Cannot find source file for module Lib"),
        "{message}"
    );
    assert!(with.unwrap().contains("Lib"));
}
