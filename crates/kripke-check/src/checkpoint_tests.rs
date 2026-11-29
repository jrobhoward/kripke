#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use kripke_cfg::Config;
use kripke_eval::Model;
use xxhash_rust::xxh3::xxh3_128;

use super::{CHUNK, Checkpointing, FRAME, FrameError, Frames, Hashed, file_digest};
use crate::error::{CheckError, StoreError};
use crate::search::{Event, Options, Outcome, Verdict, check};
use crate::tracelog::LOG_MEM;

fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn model(spec: &str, cfg: &str) -> (Model, Config) {
    let xml =
        fs::read_to_string(repo().join(format!("crates/kripke-sany/tests/fixtures/{spec}.xml")))
            .unwrap();
    let config = kripke_cfg::read(&repo().join(format!("tests/specs/{cfg}.cfg"))).unwrap();
    (
        Model::new(kripke_sany::from_xml(&xml).unwrap(), &config).unwrap(),
        config,
    )
}

/// The `tests/specs` configurations, with deadlock checking as each needs.
const CONFIGS: [(&str, &str, bool); 12] = [
    ("Counter", "Counter", true),
    ("Counter", "CounterSmall", true),
    ("Shapes", "Shapes", false),
    ("Walk", "Walk", false),
    ("Symmetric", "Symmetric", true),
    ("Symmetric", "SymmetricFull", true),
    ("Strings", "Strings", true),
    // Liveness: the behavior graph and the early check go on from the
    // checkpoint.
    ("Live", "LiveCycle", false),
    ("Live", "LiveFair", false),
    ("Live", "LiveStays", false),
    ("Live", "LiveStaysUnfair", false),
    ("Live", "LiveLeadsUnfair", false),
];

fn summary(model: &Model, o: &Outcome) -> String {
    let trace: Vec<String> = o
        .trace
        .iter()
        .map(|s| format!("{} {}", s.label, model.show_state(s.state)))
        .collect();
    format!(
        "{:?} initial {} distinct {} generated {} depth {} left {} trace {:?} {:?} reached {:x}",
        o.verdict, o.initial, o.distinct, o.generated, o.depth, o.left, trace, o.lasso, o.reached
    )
}

fn checkpointing(dir: &Path, inputs: u128) -> Checkpointing {
    Checkpointing {
        dir: dir.to_owned(),
        every: Duration::ZERO,
        inputs: vec![("configuration".to_owned(), inputs)],
    }
}

/// A run in batches of two states, recovering first when `recover`; with
/// `stop_after`, a checkpoint after every batch and a stop after that many
/// (if it has not ended by then), and without, no checkpoints written.
fn run(
    model: &Model,
    config: &Config,
    deadlock: bool,
    dir: &Path,
    recover: bool,
    stop_after: Option<u32>,
) -> Result<Outcome, CheckError> {
    run_with(
        model,
        config,
        deadlock,
        dir,
        recover,
        stop_after,
        (LOG_MEM, FP_BITS),
    )
}

/// The set of seen states' table in the default options' tests: far more
/// slots than the specifications have states.
const FP_BITS: u32 = 20;

/// As [`run`], keeping `memory.0` trace log entries in memory, with a
/// table of 2^`memory.1` slots for the set of seen states.
fn run_with(
    model: &Model,
    config: &Config,
    deadlock: bool,
    dir: &Path,
    recover: bool,
    stop_after: Option<u32>,
    memory: (usize, u32),
) -> Result<Outcome, CheckError> {
    run_watching(
        model,
        config,
        (deadlock, dir, recover, stop_after),
        memory,
        &mut |_| {},
    )
}

