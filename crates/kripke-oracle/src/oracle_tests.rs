#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};

use super::Oracle;
use crate::manifest::Model;

fn model() -> Model {
    Model {
        id: "L1_Crashes".to_owned(),
        spec: PathBuf::from("/corpus/docs/tla/FailoverL1.tla"),
        config: PathBuf::from("/corpus/docs/tla/L1_Crashes.cfg"),
        options: vec!["-deadlock".to_owned()],
        expected: None,
    }
}

#[test]
fn invocation____tlc____runs_jar_in_spec_directory() {
    let oracle = Oracle::Tlc {
        java: PathBuf::from("java"),
        jar: PathBuf::from("/opt/tla2tools.jar"),
        heap: Some("12g".to_owned()),
    };

    let got = oracle.invocation(&model(), 1, Path::new("/scratch/m1"));

    assert_eq!(got.cwd, Path::new("/corpus/docs/tla"));
    assert_eq!(
        got.display(),
        "java -XX:+UseParallelGC -Xmx12g -jar /opt/tla2tools.jar -workers 1 -noGenerateSpecTE \
         -metadir /scratch/m1 -deadlock -config /corpus/docs/tla/L1_Crashes.cfg FailoverL1.tla"
    );
}

#[test]
fn invocation____kripke____takes_the_same_options() {
    let oracle = Oracle::Kripke {
        binary: PathBuf::from("/k/kripke"),
    };

    let got = oracle.invocation(&model(), 4, Path::new("/scratch/m2"));

    assert_eq!(
        got.display(),
        "/k/kripke -workers 4 -noGenerateSpecTE -metadir /scratch/m2 -deadlock \
         -config /corpus/docs/tla/L1_Crashes.cfg FailoverL1.tla"
    );
}

#[test]
fn invocation____manyan____passes_only_the_options_it_takes() {
    let oracle = Oracle::Manyan {
        binary: PathBuf::from("/m/manyan"),
    };

    let got = oracle.invocation(&model(), 2, Path::new("/scratch/m3"));

    assert_eq!(got.cwd, Path::new("/corpus/docs/tla"));
    assert_eq!(
        got.display(),
        "/m/manyan -workers 2 -deadlock -config /corpus/docs/tla/L1_Crashes.cfg FailoverL1.tla"
    );
}

#[test]
fn niced____invocation____runs_under_nice() {
    let oracle = Oracle::Kripke {
        binary: PathBuf::from("/k/kripke"),
    };
    let invocation = oracle.invocation(&model(), 1, Path::new("/m"));

    let got = invocation.niced(19);

    assert!(got.display().starts_with("nice -n 19 /k/kripke -workers 1"));
    assert_eq!(got.cwd, Path::new("/corpus/docs/tla"));
}
