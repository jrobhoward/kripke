#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};

use super::Oracle;
use crate::manifest::Model;

fn model() -> Model {
    Model {
        id: "Crashes".to_owned(),
        spec: PathBuf::from("/corpus/specs/Lock.tla"),
        config: PathBuf::from("/corpus/specs/Crashes.cfg"),
        options: vec!["-deadlock".to_owned()],
        tlc_properties: Vec::new(),
        expected: None,
        workdir: None,
    }
}

#[test]
fn invocation____tlc____runs_jar_in_spec_directory() {
    let oracle = Oracle::Tlc {
        java: PathBuf::from("java"),
        jar: PathBuf::from("/opt/tla2tools.jar"),
        heap: Some("12g".to_owned()),
        class_path: Vec::new(),
        library: None,
    };

    let got = oracle.invocation(&model(), 1, Path::new("/scratch/m1"));

    assert_eq!(got.cwd, Path::new("/corpus/specs"));
    assert_eq!(
        got.display(),
        "java -XX:+UseParallelGC -Xmx12g -jar /opt/tla2tools.jar -workers 1 -noGenerateSpecTE \
         -metadir /scratch/m1 -deadlock -config /corpus/specs/Crashes.cfg Lock.tla"
    );
}

#[test]
fn invocation____tlc_with_java_properties____gives_them_to_java_only() {
    let tlc = Oracle::Tlc {
        java: PathBuf::from("java"),
        jar: PathBuf::from("/opt/tla2tools.jar"),
        heap: None,
        class_path: Vec::new(),
        library: None,
    };
    let kripke = Oracle::Kripke {
        binary: PathBuf::from("/k/kripke"),
    };
    let model = Model {
        tlc_properties: vec!["-Dtlc2.tool.impl.Tool.cdot=true".to_owned()],
        ..model()
    };

    let (t, k) = (
        tlc.invocation(&model, 1, Path::new("/scratch/m1")),
        kripke.invocation(&model, 1, Path::new("/scratch/m1")),
    );

    assert!(
        t.display()
            .starts_with("java -XX:+UseParallelGC -Dtlc2.tool.impl.Tool.cdot=true -jar"),
        "{}",
        t.display()
    );
    assert!(!k.display().contains("cdot"), "{}", k.display());
}

#[test]
fn invocation____tlc_with_a_class_path____runs_tlc2_tlc_with_the_library() {
    let oracle = Oracle::Tlc {
        java: PathBuf::from("java"),
        jar: PathBuf::from("/opt/tla2tools.jar"),
        heap: None,
        class_path: vec![PathBuf::from("/opt/cm.jar")],
        library: Some("/opt/tlaps".into()),
    };
    let cp = std::env::join_paths(["/opt/tla2tools.jar", "/opt/cm.jar"]).unwrap();

    let got = oracle.invocation(&model(), 1, Path::new("/scratch/m1"));

    assert_eq!(
        got.display(),
        format!(
            "java -XX:+UseParallelGC -DTLA-Library=/opt/tlaps -cp {} tlc2.TLC -workers 1 \
             -noGenerateSpecTE -metadir /scratch/m1 -deadlock \
             -config /corpus/specs/Crashes.cfg Lock.tla",
            cp.to_string_lossy()
        )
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
         -config /corpus/specs/Crashes.cfg Lock.tla"
    );
}

#[test]
fn invocation____manyan____passes_only_the_options_it_takes() {
    let oracle = Oracle::Manyan {
        binary: PathBuf::from("/m/manyan"),
    };

    let got = oracle.invocation(&model(), 2, Path::new("/scratch/m3"));

    assert_eq!(got.cwd, Path::new("/corpus/specs"));
    assert_eq!(
        got.display(),
        "/m/manyan -workers 2 -deadlock -config /corpus/specs/Crashes.cfg Lock.tla"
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
    assert_eq!(got.cwd, Path::new("/corpus/specs"));
}

#[test]
fn invocation____a_working_directory____runs_there_with_the_whole_spec_path() {
    let oracle = Oracle::Kripke {
        binary: PathBuf::from("/bin/kripke"),
    };
    let model = Model {
        workdir: Some(PathBuf::from("/examples")),
        spec: PathBuf::from("/examples/specifications/ewd998/EWD998ChanTrace.tla"),
        config: PathBuf::from("/examples/specifications/ewd998/EWD998ChanTrace.cfg"),
        options: Vec::new(),
        tlc_properties: Vec::new(),
        ..model()
    };

    let got = oracle.invocation(&model, 8, Path::new("/scratch/m1"));

    assert_eq!(got.cwd, Path::new("/examples"));
    assert_eq!(
        got.display(),
        "/bin/kripke -workers 8 -noGenerateSpecTE -metadir /scratch/m1 \
         -config /examples/specifications/ewd998/EWD998ChanTrace.cfg \
         /examples/specifications/ewd998/EWD998ChanTrace.tla"
    );
}