/// As [`run_with`], each event also given to `watch`.
fn run_watching(
    model: &Model,
    config: &Config,
    run: (bool, &Path, bool, Option<u32>),
    memory: (usize, u32),
    watch: &mut dyn FnMut(&Event),
) -> Result<Outcome, CheckError> {
    let (deadlock, dir, recover, stop_after) = run;
    let (log_mem, fp_bits) = memory;
    let stop = Arc::new(AtomicBool::new(false));
    let options = Options {
        check_deadlock: deadlock,
        batch: 2,
        checkpoint: Some(Checkpointing {
            every: if stop_after.is_some() {
                Duration::ZERO
            } else {
                Duration::MAX
            },
            ..checkpointing(dir, 7)
        }),
        recover,
        stop: Some(stop.clone()),
        log_mem,
        fp_bits,
        ..Options::default()
    };
    let mut written = 0;
    check(model, config, &options, &mut |event| {
        watch(&event);
        if event == Event::CheckpointWritten {
            written += 1;
            if Some(written) == stop_after {
                stop.store(true, Ordering::Relaxed);
            }
        }
    })
}

fn dir() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    (tmp, dir)
}

#[test]
fn check____stopped_and_recovered_twice____gives_the_uninterrupted_result() {
    for (spec, cfg, deadlock) in CONFIGS {
        let (model, config) = model(spec, cfg);
        let plain = Options {
            check_deadlock: deadlock,
            ..Options::default()
        };
        let expected = summary(
            &model,
            &check(&model, &config, &plain, &mut |_| {}).unwrap(),
        );

        for k in 1..=6 {
            let (_tmp, dir) = dir();
            let first = run(&model, &config, deadlock, &dir, false, Some(k)).unwrap();
            if first.verdict != Verdict::Stopped {
                assert_eq!(summary(&model, &first), expected, "{spec}/{cfg}, no stop");
                break;
            }
            let second = run(&model, &config, deadlock, &dir, true, Some(1)).unwrap();
            let got = if second.verdict == Verdict::Stopped {
                run(&model, &config, deadlock, &dir, true, None).unwrap()
            } else {
                second
            };

            assert_eq!(
                summary(&model, &got),
                expected,
                "{spec}/{cfg}, stopped after {k}"
            );
        }
    }
}

#[test]
fn check____log_on_disk_stopped_and_recovered____gives_the_uninterrupted_result() {
    for (spec, cfg, deadlock) in CONFIGS {
        let (model, config) = model(spec, cfg);
        let plain = Options {
            check_deadlock: deadlock,
            ..Options::default()
        };
        let expected = summary(
            &model,
            &check(&model, &config, &plain, &mut |_| {}).unwrap(),
        );

        for k in 1..=4 {
            let (_tmp, dir) = dir();
            let first = run_with(
                &model,
                &config,
                deadlock,
                &dir,
                false,
                Some(k),
                (3, FP_BITS),
            )
            .unwrap();
            if first.verdict != Verdict::Stopped {
                assert_eq!(summary(&model, &first), expected, "{spec}/{cfg}, no stop");
                break;
            }
            let got = run_with(&model, &config, deadlock, &dir, true, None, (3, FP_BITS)).unwrap();

            assert_eq!(
                summary(&model, &got),
                expected,
                "{spec}/{cfg}, stopped after {k}"
            );
        }
    }
}

#[test]
fn check____queue_on_disk_stopped_and_recovered____gives_the_uninterrupted_result() {
    for (spec, cfg, deadlock) in CONFIGS {
        let (model, config) = model(spec, cfg);
        let plain = Options {
            check_deadlock: deadlock,
            ..Options::default()
        };
        let expected = summary(
            &model,
            &check(&model, &config, &plain, &mut |_| {}).unwrap(),
        );

        for k in 1..=4 {
            // Every block of two states in the queue's files; a
            // checkpoint after each batch, a stop after the k-th.
            let (_tmp, dir) = dir();
            let stop = Arc::new(AtomicBool::new(false));
            let options = |recover: bool| Options {
                check_deadlock: deadlock,
                batch: 2,
                queue_mem: 0,
                checkpoint: Some(Checkpointing {
                    every: if recover {
                        Duration::MAX
                    } else {
                        Duration::ZERO
                    },
                    ..checkpointing(&dir, 7)
                }),
                recover,
                stop: (!recover).then(|| stop.clone()),
                fp_bits: FP_BITS,
                ..Options::default()
            };
            let mut written = 0;
            let first = check(&model, &config, &options(false), &mut |event| {
                if event == Event::CheckpointWritten {
                    written += 1;
                    if written == k {
                        stop.store(true, Ordering::Relaxed);
                    }
                }
            })
            .unwrap();
            if first.verdict != Verdict::Stopped {
                assert_eq!(summary(&model, &first), expected, "{spec}/{cfg}, no stop");
                break;
            }
            // The queue's files went with the stopped run: the checkpoint
            // holds their blocks.
            assert!(
                !files(&dir).iter().any(|f| f.starts_with("queue-")),
                "{:?}",
                files(&dir)
            );

            let got = check(&model, &config, &options(true), &mut |_| {}).unwrap();

            assert_eq!(
                summary(&model, &got),
                expected,
                "{spec}/{cfg}, stopped after {k}"
            );
        }
    }
}

