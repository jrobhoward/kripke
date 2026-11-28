#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::Path;

use kripke_cfg::Config;
use kripke_eval::Model;

use super::{Event, Options, Outcome, Progress, Verdict, check};

fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// A `tests/specs` model with one of its configurations.
fn model(spec: &str, cfg: &str) -> (Model, Config) {
    let xml = std::fs::read_to_string(
        repo().join(format!("crates/kripke-sany/tests/fixtures/{spec}.xml")),
    )
    .unwrap();
    let config = kripke_cfg::read(&repo().join(format!("tests/specs/{cfg}.cfg"))).unwrap();
    (
        Model::new(kripke_sany::from_xml(&xml).unwrap(), &config).unwrap(),
        config,
    )
}

fn run(spec: &str, cfg: &str, check_deadlock: bool) -> (Model, Outcome) {
    let (model, config) = model(spec, cfg);
    let options = Options {
        check_deadlock,
        ..Options::default()
    };
    let outcome = check(&model, &config, &options, &mut |_| {}).unwrap();
    (model, outcome)
}

fn counts(o: &Outcome) -> (u64, u64, u64, u64) {
    (o.initial, o.distinct, o.generated, o.depth)
}

#[test]
fn check____counter____passes_with_tlc_counts() {
    let (_, got) = run("Counter", "Counter", true);

    assert_eq!(got.verdict, Verdict::Pass);
    assert_eq!(counts(&got), (1, 4, 5, 4));
}

#[test]
fn check____counter_small____gives_tlc_counterexample() {
    let (model, got) = run("Counter", "CounterSmall", true);

    assert_eq!(got.verdict, Verdict::InvariantViolated("Small".to_owned()));
    assert_eq!(counts(&got), (1, 4, 4, 4));
    let labels: Vec<&str> = got.trace.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "<Initial predicate>",
            "<Next line 13, col 9 to line 13, col 39 of module Counter>",
            "<Next line 13, col 9 to line 13, col 39 of module Counter>",
            "<Next line 13, col 9 to line 13, col 39 of module Counter>",
        ]
    );
    assert_eq!(model.show_state(got.trace[3].state), "x = 3");
}

#[test]
fn check____symmetric_with_symmetry____counts_orbits_as_tlc() {
    let (_, got) = run("Symmetric", "Symmetric", true);

    // TLC: 19 states generated, 7 distinct states found, depth 5.
    assert_eq!(got.verdict, Verdict::Pass);
    assert_eq!(counts(&got), (1, 7, 19, 5));
}

#[test]
fn check____symmetric_without_symmetry____counts_every_state() {
    let (_, got) = run("Symmetric", "SymmetricFull", true);

    // TLC: 49 states generated, 20 distinct states found, depth 5.
    assert_eq!(counts(&got), (1, 20, 49, 5));
}

#[test]
fn check____shapes____deadlocks_with_a_trace() {
    let (_, got) = run("Shapes", "Shapes", true);

    assert_eq!(got.verdict, Verdict::Deadlock);
    assert!(!got.trace.is_empty());
    assert_eq!(got.trace[0].label, "<Initial predicate>");
}

#[test]
fn check____walk_without_deadlock____gives_tlc_counts() {
    let (_, got) = run("Walk", "Walk", false);

    assert_eq!(got.verdict, Verdict::Pass);
    assert_eq!(counts(&got), (3, 1323, 8871, 13));
}

#[test]
fn check____specification_as_property____holds() {
    let (model, mut config) = model("Counter", "Counter");
    config.properties.push(kripke_cfg::Name {
        text: "Spec".to_owned(),
        pos: kripke_cfg::Pos { line: 1, column: 1 },
    });

    let got = check(&model, &config, &Options::default(), &mut |_| {});

    // As TLC: `Init` of the initial states, `[][Next]_x` of each step.
    assert_eq!(got.map(|o| o.verdict).ok(), Some(Verdict::Pass));
}

/// The `tests/specs` configurations, with deadlock checking as each needs.
const CONFIGS: [(&str, &str, bool); 8] = [
    ("Counter", "Counter", true),
    ("Counter", "CounterSmall", true),
    ("Shapes", "Shapes", true),
    ("Shapes", "Shapes", false),
    ("Walk", "Walk", false),
    ("Symmetric", "Symmetric", true),
    ("Symmetric", "SymmetricFull", true),
    ("Strings", "Strings", true),
];

