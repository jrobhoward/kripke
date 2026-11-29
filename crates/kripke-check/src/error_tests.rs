#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::io;
use std::path::{Path, PathBuf};

use super::{CheckError, ConfigError, StoreError, SymmetryError, TemporalError, Unsupported};

#[test]
fn display____each_kind____is_the_message_it_always_was() {
    let path = Path::new("run/fp-3.bin");
    let cases = [
        (
            StoreError::io(
                path,
                &io::Error::new(io::ErrorKind::StorageFull, "no space left"),
            ),
            "run/fp-3.bin: no space left",
        ),
        (
            StoreError::damaged(path, "block 7 damaged"),
            "run/fp-3.bin: block 7 damaged",
        ),
        (
            StoreError::NoCheckpoint(PathBuf::from("run")),
            "no checkpoint in run",
        ),
        (
            StoreError::Mismatch(
                "the configuration changed since the checkpoint was written".to_owned(),
            ),
            "the configuration changed since the checkpoint was written",
        ),
        (
            StoreError::LogFull {
                limit: 1_099_511_627_775,
            },
            "more than 1099511627775 distinct states, the trace log's limit",
        ),
        (
            StoreError::TableFull {
                variable: "log".to_owned(),
                limit: 4_294_967_294,
            },
            "the variable log has taken more than 4294967294 distinct values, the limit of the \
             queue's table of a variable's values",
        ),
        (StoreError::NoDirectory, "the trace log has no directory"),
    ];

    for (error, message) in cases {
        assert_eq!(error.to_string(), message);
    }
}

#[test]
fn kind____the_systems_error____is_told_from_a_damaged_file_by_kind() {
    let path = Path::new("run/log.bin");
    let full = StoreError::io(
        path,
        &io::Error::new(io::ErrorKind::StorageFull, "no space left"),
    );
    let denied = StoreError::io(
        path,
        &io::Error::new(io::ErrorKind::PermissionDenied, "denied"),
    );
    let damaged = StoreError::damaged(path, "its digest does not match the checkpoint");

    assert_eq!(full.kind(), Some(io::ErrorKind::StorageFull));
    assert_eq!(denied.kind(), Some(io::ErrorKind::PermissionDenied));
    assert_eq!(damaged.kind(), None);
    assert!(matches!(damaged, StoreError::Damaged { .. }));
}

#[test]
fn check_error____a_checkpoint_that_cannot_be_recovered____says_so_before_the_cause() {
    let error = CheckError::Checkpoint(StoreError::NoCheckpoint(PathBuf::from("run")));

    assert_eq!(
        error.to_string(),
        "cannot recover the checkpoint: no checkpoint in run"
    );
}

#[test]
fn display____refusals_of_properties_and_symmetry____are_the_messages_they_always_were() {
    let temporal = [
        (
            TemporalError::Property {
                name: "Live".to_owned(),
                why: Box::new(TemporalError::ActionForm),
            },
            "PROPERTY Live: Temporal formulas containing actions must be of forms <>[]A or []<>A.",
        ),
        (
            TemporalError::TooManyCases(65_536),
            "more than 65536 cases to check",
        ),
        (
            TemporalError::TableauTooLarge(4_096),
            "a tableau of more than 4096 nodes",
        ),
    ];

    let shown: Vec<String> = temporal.iter().map(|(e, _)| e.to_string()).collect();
    let symmetry = SymmetryError::NotModelValues.to_string();

    for (got, (_, expected)) in shown.iter().zip(&temporal) {
        assert_eq!(got, expected);
    }
    assert_eq!(symmetry, "permutations must be of model values");
}

#[test]
fn display____typed_refusals____are_the_messages_they_were_as_text() {
    let cases = [
        (
            CheckError::from(ConfigError::NoDefinition {
                kind: "invariant",
                name: "Inv".to_owned(),
            }),
            "The invariant Inv specified in the configuration file\nis not defined in the \
             specification.",
        ),
        (
            ConfigError::Symmetry {
                name: "Perms".to_owned(),
                why: SymmetryError::NotPermutations,
            }
            .into(),
            "SYMMETRY Perms: not a set of permutations",
        ),
        (
            ConfigError::TooManyGoals(64).into(),
            "-reach: more than 64 goals",
        ),
        (
            ConfigError::NoGoal("Done".to_owned()).into(),
            "-reach: no definition Done",
        ),
        (
            Unsupported::Section("_PERIODIC").into(),
            "not supported: _PERIODIC in the configuration",
        ),
        (
            Unsupported::NoNext.into(),
            "not supported: a specification without a next-state action",
        ),
        (
            Unsupported::Temporal(TemporalError::TooManyCases(65_536)).into(),
            "not supported: more than 65536 cases to check",
        ),
        (
            Unsupported::ReachWith("simulate").into(),
            "not supported: -reach with -simulate",
        ),
    ];

    for (error, expected) in &cases {
        assert_eq!(error.to_string(), *expected);
    }
}

#[test]
fn display____internal_failures____are_not_called_unsupported() {
    let workers = CheckError::Workers {
        workers: 4,
        why: "no threads".to_owned(),
    };
    let panicked = CheckError::WorkerPanicked("simulation");

    assert_eq!(workers.to_string(), "cannot start 4 workers: no threads");
    assert_eq!(
        panicked.to_string(),
        "internal: a simulation worker panicked"
    );
}

#[test]
fn from_eval_error____a_configuration_error____stays_a_configuration_error() {
    let error = CheckError::from(kripke_eval::EvalError::Config(
        kripke_eval::BindError::Unassigned("N".to_owned()),
    ));

    assert_eq!(
        error,
        CheckError::Config(ConfigError::Model(kripke_eval::BindError::Unassigned(
            "N".to_owned()
        )))
    );
}