#[test]
fn check____queue_on_disk_without_checkpoints____gives_the_in_memory_result() {
    let mut spilled = 0;
    for (spec, cfg, deadlock) in CONFIGS {
        let (model, config) = model(spec, cfg);
        let (_tmp, dir) = dir();
        let plain = Options {
            check_deadlock: deadlock,
            ..Options::default()
        };
        let on_disk = Options {
            metadir: Some(dir.clone()),
            queue_mem: 0,
            batch: 2,
            ..plain.clone()
        };

        let expected = summary(
            &model,
            &check(&model, &config, &plain, &mut |_| {}).unwrap(),
        );
        let outcome = check(&model, &config, &on_disk, &mut |_| {}).unwrap();
        let got = summary(&model, &outcome);

        assert_eq!(got, expected, "{spec}/{cfg}");
        spilled += usize::from(outcome.spilled.queue_blocks > 0);
        assert!(
            !dir.exists() || files(&dir).is_empty(),
            "{spec}/{cfg}: {:?}",
            files(&dir)
        );
    }
    // All but a model that ends at its initial states.
    assert!(spilled >= 9, "{spilled} of {}", CONFIGS.len());
}

#[test]
fn check____log_on_disk_without_checkpoints____gives_the_in_memory_result() {
    for (spec, cfg, deadlock) in CONFIGS {
        let (model, config) = model(spec, cfg);
        let (_tmp, dir) = dir();
        let plain = Options {
            check_deadlock: deadlock,
            ..Options::default()
        };
        let on_disk = Options {
            metadir: Some(dir.clone()),
            log_mem: 1,
            ..plain.clone()
        };

        let expected = summary(
            &model,
            &check(&model, &config, &plain, &mut |_| {}).unwrap(),
        );
        let outcome = check(&model, &config, &on_disk, &mut |_| {}).unwrap();
        let got = summary(&model, &outcome);

        assert_eq!(got, expected, "{spec}/{cfg}");
        assert!(outcome.spilled.log_entries > 0, "{spec}/{cfg}");
    }
}

#[test]
fn check____seen_states_on_disk_stopped_and_recovered____gives_the_uninterrupted_result() {
    for (spec, cfg, deadlock) in CONFIGS {
        let (model, config) = model(spec, cfg);
        let plain = Options {
            check_deadlock: deadlock,
            ..Options::default()
        };
        let expected = summary(
            &model,
            &check(&model, &config, &plain, &mut |_| {}).unwrap(),
        );

        for k in 1..=4 {
            let (_tmp, dir) = dir();
            let first = run_with(&model, &config, deadlock, &dir, false, Some(k), (3, 4)).unwrap();
            if first.verdict != Verdict::Stopped {
                assert_eq!(summary(&model, &first), expected, "{spec}/{cfg}, no stop");
                break;
            }
            let got = run_with(&model, &config, deadlock, &dir, true, None, (3, 4)).unwrap();

            assert_eq!(
                summary(&model, &got),
                expected,
                "{spec}/{cfg}, stopped after {k}"
            );
        }
    }
}