/// What must not depend on workers or batches: verdict, counts, depth,
/// states left, and the counterexample's labels and states.
fn summary(model: &Model, o: &Outcome) -> String {
    let trace: Vec<String> = o
        .trace
        .iter()
        .map(|s| format!("{} {}", s.label, model.show_state(s.state)))
        .collect();
    format!(
        "{:?} initial {} distinct {} generated {} depth {} left {} trace {:?} reached {:x}",
        o.verdict, o.initial, o.distinct, o.generated, o.depth, o.left, trace, o.reached
    )
}

#[test]
fn check____workers_and_batches____give_one_workers_results() {
    for (spec, cfg, check_deadlock) in CONFIGS {
        let (model, config) = model(spec, cfg);
        let one = Options {
            check_deadlock,
            ..Options::default()
        };
        let expected = summary(&model, &check(&model, &config, &one, &mut |_| {}).unwrap());

        for (workers, batch) in [(1, 1), (2, 3), (8, 1), (8, 7), (8, super::BATCH)] {
            let options = Options {
                check_deadlock,
                workers,
                batch,
                ..Options::default()
            };
            let got = summary(
                &model,
                &check(&model, &config, &options, &mut |_| {}).unwrap(),
            );

            assert_eq!(
                got, expected,
                "{spec}/{cfg} with {workers} workers, batch {batch}"
            );
        }
    }
}

#[test]
fn check____each_level_expanded____is_reported_with_its_counts() {
    let (model, config) = model("Counter", "Counter");
    let mut levels: Vec<Progress> = Vec::new();

    let outcome = check(&model, &config, &Options::default(), &mut |e| {
        if let Event::LevelDone(p) = e {
            levels.push(p);
        }
    })
    .unwrap();

    // One report a level, in order, from the first; each level's queue is
    // the states it found; the last finds none, and ends with the run.
    let numbers: Vec<u64> = levels.iter().map(|p| p.level).collect();
    assert_eq!(numbers, (1..=outcome.depth).collect::<Vec<_>>());
    let mut before = outcome.initial;
    for p in &levels {
        assert_eq!(p.left, p.distinct - before, "{p:?}");
        before = p.distinct;
    }
    let last = levels.last().unwrap();
    assert_eq!(
        (last.left, last.distinct, last.generated),
        (0, outcome.distinct, outcome.generated)
    );
}

#[test]
fn check____continue____reports_each_violating_state_in_tlc_s_order_and_goes_on() {
    let (model, config) = model("Continued", "Continued");

    // TLC 2026.02.28 with -continue: six states, each under the first
    // invariant it violates, in this order; no error, 18 generated, 12
    // distinct, depth 6. The same at any batch size and worker count.
    for (batch, workers) in [(1, 1), (1, 3), (64, 3)] {
        let options = Options {
            continue_after: true,
            batch,
            workers,
            ..Options::default()
        };
        let mut reported = Vec::new();
        let got = check(&model, &config, &options, &mut |e| {
            if let Event::Violation(lines) = e {
                reported.push(lines);
            }
        })
        .unwrap();

        assert_eq!(got.verdict, Verdict::Pass);
        assert_eq!(counts(&got), (1, 12, 18, 6));
        let heads: Vec<&str> = reported.iter().map(|l| l[0].as_str()).collect();
        assert_eq!(
            heads,
            [
                "Error: Invariant NotTwo is violated.",
                "Error: Invariant NoY is violated.",
                "Error: Invariant NotTwo is violated.",
                "Error: Invariant NoY is violated.",
                "Error: Invariant NotTwo is violated.",
                "Error: Invariant NoY is violated.",
            ]
        );
        // The third: (2, 1), by x to 2 then y to 1.
        assert_eq!(reported[2][reported[2].len() - 2], "/\\ x = 2\n/\\ y = 1");
    }
}

#[test]
fn chain____a_parent_written_after_its_child____ends_the_chain() {
    // A damaged log: entry 1 names entry 2, written after it, as its
    // parent, and entry 2 names entry 1.
    let mut log = crate::tracelog::TraceLog::new(None, 16);
    log.push(10, crate::tracelog::ROOT).unwrap();
    log.push(11, 2).unwrap();
    log.push(12, 1).unwrap();

    let got = super::trace::chain(&log, Some(2));

    assert_eq!(got, [11, 12]);
}

#[test]
fn chain____parents_before_children____go_back_to_the_initial_state() {
    let mut log = crate::tracelog::TraceLog::new(None, 16);
    log.push(10, crate::tracelog::ROOT).unwrap();
    log.push(11, 0).unwrap();
    log.push(12, 1).unwrap();

    let got = super::trace::chain(&log, Some(2));

    assert_eq!(got, [10, 11, 12]);
}