#[test]
fn check____seen_states_on_disk_without_checkpoints____gives_the_in_memory_result() {
    let mut spilled = 0;
    for (spec, cfg, deadlock) in CONFIGS {
        let (model, config) = model(spec, cfg);
        let (_tmp, dir) = dir();
        let plain = Options {
            check_deadlock: deadlock,
            ..Options::default()
        };
        let on_disk = Options {
            metadir: Some(dir.clone()),
            fp_bits: 4,
            batch: 3,
            ..plain.clone()
        };

        let expected = summary(
            &model,
            &check(&model, &config, &plain, &mut |_| {}).unwrap(),
        );
        let outcome = check(&model, &config, &on_disk, &mut |_| {}).unwrap();
        let got = summary(&model, &outcome);

        assert_eq!(got, expected, "{spec}/{cfg}");
        spilled += usize::from(outcome.spilled.runs > 0);
    }
    // The others have too few states to fill a table of 16 slots.
    assert!(spilled >= 3, "{spilled} configurations wrote runs");
}

/// Checks `model` with a checkpoint every `every`, stopping at the `k`th
/// batch boundary: the outcome, and the checkpoints written.
fn stopped_at(
    model: &Model,
    config: &Config,
    dir: &Path,
    every: Duration,
    k: u32,
) -> (Outcome, u32) {
    let stop = Arc::new(AtomicBool::new(false));
    let options = Options {
        check_deadlock: false,
        batch: 2,
        // A report at every batch boundary, to count them.
        progress_every: Duration::ZERO,
        checkpoint: Some(Checkpointing {
            every,
            ..checkpointing(dir, 7)
        }),
        stop: Some(stop.clone()),
        ..Options::default()
    };
    let (mut boundaries, mut written) = (0, 0);
    let outcome = check(model, config, &options, &mut |event| match event {
        Event::Progress(_) => {
            boundaries += 1;
            if boundaries == k {
                stop.store(true, Ordering::Relaxed);
            }
        }
        Event::CheckpointWritten => written += 1,
        _ => {}
    })
    .unwrap();
    (outcome, written)
}

#[test]
fn check____stopped_before_a_checkpoint_is_due____writes_one_and_recovers_from_the_stop() {
    let (model, config) = model("Walk", "Walk");
    let plain = Options {
        check_deadlock: false,
        ..Options::default()
    };
    let expected = summary(
        &model,
        &check(&model, &config, &plain, &mut |_| {}).unwrap(),
    );

    for k in 1..=5 {
        let (_tmp, dir) = dir();
        // An hour between checkpoints: none is due in this run.
        let (first, written) = stopped_at(&model, &config, &dir, Duration::from_secs(3600), k);

        assert_eq!(first.verdict, Verdict::Stopped, "stop {k}");
        assert_eq!(written, 1, "stop {k}");
        assert!(super::exists(&dir), "stop {k}");
        // The recovered run starts where the first stopped: between them
        // they generate what one run does.
        let second = run(&model, &config, false, &dir, true, None).unwrap();
        assert_eq!(summary(&model, &second), expected, "stop {k}");
    }
}

#[test]
fn check____stopped_without_checkpoints____writes_none() {
    let (model, config) = model("Walk", "Walk");
    let (_tmp, dir) = dir();

    // The interval of a run that only recovers (`-checkpoint 0`).
    let (got, written) = stopped_at(&model, &config, &dir, Duration::MAX, 2);

    assert_eq!(got.verdict, Verdict::Stopped);
    assert_eq!(written, 0);
    assert!(!super::exists(&dir));
}

#[test]
fn check____stopped____says_so_with_what_is_left() {
    let (model, config) = model("Walk", "Walk");
    let (_tmp, dir) = dir();

    let got = run(&model, &config, false, &dir, false, Some(1)).unwrap();

    assert_eq!(got.verdict, Verdict::Stopped);
    assert!(got.left > 0);
}

#[test]
fn recover____log_grown_by_an_unfinished_checkpoint____drops_the_extra_entries() {
    let (model, config) = model("Walk", "Walk");
    let plain = Options {
        check_deadlock: false,
        ..Options::default()
    };
    let expected = summary(
        &model,
        &check(&model, &config, &plain, &mut |_| {}).unwrap(),
    );
    let (_tmp, dir) = dir();
    run(&model, &config, false, &dir, false, Some(2)).unwrap();
    OpenOptions::new()
        .append(true)
        .open(dir.join("log.bin"))
        .unwrap()
        .write_all(&[0xab; 60])
        .unwrap();

    let got = run(&model, &config, false, &dir, true, None).unwrap();

    assert_eq!(summary(&model, &got), expected);
}

fn recover_error(dir: &Path, inputs: u128) -> StoreError {
    let (model, config) = model("Walk", "Walk");
    let options = Options {
        check_deadlock: false,
        checkpoint: Some(checkpointing(dir, inputs)),
        recover: true,
        ..Options::default()
    };
    match check(&model, &config, &options, &mut |_| {}) {
        Err(CheckError::Checkpoint(error)) => error,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn stopped_run(dir: &Path) {
    let (model, config) = model("Walk", "Walk");
    run(&model, &config, false, dir, false, Some(1)).unwrap();
}

#[test]
fn recover____changed_input____is_refused_naming_it() {
    let (_tmp, dir) = dir();
    stopped_run(&dir);

    let got = recover_error(&dir, 8);

    assert_eq!(
        got,
        StoreError::Mismatch(
            "the configuration changed since the checkpoint was written".to_owned()
        )
    );
}

/// Replaces `"field":old` by `"field":new` in the checkpoint's manifest.
fn rewrite_manifest(dir: &Path, field: &str, new: &str) {
    let path = dir.join("checkpoint.json");
    let mut manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    manifest[field] = serde_json::from_str(new).unwrap();
    fs::write(&path, serde_json::to_string(&manifest).unwrap()).unwrap();
}

#[test]
fn recover____another_format____is_refused_naming_both() {
    let (_tmp, dir) = dir();
    stopped_run(&dir);
    rewrite_manifest(&dir, "format", "5");

    let got = recover_error(&dir, 7);

    let StoreError::Mismatch(why) = got else {
        panic!("expected a mismatch, got {got:?}");
    };
    assert!(why.contains("is of format 5"), "{why}");
    assert!(why.contains("reads format 6"), "{why}");
}

#[test]
fn recover____another_revision_of_results____is_refused() {
    let (_tmp, dir) = dir();
    stopped_run(&dir);
    rewrite_manifest(&dir, "results", "0");

    let got = recover_error(&dir, 7);

    let StoreError::Mismatch(why) = got else {
        panic!("expected a mismatch, got {got:?}");
    };
    assert!(why.contains("the run has to start again"), "{why}");
}

#[test]
fn recover____another_version_of_kripke_alone____goes_on() {
    let (model, config) = model("Walk", "Walk");
    let plain = Options {
        check_deadlock: false,
        ..Options::default()
    };
    let expected = summary(
        &model,
        &check(&model, &config, &plain, &mut |_| {}).unwrap(),
    );
    let (_tmp, dir) = dir();
    run(&model, &config, false, &dir, false, Some(2)).unwrap();
    rewrite_manifest(&dir, "kripke", "\"0.0.1\"");

    let got = run(&model, &config, false, &dir, true, None).unwrap();

    assert_eq!(summary(&model, &got), expected);
}

#[test]
fn recover____damaged_states_file____is_refused() {
    let (_tmp, dir) = dir();
    stopped_run(&dir);
    let states = dir.join("states-1.bin");
    let mut bytes = fs::read(&states).unwrap();
    bytes[30] ^= 1;
    fs::write(&states, bytes).unwrap();

    let got = recover_error(&dir, 7);

    assert_eq!(
        got,
        StoreError::Damaged {
            path: states,
            what: "its digest does not match the checkpoint".to_owned()
        }
    );
}

#[test]
fn recover____empty_directory____is_refused() {
    let (_tmp, dir) = dir();

    let got = recover_error(&dir, 7);

    assert_eq!(got, StoreError::NoCheckpoint(dir));
}

#[test]
fn write____second_checkpoint____removes_the_first_states_file() {
    let (model, config) = model("Walk", "Walk");
    let (_tmp, dir) = dir();

    run(&model, &config, false, &dir, false, Some(2)).unwrap();

    assert!(!dir.join("states-1.bin").exists());
    assert!(dir.join("states-2.bin").exists());
    assert!(super::exists(&dir));
}

#[test]
fn recover____runs_the_checkpoint_records____are_reopened_not_written_again() {
    let mut reopened = 0;
    for (spec, cfg, deadlock) in CONFIGS {
        let (model, config) = model(spec, cfg);
        let plain = Options {
            check_deadlock: deadlock,
            ..Options::default()
        };
        let expected = summary(
            &model,
            &check(&model, &config, &plain, &mut |_| {}).unwrap(),
        );
        for k in 2..=6 {
            let (_tmp, dir) = dir();
            let first = run_with(&model, &config, deadlock, &dir, false, Some(k), (3, 4)).unwrap();
            if first.verdict != Verdict::Stopped {
                break;
            }
            let manifest = std::fs::read_to_string(dir.join("checkpoint.json")).unwrap_or_default();
            let run = dir.join("fp-0.bin");
            if !manifest.contains("seen_runs") || !run.is_file() {
                continue;
            }
            let before = (
                std::fs::read(&run).unwrap(),
                std::fs::metadata(&run).unwrap().modified().unwrap(),
            );

            // Read once recovery is done, before the run's end removes it.
            let mut after = None;
            let got = run_watching(
                &model,
                &config,
                (deadlock, &dir, true, None),
                (3, 4),
                &mut |event| {
                    if matches!(event, Event::Recovered { .. }) {
                        after = Some((
                            std::fs::read(&run).unwrap(),
                            std::fs::metadata(&run).unwrap().modified().unwrap(),
                        ));
                    }
                },
            )
            .unwrap();

            assert_eq!(
                summary(&model, &got),
                expected,
                "{spec}/{cfg}, stopped after {k}"
            );
            assert_eq!(Some(before), after, "{spec}/{cfg}: fp-0.bin written again");
            reopened += 1;
        }
    }
    assert!(reopened > 0, "no recovery had runs to reopen");
}

/// The files of `dir`, sorted.
fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn check____finished_with_log_and_runs_on_disk____removes_them() {
    let (_tmp, dir) = dir();
    let (model, config) = model("Walk", "Walk");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("kripke.out"), "kept").unwrap();

    let got = run_with(&model, &config, false, &dir, false, None, (1, 4)).unwrap();

    assert_eq!(got.verdict, Verdict::Pass);
    assert!(
        got.spilled.log_entries > 0 && got.spilled.runs > 0,
        "{got:?}"
    );
    assert_eq!(files(&dir), ["kripke.out"]);
}

#[test]
fn check____stopped____keeps_what_recovery_reads() {
    let (_tmp, dir) = dir();
    let (model, config) = model("Walk", "Walk");

    let got = run_with(&model, &config, false, &dir, false, Some(1), (1, 4)).unwrap();

    assert_eq!(got.verdict, Verdict::Stopped);
    let names = files(&dir);
    for want in ["checkpoint.json", "log.bin", "states-1.bin"] {
        assert!(names.iter().any(|n| n == want), "{names:?}");
    }
}

#[test]
fn is_run_file____each_kind____only_the_run_files() {
    let got: Vec<bool> = [
        "log.bin",
        "checkpoint.json",
        "fp-0.bin",
        "fp-12.idx",
        "states-3.bin",
        "graph-3.bin",
        "kripke.out",
        "fp-.bin",
        "fp-x.bin",
        "states-3.json",
        "MC.out",
    ]
    .iter()
    .map(|n| super::is_run_file(n))
    .collect();

    assert_eq!(
        got,
        [
            true, true, true, true, true, true, false, false, false, false, false
        ]
    );
}

#[test]
fn hashed____written_in_chunks____is_the_bytes_then_their_digest_as_one_buffer_gave() {
    let (_tmp, dir) = dir();
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("states-1.bin");
    let data: Vec<u8> = (0..3 * CHUNK + 12_345)
        .map(|i| (i * 31 % 251) as u8)
        .collect();
    let mut out = Hashed::create(&path).unwrap();

    for piece in data.chunks(4_000) {
        out.buf().extend_from_slice(piece);
        out.spill().unwrap();
    }
    let digest = out.finish().unwrap();

    let mut expected = data.clone();
    expected.extend_from_slice(&xxh3_128(&data).to_le_bytes());
    assert_eq!(digest, xxh3_128(&data));
    assert_eq!(fs::read(&path).unwrap(), expected);
}

/// The frames of the file at `path`, written by [`Hashed::frame`] with
/// nothing before them.
fn frames(path: &Path) -> Frames {
    let (digest, len) = file_digest(path).unwrap().unwrap();
    assert!(digest.is_some());
    Frames {
        reader: std::io::BufReader::new(fs::File::open(path).unwrap()),
        left: len,
        frame: Vec::new(),
        at: 0,
    }
}

/// An item of `n` bytes read back: its length in 4 bytes, then bytes of
/// its number.
fn item(input: &mut &[u8]) -> Result<Vec<u8>, String> {
    let (len, rest) = input.split_first_chunk::<4>().ok_or("no length")?;
    let (bytes, rest) = rest
        .split_at_checked(u32::from_le_bytes(*len) as usize)
        .ok_or("cut short")?;
    *input = rest;
    Ok(bytes.to_vec())
}

#[test]
fn frames____items_of_many_frames____come_back_in_order_one_frame_held() {
    let (_tmp, dir) = dir();
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("states-1.bin");
    // 300 items of 20,000 bytes: about six megabytes, a frame every 53.
    let items: Vec<Vec<u8>> = (0..300u32).map(|i| vec![(i % 251) as u8; 20_000]).collect();
    let mut out = Hashed::create(&path).unwrap();
    for it in &items {
        out.frame()
            .extend_from_slice(&u32::try_from(it.len()).unwrap().to_le_bytes());
        out.frame().extend_from_slice(it);
        out.item_done().unwrap();
    }
    out.finish().unwrap();

    let mut frames = frames(&path);
    let mut got = Vec::new();
    let mut longest = 0;
    while !frames.at_end().ok().unwrap() {
        got.push(frames.item(item).ok().unwrap());
        longest = longest.max(frames.frame.len());
    }

    assert_eq!(got, items);
    assert!((FRAME..FRAME + 20_004).contains(&longest), "{longest}");
    assert!(matches!(frames.item(item), Err(FrameError::Short)));
}

#[test]
fn frames____a_length_the_file_does_not_have____is_cut_short_not_read() {
    let (_tmp, dir) = dir();
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("states-1.bin");
    let mut out = Hashed::create(&path).unwrap();
    // A frame whose length says a gigabyte, then 8 bytes.
    out.buf().extend_from_slice(&(1u64 << 30).to_le_bytes());
    out.buf().extend_from_slice(&[7; 8]);
    out.finish().unwrap();

    let got = frames(&path).item(item);

    assert!(matches!(got, Err(FrameError::Short)));
}

#[test]
fn frames____an_item_that_does_not_decode____is_reported_with_its_reason() {
    let (_tmp, dir) = dir();
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("states-1.bin");
    let mut out = Hashed::create(&path).unwrap();
    out.frame().extend_from_slice(&9u32.to_le_bytes());
    out.frame().extend_from_slice(&[1, 2, 3]);
    out.finish().unwrap();

    let got = frames(&path).item(item);

    assert!(matches!(got, Err(FrameError::Item(why)) if why == "cut short"));
}
