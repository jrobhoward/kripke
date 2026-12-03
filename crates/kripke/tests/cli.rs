//! The `kripke` command on the `tests/specs` models, read from their SANY
//! exports (`-xml`), so no Java is needed: TLC's messages, counts and exit
//! statuses, and the JSON result.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Runs `kripke -xml <fixture> -config <cfg> <spec> extra...`.
fn kripke(spec: &str, cfg: &str, extra: &[&str]) -> Output {
    let root = repo();
    Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-xml")
        .arg(root.join(format!("crates/kripke-sany/tests/fixtures/{spec}.xml")))
        .arg("-config")
        .arg(root.join(format!("tests/specs/{cfg}.cfg")))
        .args(extra)
        .arg(root.join(format!("tests/specs/{spec}")))
        .env_remove("KRIPKE_TLC_JAR")
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn kripke____passing_model____prints_tlc_summary_and_exits_zero() {
    let got = kripke("Counter", "Counter", &[]);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(text.contains("Model checking completed. No error has been found."));
    assert!(text.contains("5 states generated, 4 distinct states found, 0 states left on queue."));
    assert!(text.contains("The depth of the complete state graph search is 4."));
}

#[test]
fn kripke____invariant_violation____prints_trace_and_exits_twelve() {
    let got = kripke("Counter", "CounterSmall", &[]);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(text.contains("Error: Invariant Small is violated."));
    // TLC 2026.02.28 shows a state of one variable without `/\`.
    assert!(
        text.contains(
            "State 4: <Next line 13, col 9 to line 13, col 39 of module Counter>\nx = 3\n"
        )
    );
}

#[test]
fn kripke____deadlock____exits_eleven_unless_disabled() {
    let checked = kripke("Shapes", "Shapes", &[]);

    let unchecked = kripke("Shapes", "Shapes", &["-deadlock"]);

    assert_eq!(checked.status.code(), Some(11));
    assert!(stdout(&checked).contains("Error: Deadlock reached."));
    assert_eq!(unchecked.status.code(), Some(0));
    assert!(stdout(&unchecked).contains("108 states generated, 48 distinct states found"));
}

#[test]
fn kripke____action_argument_of_a_variable____is_evaluated_in_each_state() {
    let got = kripke("ActionArgs", "ActionArgs", &[]);

    // TLC: x reaches 3 and no step is enabled; 7 states generated, 4
    // distinct. Keeping the argument's value from the first state walked
    // left the step enabled forever.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(11), "{text}");
    assert!(text.contains("Error: Deadlock reached."));
    assert!(text.contains("7 states generated, 4 distinct states found"));
    // TLC takes the application whole: named after the operator, at the
    // application's place, not split into `Step(1,x)` at its body.
    assert!(
        text.contains("State 2: <Step line 16, col 27 to line 16, col 36 of module ActionArgs>")
    );
}

#[test]
fn kripke____print_in_a_rebuilt_trace____is_printed_where_tlc_prints_it() {
    let violated = kripke("Rebuild", "Rebuild", &[]);
    let deadlock = kripke("Rebuild", "RebuildDeadlock", &[]);

    // TLC 2026.02.28: the states found before the header print there,
    // each later one before itself, then the whole rebuild again; two
    // before the end for an invariant, one for a deadlock.
    let state = |i: u32, x: u32| {
        let label = if i == 1 {
            "<Initial predicate>".to_owned()
        } else {
            "<Step line 11, col 9 to line 11, col 52 of module Rebuild>".to_owned()
        };
        format!("State {i}: {label}\nx = {x}\n\n")
    };
    let again =
        "<<\"init\", 0>>\n<<\"step\", 0>>\n<<\"step\", 1>>\n<<\"step\", 2>>\n<<\"step\", 3>>\n";
    let header = "Error: The behavior up to this point is:\n";
    let want_violated = format!(
        "Error: Invariant Inv is violated.\n<<\"init\", 0>>\n<<\"step\", 0>>\n<<\"step\", 1>>\n{header}{}{}{}<<\"step\", 2>>\n{}<<\"step\", 3>>\n{}{again}",
        state(1, 0),
        state(2, 1),
        state(3, 2),
        state(4, 3),
        state(5, 4)
    );
    let want_deadlock = format!(
        "Error: Deadlock reached.\n<<\"init\", 0>>\n<<\"step\", 0>>\n<<\"step\", 1>>\n<<\"step\", 2>>\n{header}{}{}{}{}<<\"step\", 3>>\n{}{again}",
        state(1, 0),
        state(2, 1),
        state(3, 2),
        state(4, 3),
        state(5, 4)
    );
    let text = stdout(&violated);
    assert!(text.contains(&want_violated), "{text}");
    let text = stdout(&deadlock);
    assert!(text.contains(&want_deadlock), "{text}");
}

#[test]
fn kripke____assumptions_alone____are_checked_and_find_no_state() {
    let got = kripke("Assumptions", "Assumptions", &[]);

    // TLC: no variables and no behavior named; the assumptions hold, and
    // 0 states are found.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(text.contains("Model checking completed. No error has been found."));
    assert!(text.contains("0 states generated, 0 distinct states found"));
}

#[test]
fn kripke____variables_and_no_initial_predicate____is_a_configuration_error() {
    let got = kripke("Counter", "CounterNoInit", &[]);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(151), "{text}");
    assert!(text.contains("did not specify the initial state predicate"));
}

#[test]
fn kripke____symmetry____counts_orbits() {
    let got = kripke("Symmetric", "Symmetric", &[]);

    assert!(stdout(&got).contains("19 states generated, 7 distinct states found"));
}

#[test]
fn kripke____symmetry_set_not_a_group____reduces_by_the_group_it_generates() {
    let got = kripke("SymmetryUnion", "SymmetryUnion", &[]);

    // TLC 2026.02.28: 4 initial states, 1 distinct; 8 generated, 1
    // distinct, depth 1. With only the listed permutations some states
    // stayed apart.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("8 states generated, 1 distinct states found"),
        "{text}"
    );
    assert!(text.contains("The depth of the complete state graph search is 1."));
}

#[test]
fn kripke____instance_with_substitutions____walks_the_substituted_variables() {
    let got = kripke("Instance", "Instance", &[]);

    // TLC 2026.02.28: w takes 0, 1, 2 through the instance's v, then no
    // step is enabled; the instance's ASSUME Cap > 5 (Cap is 2) is not
    // checked.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(11), "{text}");
    assert!(text.contains("Error: Deadlock reached."), "{text}");
    assert!(text.contains("3 states generated, 3 distinct states found"));
}

#[test]
fn kripke____module_scoped_entries____override_that_modules_definitions() {
    let got = kripke("Scoped", "Scoped", &[]);

    // TLC 2026.02.28: Small is {0, 1, 2} under ScopedLib's Nat <- Upto4,
    // and None a model value; 17 generated, 4 distinct, depth 2.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("17 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____alias____shows_the_trace_through_it() {
    let got = kripke("Aliased", "Aliased", &[]);

    // As TLC 2026.02.28 prints it: the record's fields, x' the next
    // state's x, the last state's own.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains("/\\ count = 1\n/\\ double = 2\n/\\ coming = 2\n"),
        "{text}"
    );
    assert!(text.contains("/\\ count = 2\n/\\ double = 4\n/\\ coming = 2\n"));
    assert!(!text.contains("/\\ x = "));
}

#[test]
fn kripke____view____tells_states_apart_by_the_view_alone() {
    let got = kripke("Viewed", "Viewed", &[]);

    // TLC 2026.02.28: 4 generated, 3 distinct (x's three values), depth 3.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("4 states generated, 3 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____unicode_symbols____are_read_as_their_ascii_forms() {
    let got = kripke_own("Unicode", "Unicode");

    // TLC 2026.02.28: the invariant holds and Live is violated (by another
    // lasso, as DESIGN.md's "Liveness" allows); 9 generated, 6 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(13), "{text}");
    assert!(
        text.contains("Error: Temporal properties were violated."),
        "{text}"
    );
    assert!(
        text.contains("9 states generated, 6 distinct states found, 0 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____operators_given_point_by_point____are_tables_as_in_tlc() {
    let given = kripke("Pointwise", "Pointwise", &[]);
    let missing = kripke("Pointwise", "PointwiseMissing", &[]);

    // TLC 2026.02.28: no error, 3 distinct states; and, for a point not
    // given, its error naming the table, in the configuration's order,
    // and the arguments (exit 75).
    let text = stdout(&given);
    assert_eq!(given.status.code(), Some(0), "{text}");
    assert!(
        text.contains("3 states generated, 3 distinct states found"),
        "{text}"
    );
    let text = stdout(&missing);
    assert_eq!(missing.status.code(), Some(75), "{text}");
    assert!(
        text.contains(
            "Error: Attempted to apply operator:\n{ <0, \"s\", 0>, <1, \"s\", 1>, <2, \"s\", 2>}\nto arguments (3, \"s\"), which is undefined."
        ),
        "{text}"
    );
}

#[test]
fn kripke____filters_reading_the_state_being_built____are_tested_as_in_tlc() {
    let got = kripke("FilterBuilt", "FilterBuilt", &[]);

    // TLC 2026.02.28: no error, 3 distinct states.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("3 states generated, 3 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____view_with_symmetry____is_the_view_of_the_least_image_as_in_tlc() {
    // TLC 2026.02.28: 55 generated, and each configuration's distinct
    // states and depth; the greatest image instead gives 7 and 4 distinct.
    let cases = [
        ("ViewedSymmetric", "4 distinct states found", 4),
        ("ViewedSymmetricXY", "3 distinct states found", 2),
    ];

    for (cfg, distinct, depth) in cases {
        for workers in ["1", "4"] {
            let got = kripke("ViewedSymmetric", cfg, &["-workers", workers]);

            let text = stdout(&got);
            assert_eq!(got.status.code(), Some(0), "{cfg} {workers}: {text}");
            assert!(
                text.contains(&format!("55 states generated, {distinct}")),
                "{cfg} {workers}: {text}"
            );
            assert!(
                text.contains(&format!(
                    "The depth of the complete state graph search is {depth}."
                )),
                "{cfg} {workers}: {text}"
            );
        }
    }
}

#[test]
fn kripke____replaced_operators_through_an_instance____are_walked_and_valued() {
    let got = kripke("Replaced", "Replaced", &[]);

    // TLC 2026.02.28: Bump <- BumpImpl assigns x' through its parameter,
    // and L!None is the model value NoneVal; 4 generated, 4 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("4 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____override_calling_the_original_through_an_instance____does_not_recurse() {
    let got = kripke("Wrapped", "Wrapped", &[]);

    // TLC 2026.02.28: 5 generated, 5 distinct, depth 5. Carrying the
    // root's override to W!Ok made LooseOk call itself.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("5 states generated, 5 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____lemmas_through_a_parameterized_instance____are_evaluated() {
    let got = kripke("Lemmas", "Lemmas", &[]);

    // TLC 2026.02.28 passes: P(k)!Small holds for k < 10, not for 10.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(text.contains("Model checking completed. No error has been found."));
}

#[test]
fn kripke____specification_of_an_unnamed_instance____is_split_under_it() {
    let got = kripke("SpecInstance", "SpecInstance", &[]);

    // TLC 2026.02.28: 5 generated, 5 distinct, depth 5.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("5 states generated, 5 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____steps_of_an_unnamed_instance_s_spec____are_one_action_at_the_instance() {
    let got = kripke("SpecInstance", "SpecInstanceTrace", &[]);

    // TLC 2026.02.28 and 2026.11.28: deadlock, each step labeled `Action`
    // at the INSTANCE, 3 generated, 3 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(11), "{text}");
    assert!(
        text.contains(
            "State 2: <Action line 10, col 1 to line 10, col 16 of module SpecInstance>\nn = 1\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("3 states generated, 3 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____enabled____is_evaluated_in_actions_and_invariants() {
    let got = kripke("Enabled", "Enabled", &[]);

    // TLC 2026.02.28: 12 generated, 12 distinct, depth 12.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("12 states generated, 12 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____liveness_under_fairness____passes() {
    for cfg in ["LiveFair", "LiveStrong"] {
        let got = kripke("Live", cfg, &[]);

        // TLC 2026.02.28: no error, 15 generated, 6 distinct.
        let text = stdout(&got);
        assert_eq!(got.status.code(), Some(0), "{cfg}: {text}");
        assert!(
            text.contains("15 states generated, 6 distinct states found"),
            "{cfg}: {text}"
        );
    }
}

#[test]
fn kripke____liveness_violated_by_a_cycle____prints_a_lasso() {
    let got = kripke("Live", "LiveCycle", &[]);

    // TLC 2026.02.28 gives the same counterexample.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(13), "{text}");
    assert!(
        text.contains("Error: Temporal properties were violated."),
        "{text}"
    );
    // As TLC: the check's last line after the counterexample.
    let back = text.find("Back to state 1:").unwrap_or(usize::MAX);
    let done = text
        .find("Finished checking temporal properties in ")
        .unwrap_or(0);
    assert!(back < done, "{text}");
    assert!(
        text.contains("State 3: <Inc line 10, col 9 to line 10, col 42 of module Live>"),
        "{text}"
    );
    assert!(
        text.contains("Back to state 1: <Wrap line 11, col 9 to line 11, col 38 of module Live>"),
        "{text}"
    );
}

#[test]
fn kripke____liveness_without_fairness____ends_stuttering() {
    let got = kripke("Live", "LiveUnfair", &[]);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(13), "{text}");
    assert!(text.contains("State 2: Stuttering"), "{text}");
}

#[test]
fn kripke____weak_fairness_of_an_intermittent_action____is_violated() {
    let one = kripke("Live", "LiveWeak", &["-workers", "1"]);
    let four = kripke("Live", "LiveWeak", &["-workers", "4"]);

    let text = stdout(&one);
    assert_eq!(one.status.code(), Some(13), "{text}");
    assert!(
        text.contains("Back to state 1: <Flip line 12, col 9 to line 12, col 33 of module Live>"),
        "{text}"
    );
    let trace = |t: &str| {
        t.lines()
            .skip_while(|l| !l.starts_with("State 1:"))
            .filter(|l| l.starts_with("State ") || l.starts_with("Back to") || l.starts_with("/\\"))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(trace(&text), trace(&stdout(&four)));
}

#[test]
fn kripke____property_invariants_and_inits____are_checked_as_tlc_does() {
    let below = kripke("Live", "LiveBelow", &[]);
    let start = kripke("Live", "LiveStart", &[]);

    // TLC 2026.02.28: a conjunct `[]P` is an invariant named by its
    // location; a state predicate is of the initial states, exit 13.
    let text = stdout(&below);
    assert_eq!(below.status.code(), Some(12), "{text}");
    assert!(
        text.contains(
            "Error: Invariant line 30, col 28 to line 30, col 36 of module Live is violated."
        ),
        "{text}"
    );
    let text = stdout(&start);
    assert_eq!(start.status.code(), Some(13), "{text}");
    assert!(
        text.contains(
            "Error: Property StartAt is violated by the initial state:\n/\\ x = 0\n/\\ y = 0"
        ),
        "{text}"
    );
}

#[test]
fn kripke____leads_to_under_fairness____passes() {
    let got = kripke("Live", "LiveLeads", &[]);

    // TLC 2026.02.28: no error, 15 generated, 6 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("15 states generated, 6 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____leads_to_violated____prints_a_lasso() {
    let unfair = kripke("Live", "LiveLeadsUnfair", &[]);
    let flips = kripke("Live", "LiveFlips", &[]);

    // TLC 2026.02.28 gives exit 13 for both; its lassos are others.
    let text = stdout(&unfair);
    assert_eq!(unfair.status.code(), Some(13), "{text}");
    assert!(text.contains("State 3: Stuttering"), "{text}");
    let text = stdout(&flips);
    assert_eq!(flips.status.code(), Some(13), "{text}");
    assert!(text.contains("Back to state 3: <Inc line 10"), "{text}");
}

#[test]
fn kripke____settled_violation_with_nothing_else_to_meet____is_reported_during_the_search() {
    let got = kripke("Live", "LiveStaysUnfair", &[]);

    // TLC 2026.02.28 and 2026.11.28: exit 12, 10 generated, 6 distinct,
    // 2 left, and the same four states, the last without a lasso's end.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains("Error: Temporal properties were violated."),
        "{text}"
    );
    assert!(
        text.contains("10 states generated, 6 distinct states found, 2 states left on queue."),
        "{text}"
    );
    assert!(
        text.contains("State 4: <Wrap line 11, col 9 to line 11, col 38 of module Live>"),
        "{text}"
    );
    assert!(!text.contains("Back to state"), "{text}");
    assert!(!text.contains("Stuttering"), "{text}");
}

#[test]
fn kripke____settled_violation_under_fairness____is_a_lasso_found_at_the_end() {
    let got = kripke("Live", "LiveStays", &[]);

    // TLC 2026.11.28: exit 13, the whole graph (15 generated, 6 distinct,
    // none left) and a lasso, another than kripke's. 2026.02.28 reported
    // the finite behavior during the search, whatever fairness asked.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(13), "{text}");
    assert!(
        text.contains("15 states generated, 6 distinct states found, 0 states left on queue."),
        "{text}"
    );
    assert!(text.contains("Back to state 4: <Wrap line 11"), "{text}");
}

#[test]
fn kripke____property_that_holds_whose_negation_settles____is_not_reported() {
    let got = kripke("Live", "LiveHolds", &[]);

    // TLC 2026.11.28: no error, 15 generated, 6 distinct. 2026.02.28
    // reported the finite behavior to x = 2 as a violation.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("Model checking completed. No error has been found."),
        "{text}"
    );
    assert!(
        text.contains("15 states generated, 6 distinct states found, 0 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____action_inside_a_tableau____is_refused_as_tlc_does() {
    let got = kripke("Live", "LiveWraps", &[]);

    let text = format!("{}{}", stdout(&got), String::from_utf8_lossy(&got.stderr));
    assert_ne!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("Temporal formulas containing actions must be of forms <>[]A or []<>A."),
        "{text}"
    );
}

#[test]
fn kripke____membership_in_a_set_filter____does_not_make_the_set() {
    let got = kripke("Filters", "Filters", &[]);

    // TLC 2026.02.28: no error, 5 generated, 4 distinct; `Evens` ranges
    // over `Nat`, which cannot be made.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("5 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____built_in_operator_as_an_argument____is_applied() {
    let got = kripke("OpArgs", "OpArgs", &[]);

    // TLC 2026.02.28: no error, 4 generated, 3 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("4 states generated, 3 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____bags____are_evaluated_by_their_definitions() {
    let got = kripke("Bagged", "Bagged", &[]);

    // TLC 2026.02.28: no error, 4 generated, 4 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("4 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____constant_definition_beside_an_instance____is_evaluated_once_as_in_tlc() {
    let got = kripke("ConstantOnce", "ConstantOnce", &[]);

    // TLC 2026.02.28 and 2026.11.28: "evaluated" once, no error, 4
    // generated, 4 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert_eq!(text.matches("\"evaluated\"").count(), 1, "{text}");
    assert!(
        text.contains("4 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____tlc_get_queue_in_a_temporal_property____is_tlc_s_count_there() {
    for workers in ["1", "4"] {
        let got = kripke("QueueRead", "QueueRead", &["-workers", workers]);

        // TLC 2026.02.28 and 2026.11.28: no error, 4 generated, 4
        // distinct, depth 4.
        let text = stdout(&got);
        assert_eq!(got.status.code(), Some(0), "{text}");
        assert!(
            text.contains("4 states generated, 4 distinct states found, 0 states left on queue."),
            "{text}"
        );
    }
}

#[test]
fn kripke____invariant_violated_before_a_later_action_fails____is_reported() {
    for workers in ["1", "4"] {
        let got = kripke("ErrorAfter", "ErrorAfter", &["-workers", workers]);

        // TLC 2026.02.28: Up's successor x = 2 violates Inv before Bad's
        // error is met (exit 12), 3 generated, 3 distinct.
        let text = stdout(&got);
        assert_eq!(got.status.code(), Some(12), "{text}");
        assert!(text.contains("Error: Invariant Inv is violated."), "{text}");
        assert!(
            text.contains("3 states generated, 3 distinct states found, 0 states left on queue."),
            "{text}"
        );
    }
}

#[test]
fn kripke____error_in_a_later_action____counts_the_earlier_ones_successors() {
    let got = kripke("ErrorAfter", "ErrorAfterCounts", &[]);

    // TLC 2026.02.28 and 2026.11.28: Bad's error, a standard module's
    // operator's (exit 255), after Up's successor x = 2 is counted and
    // queued: 3 generated, 3 distinct, 1 left on the queue.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(255), "{text}");
    assert!(
        text.contains("The second argument of \\div is 0."),
        "{text}"
    );
    assert!(
        text.contains("3 states generated, 3 distinct states found, 1 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____error_within_one_action____counts_its_successors_before_it() {
    let got = kripke("ErrorAfter", "ErrorWithin", &[]);

    // TLC 2026.02.28 and 2026.11.28: the \\div error (exit 255) after the
    // action's successors x = 1 and x = 2: 3 generated, 3 distinct, 2 left.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(255), "{text}");
    assert!(
        text.contains("3 states generated, 3 distinct states found, 2 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____fairness_of_a_failing_action____comes_after_an_initial_invariant() {
    let got = kripke("FairInit", "FairInit", &[]);

    // TLC 2026.02.28 and 2026.11.28: the initial state violates Inv (exit
    // 12); ENABLED Bad, which fails, is not evaluated before.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains("Error: Invariant Inv is violated by the initial state:"),
        "{text}"
    );
}

#[test]
fn kripke____tlc_get_queue_with_two_successors____violates_as_in_tlc() {
    let got = kripke("QueueRead", "QueueReadBranch", &[]);

    // TLC 2026.02.28 and 2026.11.28: the property violated (exit 12), 4
    // generated, 4 distinct, 2 left on the queue, depth 3.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains("4 states generated, 4 distinct states found, 2 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____replace_subseqs_of_strings____are_tlc_s_overrides() {
    let got = kripke("StringReplace", "StringReplace", &[]);

    // TLC 2026.02.28 and 2026.11.28 with CommunityModules: no error, 2
    // generated, 1 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("2 states generated, 1 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____fold_bag____folds_as_tlc_s_override() {
    let got = kripke("BagFolds", "BagFolds", &[]);

    // TLC 2026.11.28 with CommunityModules: no error, 61 generated, 35
    // distinct, depth 4 (TLC 2026.02.28's override fails).
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("61 states generated, 35 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____standard_operators_of_a_named_instance____are_bound_as_tlc_binds_them() {
    let got = kripke("NamedStandard", "NamedStandard", &[]);

    // TLC 2026.02.28 and 2026.11.28: "NamedStandard", no error, 4
    // generated, 4 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(text.contains("\"NamedStandard\"\n"), "{text}");
    assert!(
        text.contains("4 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____tlc_get_level____is_each_state_depth_as_in_tlc() {
    for workers in ["1", "4"] {
        let got = kripke("Leveled", "Leveled", &["-workers", workers]);

        // TLC 2026.02.28: no error, 4 generated, 4 distinct.
        let text = stdout(&got);
        assert_eq!(got.status.code(), Some(0), "{workers}: {text}");
        assert!(
            text.contains("4 states generated, 4 distinct states found"),
            "{workers}: {text}"
        );
    }
}

#[test]
fn kripke____replaced_initial_predicate____is_walked_as_an_action() {
    let got = kripke("Reinit", "Reinit", &[]);

    // TLC 2026.02.28: no error, 2 initial states, 14 generated, 12 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("14 states generated, 12 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____recursive_function_over_nat____is_applied_without_being_made() {
    let got = kripke("Applied", "Applied", &[]);

    // TLC 2026.02.28: no error, 5 generated, 4 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("5 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____refinement_through_an_instance____is_divided_as_tlc_does() {
    let held = kripke("Refine", "Refine", &[]);
    let broken = kripke("Refine", "RefineWrapped", &[]);

    // TLC 2026.02.28: the refinement holds (4 generated, 4 distinct); with
    // the wrap-around step its `[][Next]_c` is violated, exit 13, the
    // conjunct named by its location in RefineAbs, the trace TLC's.
    let text = stdout(&held);
    assert_eq!(held.status.code(), Some(0), "{text}");
    let text = stdout(&broken);
    assert_eq!(broken.status.code(), Some(13), "{text}");
    assert!(
        text.contains("Error: Action property line 9, col 17 to line 9, col 26 of module RefineAbs is violated."),
        "{text}"
    );
    assert!(
        text.contains("State 5: <Back line 10, col 9 to line 10, col 23 of module Refine>"),
        "{text}"
    );
    assert!(
        text.contains("5 states generated, 4 distinct states found, 0 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____liveness_under_symmetry____finds_no_cycle_tlc_does_not() {
    let got = kripke("LiveSym", "LiveSym", &[]);

    // TLC 2026.02.28: its warning, 3 branches, no error, 4 generated, 1
    // distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("Warning: Declaring symmetry during liveness checking is dangerous."),
        "{text}"
    );
    assert!(
        text.contains("Implied-temporal checking--satisfiability problem has 3 branches."),
        "{text}"
    );
    assert!(
        text.contains(
            "Finished computing initial states: 2 states generated, with 1 of them distinct at"
        ),
        "{text}"
    );
}

#[test]
fn kripke____variable_assigned_through_a_parameter____is_an_assignment() {
    let got = kripke("Passed", "Passed", &[]);

    // TLC 2026.02.28: no error, 11 generated, 8 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("11 states generated, 8 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____enabled_of_a_substituted_variable____assigns_it_as_tlc_does() {
    let got = kripke("Detect", "Detect", &[]);

    // TLC 2026.02.28: one branch, no error, 5 generated, 3 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("5 states generated, 3 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____strong_fairness_violated____prints_a_lasso() {
    let got = kripke("Live", "LiveStrongSettle", &[]);

    // TLC 2026.02.28: violated, exit 13.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(13), "{text}");
    assert!(text.contains("Back to state"), "{text}");
}

#[test]
fn kripke____community_graph_operators____are_native_as_in_tlc() {
    let got = kripke("Graphed", "Graphed", &[]);

    // TLC 2026.02.28 with CommunityModules' Java overrides: no error, 8
    // generated, 4 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("8 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____community_overridden_operators____give_tlc_s_values() {
    let got = kripke("Overrides", "Overrides", &[]);

    // TLC 2026.02.28 with CommunityModules' Java overrides: every ASSUME
    // holds, 43 generated, 7 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("43 states generated, 7 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____ksubset_in_an_action____is_walked_in_tlc_s_order() {
    let got = kripke("Overrides", "OverridesPicked", &[]);

    // TLC 2026.02.28 with CommunityModules: {2, 3} is found first, after 4
    // states generated, 2 left on the queue.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains(
            "State 2: <Next line 56, col 37 to line 56, col 42 of module Overrides>\nx = {2, 3}\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("4 states generated, 4 distinct states found, 2 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____unions_of_listed_sets____print_in_tlc_s_order() {
    let got = kripke("Unions", "Unions", &[]);

    // TLC 2026.02.28: Small violated in State 2, after 2 states generated.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains(concat!(
            "s = [ a |-> {0, 1, 2, 3, 4},\n",
            "  b |-> {\"x\", \"y\", \"z\"},\n",
            "  c |-> {{}, {0}, {1}, {2, 3}},\n",
            "  d |-> {<<1, 2>>},\n",
            "  e |-> {1, 3, 5},\n",
            "  f |-> {m1, m2, m3},\n",
            "  g |-> {[x |-> 0], [x |-> 1]},\n",
            "  h |-> {1, 2, 3, 4} ]\n"
        )),
        "{text}"
    );
}

#[test]
fn kripke____union_across_kinds____is_an_evaluation_error() {
    let got = kripke("Unions", "UnionsMixed", &[]);

    // TLC 2026.02.28: "Attempted to compare string "a" with non-string",
    // exit 75.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(75), "{text}");
}

#[test]
fn kripke____view_and_difftrace____print_the_states_as_tlc() {
    let got = kripke("Shown", "Shown", &["-view", "-difftrace"]);

    // TLC 2026.02.28: the first and last states through VIEW, without
    // the blank line after them; the others only as they changed.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    let next = "<Next line 7, col 12 to line 7, col 52 of module Shown>";
    assert!(
        text.contains(&format!(
            "State 1: <Initial predicate>\n[s |-> 0, t |-> 0]\nState 2: {next}\n/\\ x = 1\n\nState 3: {next}\n/\\ x = 2\n\nState 4: {next}\n[s |-> 3, t |-> 0]\n"
        )),
        "{text}"
    );
}

#[test]
fn kripke____view_of_variables____prints_a_state_in_declaration_order() {
    let got = kripke("Shown", "ShownPair", &["-view"]);

    // TLC 2026.02.28: VIEW <<z, x>> printed as x and z, given z's value
    // and x's in turn.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains("State 1: <Initial predicate>\n/\\ x = \"s\"\n/\\ z = 0\n\n"),
        "{text}"
    );
}

#[test]
fn kripke____user_file____takes_what_print_prints() {
    let dir = std::env::temp_dir().join(format!("kripke-user-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("user.txt");

    let got = kripke("Shown", "Shown", &["-userFile", path.to_str().unwrap()]);

    // TLC 2026.02.28: the three lines of PrintT in the file, none on
    // stdout.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(!text.contains("\"init\""), "{text}");
    let file = std::fs::read_to_string(&path).unwrap();
    assert_eq!(file, "\"init\"\n\"init\"\n\"init\"\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn kripke____difftrace_with_alias____is_refused() {
    let got = kripke("Shown", "ShownAlias", &["-difftrace"]);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(255), "{text}");
    assert!(text.contains("-difftrace with ALIAS"), "{text}");
}

#[test]
fn kripke____alias_of_one_field____prints_it_without_the_conjunction() {
    let got = kripke("Shown", "ShownAlias", &[]);

    // TLC 2026.02.28: `xx = 0`, as a state of one variable.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains("State 1: <Initial predicate>\nxx = 0\n\n"),
        "{text}"
    );
}

#[test]
fn kripke____result_option____writes_json() {
    let dir = std::env::temp_dir().join(format!("kripke-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("result.json");

    let got = kripke(
        "Counter",
        "CounterSmall",
        &["-result", path.to_str().unwrap()],
    );

    assert_eq!(got.status.code(), Some(12));
    let json = std::fs::read_to_string(&path).unwrap();
    assert!(json.contains("\"verdict\": \"invariant_violated\""));
    assert!(json.contains("\"name\": \"Small\""));
    assert!(json.contains("\"trace_length\": 4"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The `-result` JSON of a run, and its exit status.
fn result(spec: &str, cfg: &str, extra: &[&str]) -> (serde_json::Value, Option<i32>) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("result.json");
    let mut args = vec!["-result", path.to_str().unwrap()];
    args.extend_from_slice(extra);
    let got = kripke(spec, cfg, &args);
    let json = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    (json, got.status.code())
}

#[test]
fn kripke____result_of_a_violation____has_the_trace_with_each_variable_as_tla_and_json() {
    let (json, status) = result("Counter", "CounterSmall", &[]);

    assert_eq!(status, Some(12));
    let trace = json["trace"].as_array().unwrap();
    assert_eq!(trace.len(), 4);
    assert_eq!(json["trace_length"], 4);
    assert_eq!(trace[0]["number"], 1);
    assert_eq!(trace[0]["label"], "<Initial predicate>");
    assert_eq!(trace[0]["action"], "Initial predicate");
    assert_eq!(trace[0]["location"], serde_json::Value::Null);
    assert_eq!(
        trace[0]["variables"],
        serde_json::json!([{"name": "x", "tla": "0", "json": 0}])
    );
    assert_eq!(trace[3]["action"], "Next");
    assert_eq!(trace[3]["module"], "Counter");
    assert!(trace[3]["location"]["line"].is_u64(), "{}", trace[3]);
    assert_eq!(
        trace[3]["variables"],
        serde_json::json!([{"name": "x", "tla": "3", "json": 3}])
    );
    assert_eq!(json["lasso"], serde_json::Value::Null);
}

#[test]
fn kripke____result_without_a_counterexample____has_an_empty_trace() {
    let (json, status) = result("Counter", "Counter", &[]);

    assert_eq!(status, Some(0));
    assert_eq!(json["trace"], serde_json::json!([]));
    assert_eq!(json["trace_length"], serde_json::Value::Null);
}

#[test]
fn kripke____result_trace____gives_functions_records_and_model_values_their_json_forms() {
    // Shapes deadlocks with both epochs at Max: functions over model
    // values, a sequence of records, strings.
    let (json, status) = result("Shapes", "Shapes", &[]);

    assert_eq!(status, Some(11));
    let last = json["trace"].as_array().unwrap().last().unwrap();
    assert_eq!(last["action"], "Bump(b)");
    let variable = |name: &str| {
        last["variables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(variable("epoch")["tla"], "(a :> 2 @@ b :> 2)");
    assert_eq!(
        variable("epoch")["json"],
        serde_json::json!({"#function": [[{"#model": "a"}, 2], [{"#model": "b"}, 2]]})
    );
    assert_eq!(
        variable("role")["json"],
        serde_json::json!({"#function": [[{"#model": "a"}, "Standby"], [{"#model": "b"}, "Standby"]]})
    );
    assert_eq!(
        variable("log")["json"][0],
        serde_json::json!({"kind": "beat", "e": 1})
    );
    // TLC's order of the variables, not the declaration's.
    let names: Vec<_> = last["variables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["epoch", "role", "log"]);
}

#[test]
fn kripke____result_of_a_liveness_violation____says_where_the_cycle_goes_back() {
    let (json, status) = result("Live", "LiveCycle", &[]);

    assert_eq!(status, Some(13));
    assert_eq!(json["verdict"], "temporal_violated");
    assert_eq!(json["lasso"]["stuttering"], false);
    assert_eq!(json["lasso"]["back_to"], 1);
    assert_eq!(json["lasso"]["action"], "Wrap");
    assert_eq!(json["trace"].as_array().unwrap().len(), 3);
}

#[test]
fn kripke____result_of_reach____has_each_goals_trace() {
    // x counts 0, 1, 2, 3 and wraps: `~Small` (x = 3) is four states away.
    let (json, status) = result("Counter", "Counter", &["-reach", "~Small"]);

    assert_eq!(status, Some(0));
    assert_eq!(json["verdict"], "goals_reached");
    let goals = json["goal_traces"].as_array().unwrap();
    assert_eq!(goals.len(), 1);
    assert_eq!(goals[0]["name"], "~Small");
    let trace = goals[0]["trace"].as_array().unwrap();
    assert_eq!(trace.len(), 4);
    assert_eq!(trace[3]["variables"][0]["json"], 3);
    assert_eq!(json["goals"], serde_json::json!([["~Small", 4]]));
}

/// The `reached_digest` of a run's `-result` JSON.
fn digest(spec: &str, cfg: &str, extra: &[&str]) -> String {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("result.json");
    let mut args = vec!["-result", path.to_str().unwrap()];
    args.extend_from_slice(extra);
    kripke(spec, cfg, &args);
    let json = std::fs::read_to_string(&path).unwrap();
    let line = json
        .lines()
        .find(|l| l.contains("\"reached_digest\""))
        .unwrap();
    line.split('"').nth(3).unwrap().to_owned()
}

#[test]
fn kripke____reached_digest____is_the_sets_whatever_the_workers() {
    let one = digest("Shapes", "Shapes", &["-workers", "1"]);
    let four = digest("Shapes", "Shapes", &["-workers", "4"]);
    let other = digest("Walk", "Walk", &["-workers", "1"]);

    assert_eq!(one.len(), 32);
    assert_eq!(one, four);
    assert_ne!(one, other);
}

#[test]
fn kripke____recover_without_a_checkpoint____is_refused_saying_why() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_str().unwrap();

    let got = kripke("Counter", "Counter", &["-recover", dir]);

    assert_eq!(got.status.code(), Some(255));
    assert!(stdout(&got).contains(&format!("Starting recovery from checkpoint {dir}")));
    assert!(stdout(&got).contains(&format!(
        "Error: cannot recover the checkpoint: no checkpoint in {dir}"
    )));
}

#[test]
fn kripke____checkpoint_zero____writes_no_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let metadir = tmp.path().join("run");

    let got = kripke(
        "Counter",
        "Counter",
        &["-checkpoint", "0", "-metadir", metadir.to_str().unwrap()],
    );

    assert_eq!(got.status.code(), Some(0));
    assert!(!metadir.exists());
}

#[test]
fn kripke____no_jar_and_no_xml____reads_with_its_own_front_end() {
    let root = repo();

    // `KRIPKE_TLC_JAR` (the oracle's) does not ask for SANY: a jar that
    // is not there changes nothing.
    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg(root.join("tests/specs/Counter"))
        .env("KRIPKE_TLC_JAR", "/nonexistent/tla2tools.jar")
        .env_remove("KRIPKE_SANY_JAR")
        .output()
        .unwrap();

    assert_eq!(got.status.code(), Some(0), "{}", stdout(&got));
    assert!(stdout(&got).contains("Model checking completed. No error has been found."));
}

#[test]
fn kripke____sany_jar_named____reads_through_sany() {
    let root = repo();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg(root.join("tests/specs/Counter"))
        .env("KRIPKE_SANY_JAR", "/nonexistent/tla2tools.jar")
        .output()
        .unwrap();

    assert_eq!(got.status.code(), Some(150), "{}", stdout(&got));
}

#[test]
fn kripke____own_front_end_refusing____names_what_and_exits_as_a_parse_error() {
    let dir = tempfile::tempdir().unwrap();
    // A subexpression of a definition applied to arguments, which it
    // does not read yet.
    std::fs::write(
        dir.path().join("Refused.tla"),
        "---- MODULE Refused ----\nVARIABLE x\nA(p) == p = 0 /\\ p = 0\nInit == A(x)!1\nNext == x' = x\n====\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("Refused.cfg"), "INIT Init\nNEXT Next\n").unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg(dir.path().join("Refused"))
        .env_remove("KRIPKE_TLC_JAR")
        .output()
        .unwrap();

    assert_eq!(got.status.code(), Some(150));
    assert!(stdout(&got).contains("not lowered yet"), "{}", stdout(&got));
}

#[test]
fn kripke____string_order____chooses_as_tlc() {
    let got = kripke("Strings", "Strings", &[]);

    // TLC picks "apple": its least string here, though "zebra" is written
    // first (tests/specs/Strings.tla).
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(!text.contains("Warning: TLC's string order"));
}

#[cfg(feature = "tui")]
#[test]
fn kripke____tui_without_a_terminal____prints_tlc_messages_saying_why() {
    let got = kripke("Counter", "Counter", &["-tui"]);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(text.contains("Warning: -tui needs a terminal; printing TLC's messages instead."));
    assert!(text.contains("5 states generated, 4 distinct states found, 0 states left on queue."));
}

/// Runs `kripke -config <cfg> <spec>` with neither `-xml` nor
/// `KRIPKE_TLC_JAR`: kripke's own front end.
fn kripke_own(spec: &str, cfg: &str) -> Output {
    let root = repo();
    Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(root.join(format!("tests/specs/{cfg}.cfg")))
        .arg(root.join(format!("tests/specs/{spec}")))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap()
}

/// TLC's messages without the lines that name times and versions.
fn masked(o: &Output) -> String {
    stdout(o)
        .lines()
        .filter(|l| {
            !(l.starts_with("Finished in")
                || l.starts_with("Starting")
                || l.starts_with("Running")
                || l.starts_with("Progress")
                || l.starts_with("kripke "))
        })
        // The time a line names: " at 2026-11-25 10:27:35." or
        // " at (2026-11-25 10:27:35)".
        .map(|l| l.split(" at 20").next().unwrap_or(l))
        .map(|l| l.split(" at (20").next().unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Checks `module` (its text, module `name`) with `INIT Init` and `NEXT
/// Next`, through kripke's own front end.
fn kripke_text(name: &str, module: &str) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let spec = dir.path().join(format!("{name}.tla"));
    std::fs::write(&spec, module).unwrap();
    std::fs::write(
        dir.path().join(format!("{name}.cfg")),
        "INIT Init\nNEXT Next\n",
    )
    .unwrap();
    Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-metadir")
        .arg(dir.path().join("meta"))
        .arg(&spec)
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .output()
        .unwrap()
}

#[test]
fn kripke____successor_not_completely_specified____is_reported_with_the_state_as_tlc_does() {
    let module = "---- MODULE W ----\nEXTENDS Naturals\nVARIABLES x, y, z\n\
                  Init == x = 0 /\\ y = 0 /\\ z = 0\nNext == x' = (x + 1) % 3\n====\n";

    let got = kripke_text("W", module);

    // TLC 2026.02.28's lines, word for word.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(75), "{text}");
    let expected = "Error: Successor state is not completely specified by the next-state action. \
                    The following variables are not defined: y, z.\n\n\
                    Error: The behavior up to this point is:\n\
                    State 1: <Initial predicate>\n/\\ x = 0\n/\\ y = 0\n/\\ z = 0\n\n\
                    State 2: <Next line 5, col 9 to line 5, col 24 of module W>\n\
                    /\\ x = 1\n/\\ y = null\n/\\ z = null\n\n\
                    2 states generated, 1 distinct states found, 0 states left on queue.";
    assert!(text.contains(expected), "{text}");
}

#[test]
fn kripke____initial_state_not_completely_specified____is_not_a_legal_state_as_in_tlc() {
    let module = "---- MODULE NI ----\nVARIABLES x, y, z\nInit == x = 0\n\
                  Next == UNCHANGED <<x, y, z>>\n====\n";

    let got = kripke_text("NI", module);

    // TLC 2026.02.28: the state, no counts, exit 255.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(255), "{text}");
    let expected = "Error: current state is not a legal state\n\
                    While working on the initial state:\n\
                    /\\ x = 0\n/\\ y = null\n/\\ z = null\n\n";
    assert!(text.contains(expected), "{text}");
    assert!(!text.contains("states generated"), "{text}");
}

#[test]
fn kripke____assumption_kripke_does_not_evaluate____is_refused_not_reported_false() {
    let dir = tempfile::tempdir().unwrap();
    let spec = dir.path().join("Refused.tla");
    std::fs::write(
        &spec,
        "---- MODULE Refused ----\nEXTENDS TLC\nASSUME Any = 1\n====\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("Refused.cfg"), "").unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-metadir")
        .arg(dir.path().join("meta"))
        .arg(&spec)
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .output()
        .unwrap();

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(75), "{text}");
    assert!(
        text.contains("Error: not supported: Any of module TLC"),
        "{text}"
    );
    assert!(!text.contains("Evaluating assumption"), "{text}");
}

#[test]
fn kripke____module_later_in_the_specifications_file____is_extended_as_sany_finds_it() {
    let got = kripke_own("Inner", "Inner");

    // TLC 2026.02.28: 5 generated, 4 distinct, depth 4.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("5 states generated, 4 distinct states found, 0 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____a_subexpression_by_its_place____gives_a_variable_its_value() {
    let got = (
        kripke("Positional", "Positional", &[]),
        kripke_own("Positional", "Positional"),
    );

    // TLC 2026.02.28: 3 generated, 3 distinct, depth 3.
    for out in [got.0, got.1] {
        let text = stdout(&out);
        assert_eq!(out.status.code(), Some(0), "{text}");
        assert!(
            text.contains("3 states generated, 3 distinct states found, 0 states left on queue."),
            "{text}"
        );
        assert!(
            text.contains("The depth of the complete state graph search is 3."),
            "{text}"
        );
    }
}

#[test]
fn kripke____a_community_operator_that_writes_a_file____is_refused_by_name() {
    let dir = repo().join("crates/kripke/tests/refused");

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join("Refused.cfg"))
        .arg(dir.join("Refused.tla"))
        .current_dir(&dir)
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(75), "{text}");
    assert!(
        text.contains("Error: not supported: CSVWrite of module CSV"),
        "{text}"
    );
    assert!(!dir.join("out.csv").exists());
}

#[test]
fn kripke____properties_tlc_splits____count_tlcs_branches() {
    let got = (
        kripke("Branches", "Branches", &[]),
        kripke_own("Branches", "Branches"),
    );

    // TLC 2026.02.28: 5 branches; 4 generated, 3 distinct, depth 3.
    for out in [got.0, got.1] {
        let text = stdout(&out);
        assert_eq!(out.status.code(), Some(0), "{text}");
        assert!(
            text.contains("Implied-temporal checking--satisfiability problem has 5 branches."),
            "{text}"
        );
        assert!(text.contains("3 distinct states found"), "{text}");
    }
}

/// Runs a model of `crates/kripke/tests/trace` through kripke's own front
/// end.
fn trace_model(name: &str, extra: &[&str]) -> Output {
    let dir = repo().join("crates/kripke/tests/trace");
    let meta = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join(format!("{name}.cfg")))
        .args(extra)
        .arg("-metadir")
        .arg(meta.path())
        .arg(dir.join(format!("{name}.tla")))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap()
}

#[test]
fn kripke____vector_clocks_causal_order____tlcs_order_at_each_fp() {
    // TLC 2026.02.28 with CommunityModules' override (2026-11-27): the
    // unrelated lines in the order of a Java HashMap of the nodes' names
    // under each -fp's polynomial (at -fp 1 "3" and "4" share a bucket).
    for (fp, want) in [
        ("0", r#"<<"4", "2", "3", "0", "1">>"#),
        ("1", r#"<<"2", "3", "4", "0", "1">>"#),
        ("100", r#"<<"4", "0", "2", "1", "3">>"#),
    ] {
        let got = trace_model("Causal", &["-fp", fp]);
        let text = stdout(&got);
        assert_eq!(got.status.code(), Some(0), "{text}");
        assert!(text.lines().any(|l| l == want), "-fp {fp}: {text}");
    }
}

#[test]
fn kripke____view_with_the_level____tells_a_repeated_state_apart() {
    // TLC 2026.02.28: the view is the successor's, at its own level, and
    // `TLCGet("level")'` is one more than the level.
    let got = trace_model("Repeats", &[]);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("5 states generated, 4 distinct states found"),
        "{text}"
    );
    assert!(
        text.contains("The depth of the complete state graph search is 4."),
        "{text}"
    );
}

/// Runs a model of `crates/kripke/tests/lambda`.
fn lambda_model(name: &str) -> Output {
    let dir = repo().join("crates/kripke/tests/lambda");
    let meta = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join(format!("{name}.cfg")))
        .arg("-metadir")
        .arg(meta.path())
        .arg(dir.join(format!("{name}.tla")))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap()
}

#[test]
fn kripke____functions_over_infinite_sets_held_in_values____tlcs_results() {
    let got = lambda_model("Lambdas");

    // TLC 2026.02.28's output (2026-11-27).
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    for line in [
        r#"<<"record", 4>>"#,
        r#"<<"tuple", 6>>"#,
        r#"<<"operator", 5>>"#,
        r#"<<"nested", 5>>"#,
        r#"<<"recursive", 55>>"#,
        r#"<<"table", -2>>"#,
        r#"<<"except", 0, 5>>"#,
        r#"<<"domain", Nat>>"#,
        r#"<<"pairs", -3>>"#,
        r#"<<"sequences", 3>>"#,
        r#"<<"shown", [n \in Nat |-> <expression line 7, col 24 to line 7, col 28 of module Lambdas>]>>"#,
    ] {
        assert!(text.lines().any(|l| l == line), "{line}: {text}");
    }
    assert!(
        text.contains("3 states generated, 3 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____function_over_nat_compared____is_an_error() {
    let got = lambda_model("Compared");

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(10), "{text}");
    assert!(
        text.contains("cannot enumerate the infinite set Nat"),
        "{text}"
    );
}

#[test]
fn kripke____quantifiers_and_filters_over_large_subsets____tlcs_results() {
    let dir = repo().join("crates/kripke/tests/subsets");
    let meta = tempfile::tempdir().unwrap();
    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join("Subsets.cfg"))
        .arg("-metadir")
        .arg(meta.path())
        .arg(dir.join("Subsets.tla"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28's output (2026-11-27).
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    for line in [
        r#"<<"exists", TRUE>>"#,
        r#"<<"forall", TRUE>>"#,
        r#"<<"none", FALSE>>"#,
        r#"<<"filtered", TRUE>>"#,
        r#"<<"filtered-all", TRUE>>"#,
        r#"<<"first", {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11}>>"#,
        r#"<<"first-filtered", {1, 2, 5, 6, 7, 8, 9, 10, 11, 12}>>"#,
    ] {
        assert!(text.lines().any(|l| l == line), "{line}: {text}");
    }
    assert!(
        text.contains("299 states generated, 4 distinct states found"),
        "{text}"
    );
    // A constant definition that prints: evaluated once, as TLC does.
    assert_eq!(
        text.lines().filter(|l| *l == "\"visit\"").count(),
        1,
        "{text}"
    );
}

#[test]
fn kripke____action_after_every_variable_has_its_value____evaluated_not_walked() {
    let dir = repo().join("crates/kripke/tests/assigned");
    let meta = tempfile::tempdir().unwrap();
    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join("Assigned.cfg"))
        .arg("-metadir")
        .arg(meta.path())
        .arg(dir.join("Assigned.tla"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28 (2026-11-27): 10 generated, where walking gave 19.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("10 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____definitions_in_a_loop_over_next_values____tlcs_states() {
    let dir = repo().join("crates/kripke/tests/loopkept");
    let meta = tempfile::tempdir().unwrap();
    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join("LoopKept.cfg"))
        .arg("-metadir")
        .arg(meta.path())
        .arg(dir.join("LoopKept.tla"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28 (2026-11-28). kripke had kept `Before` (`x * 2`, of
    // constant level) from the first state: 42 and 14.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("131 states generated, 25 distinct states found"),
        "{text}"
    );
    assert!(
        text.contains("The depth of the complete state graph search is 3."),
        "{text}"
    );
}

#[test]
fn kripke____definitions_in_an_actions_exists____tlcs_states() {
    let dir = repo().join("crates/kripke/tests/loopkept");
    let meta = tempfile::tempdir().unwrap();
    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join("LoopKeptE.cfg"))
        .arg("-metadir")
        .arg(meta.path())
        .arg(dir.join("LoopKeptE.tla"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28 (2026-11-28).
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("131 states generated, 25 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____subsets_bounded_by_a_first_conjunct____tlcs_states_and_trace() {
    let dir = repo().join("crates/kripke/tests/narrowed");
    let meta = tempfile::tempdir().unwrap();
    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join("Narrowed.cfg"))
        .arg("-metadir")
        .arg(meta.path())
        .arg(dir.join("Narrowed.tla"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28 (2026-11-28): its counts and its trace's states.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains("25 states generated, 24 distinct states found, 21 states left on queue"),
        "{text}"
    );
    let states: Vec<&str> = text.lines().filter(|l| l.starts_with("/\\ ")).collect();
    assert_eq!(
        states,
        [
            "/\\ s = {1, 3}",
            "/\\ x = {}",
            "/\\ s = {1, 3, 4}",
            "/\\ x = {}",
            "/\\ s = {1, 3, 4, 8}",
            "/\\ x = {1, 3, 4, 7}",
        ],
        "{text}"
    );
}

#[test]
fn kripke____subsets_bounded_above_and_below____tlcs_states_and_trace() {
    let dir = repo().join("crates/kripke/tests/narrowed");
    let meta = tempfile::tempdir().unwrap();
    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join("NarrowedBoth.cfg"))
        .arg("-metadir")
        .arg(meta.path())
        .arg(dir.join("NarrowedBoth.tla"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28 (2026-11-28): its counts and its trace's last state.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains("77 states generated, 50 distinct states found, 35 states left on queue"),
        "{text}"
    );
    let states: Vec<&str> = text.lines().filter(|l| l.starts_with("/\\ ")).collect();
    assert_eq!(
        states[states.len().saturating_sub(2)..],
        ["/\\ s = {1, 3, 4, 6, 9}", "/\\ x = {1, 3, 4, 6, 7}"],
        "{text}"
    );
}

/// The quantifier of `Narrowed` and `NarrowedBoth` is at the top of the
/// action, where it is split into an action for each subset and never
/// walked. Under a conjunct it is walked, by the subsets its bounds leave.
#[test]
fn kripke____subsets_bounded_under_a_conjunct____tlcs_states_and_trace() {
    let got = kripke_in("narrowed", "NarrowedUnder");

    // TLC 2026.02.28 (2026-11-28): its counts and its trace's states.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains("25 states generated, 24 distinct states found, 21 states left on queue"),
        "{text}"
    );
    let states: Vec<&str> = text.lines().filter(|l| l.starts_with("/\\ ")).collect();
    assert_eq!(
        states,
        [
            "/\\ s = {1, 3}",
            "/\\ x = {}",
            "/\\ s = {1, 3, 4}",
            "/\\ x = {}",
            "/\\ s = {1, 3, 4, 8}",
            "/\\ x = {1, 3, 4, 7}",
        ],
        "{text}"
    );
}

#[test]
fn kripke____subsets_bounded_above_and_below_under_a_conjunct____tlcs_states_and_trace() {
    let got = kripke_in("narrowed", "NarrowedUnderBoth");

    // TLC 2026.02.28 (2026-11-28): its counts and its trace's last state.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains("77 states generated, 50 distinct states found, 35 states left on queue"),
        "{text}"
    );
    let states: Vec<&str> = text.lines().filter(|l| l.starts_with("/\\ ")).collect();
    assert_eq!(
        states[states.len().saturating_sub(2)..],
        ["/\\ s = {1, 3, 4, 6, 9}", "/\\ x = {1, 3, 4, 6, 7}"],
        "{text}"
    );
}

#[test]
fn kripke____definitions_that_print____evaluated_once_or_at_each_use_as_tlc() {
    let dir = repo().join("crates/kripke/tests/printed");
    let meta = tempfile::tempdir().unwrap();
    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join("Printed.cfg"))
        .arg("-metadir")
        .arg(meta.path())
        .arg(dir.join("Printed.tla"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28 (2026-11-28): "once" once; `Shown`, which reads x,
    // three times for each of the three states.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert_eq!(
        text.lines().filter(|l| *l == "\"once\"").count(),
        1,
        "{text}"
    );
    assert_eq!(
        text.lines().filter(|l| l.starts_with("<<\"x\", ")).count(),
        9,
        "{text}"
    );
}

#[test]
fn kripke____variable_read_before_it_has_a_value____is_reported_in_tlcs_words() {
    let dir = tempfile::tempdir().unwrap();
    let head = "---- MODULE E ----\nEXTENDS Naturals\nVARIABLES x, y\n";
    let cases = [
        (
            "Init == x = y /\\ y = 0\nNext == UNCHANGED <<x, y>>\n",
            "Error: In evaluation, the identifier y is either undefined or not an operator.\nline 4, col 13 to line 4, col 13 of module E\n",
        ),
        (
            "Init == x = 0 /\\ y = 0\nNext == x' = y' + 1 /\\ y' = 0\n",
            "Error: TLC threw an unexpected exception.\nThis was probably caused by an error in the spec or model.\nSee the User Output or TLC Console for clues to what happened.\nThe exception was a java.lang.RuntimeException\n: In evaluation, the identifier y is either undefined or not an operator.\nline 5, col 14 to line 5, col 14 of module E\n",
        ),
    ];
    std::fs::write(dir.path().join("E.cfg"), "INIT Init\nNEXT Next\n").unwrap();

    for (body, want) in cases {
        std::fs::write(dir.path().join("E.tla"), format!("{head}{body}====\n")).unwrap();
        let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
            .arg("-config")
            .arg(dir.path().join("E.cfg"))
            .arg(dir.path().join("E.tla"))
            .arg("-metadir")
            .arg(dir.path().join("states"))
            .env_remove("KRIPKE_TLC_JAR")
            .env_remove("KRIPKE_SANY_JAR")
            .env_remove("KRIPKE_TLA_LIBRARY")
            .output()
            .unwrap();

        // TLC 2026.02.28's text (its nested positions aside) and status.
        let text = stdout(&got);
        assert_eq!(got.status.code(), Some(75), "{text}");
        assert!(text.contains(want), "{text}");
    }
}

#[test]
fn kripke____evaluation_errors____are_framed_as_tlc_frames_them() {
    let dir = tempfile::tempdir().unwrap();
    let head = "---- MODULE F ----\nEXTENDS Naturals, Sequences\nVARIABLE x\n";
    let step = "Next == x < 2 /\\ x' = x + 1\n";
    // Each: the module's rest, the configuration's checks, what TLC
    // 2026.02.28 prints (its nested positions aside), what it does not.
    let cases = [
        (
            format!("Init == x = 0\n{step}Inv == x < 2 \\/ Head(<<>>) = x\n"),
            "INVARIANT Inv",
            "Error: Evaluating invariant Inv failed.\nAttempted to apply Head to the empty sequence.",
            "",
        ),
        (
            format!("Init == x = 0\n{step}Prop == [][x < 1 \\/ Head(<<>>) = 1]_x\n"),
            "PROPERTY Prop",
            "Error: Evaluating action property Prop failed.\nAttempted to apply Head to the empty sequence.",
            "",
        ),
        (
            "Init == x \\in {0, 1, 2}\nNext == x' = x\nInv == x # 1 \\/ Head(<<>>) = x\n"
                .to_owned(),
            "INVARIANT Inv",
            "2 states generated, 2 distinct states found, 2 states left on queue.",
            "The behavior up to this point",
        ),
        (
            "Init == x \\in {0, 1, 2}\nNext == x' = x\nInv == x # 1\n".to_owned(),
            "INVARIANT Inv",
            "Error: Invariant Inv is violated by the initial state:\nx = 1\n",
            "states generated",
        ),
    ];

    for (body, checks, want, not) in cases {
        std::fs::write(dir.path().join("F.tla"), format!("{head}{body}====\n")).unwrap();
        std::fs::write(
            dir.path().join("F.cfg"),
            format!("INIT Init\nNEXT Next\n{checks}\nCHECK_DEADLOCK FALSE\n"),
        )
        .unwrap();
        let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
            .arg("-config")
            .arg(dir.path().join("F.cfg"))
            .arg(dir.path().join("F.tla"))
            .arg("-metadir")
            .arg(dir.path().join("states"))
            .env_remove("KRIPKE_TLC_JAR")
            .env_remove("KRIPKE_SANY_JAR")
            .env_remove("KRIPKE_TLA_LIBRARY")
            .output()
            .unwrap();

        let text = stdout(&got);
        assert!(text.contains(want), "{body}\n{text}");
        assert!(not.is_empty() || !text.contains(not), "{body}\n{text}");
    }
}

#[test]
fn kripke____errors_of_tlcs_evaluator____are_reported_by_where_as_tlc_reports_them() {
    let dir = tempfile::tempdir().unwrap();
    let head = "---- MODULE E ----\nEXTENDS Integers, Sequences, FiniteSets, TLC\nVARIABLES x, y\n";
    let java = "Error: TLC threw an unexpected exception.\nThis was probably caused by an error in the spec or model.\nSee the User Output or TLC Console for clues to what happened.\nThe exception was a java.lang.RuntimeException\n: ";
    let fcn = "Init == x = [i \\in {1, 2} |-> i] /\\ y = 0\n";
    let one = "Init == x = 1 /\\ y = 0\n";
    let up = "Next == x' = 2 /\\ y' = 0\n";
    // Each: the module's rest, the configuration's checks, what TLC
    // 2026.02.28 prints (its nested positions aside), what it does not, and
    // its exit status (255 for a standard module's error in the next-state
    // action, 75 for its evaluator's there and for either elsewhere).
    let cases = [
        // The next-state action: TLC's evaluator's error as a Java
        // exception, a standard module's as it is.
        (
            format!("{fcn}Next == x' = x /\\ y' = x[3] + 1\n"),
            "",
            format!("{java}Attempted to apply function:\n<<1, 2>>\nto argument 3, which is not in the domain of the function. (line 5, col 24 to line 5, col 27 of module E)\nError: The behavior up to this point is:\n"),
            "",
            75,
        ),
        (
            format!("{fcn}Next == x' = x /\\ y' = CHOOSE n \\in {{}} : TRUE\n"),
            "",
            format!("{java}Attempted to compute the value of an expression of form\nCHOOSE x \\in S: P, but no element of S satisfied P.\nline 5, col 24 to line 5, col 45 of module E\n"),
            "",
            75,
        ),
        (
            format!("{fcn}Next == x' = x /\\ y' = Head(<<>>)\n"),
            "",
            "Error: Attempted to apply Head to the empty sequence.".to_owned(),
            "unexpected exception",
            255,
        ),
        // A successor's constraint: as a Java exception, and the behavior
        // up to the successor.
        (
            format!("{one}{up}Con == x = 1 \\/ (1 :> 2)[3] = 1\n"),
            "CONSTRAINT Con",
            format!("{java}Attempted to apply function:\n<<2>>\nto argument 3, which is not in the domain of the function. (line 6, col 17 to line 6, col 27 of module E)\nError: The behavior up to this point is:\nState 1: <Initial predicate>\n/\\ x = 1\n/\\ y = 0\n\nState 2: <Next line 5, col 9 to line 5, col 24 of module E>\n/\\ x = 2\n/\\ y = 0\n"),
            "",
            75,
        ),
        (
            "Init == x = 1 /\\ y = 0\nNext == x' = x + 1 /\\ y' = 0\nAC == x' < 3 \\/ DOMAIN 1 = {}\n".to_owned(),
            "ACTION_CONSTRAINT AC",
            format!("{java}Attempted to apply the operator DOMAIN to a non-function\n(an integer)\nline 6, col 17 to line 6, col 24 of module E\nError: The behavior up to this point is:\n"),
            "",
            75,
        ),
        // An initial state's constraint or invariant: TLC's evaluator's
        // error followed by the state, a standard module's not.
        (
            format!("{one}Next == UNCHANGED <<x, y>>\nCon == DOMAIN 1 = {{}}\n"),
            "CONSTRAINT Con",
            "Error: Attempted to apply the operator DOMAIN to a non-function\n(an integer)\nline 6, col 8 to line 6, col 15 of module E\nWhile working on the initial state:\n/\\ x = 1\n/\\ y = 0\n\n1 states generated, 0 distinct states found, 0 states left on queue.\nThe depth of the complete state graph search is 1.\n".to_owned(),
            "",
            75,
        ),
        (
            "Init == x \\in {1, 2} /\\ y = 0\nNext == UNCHANGED <<x, y>>\nInv == Head(<<>>) = 1\n"
                .to_owned(),
            "INVARIANT Inv",
            "Error: Attempted to apply Head to the empty sequence.".to_owned(),
            "While working",
            75,
        ),
    ];

    for (body, checks, want, not, status) in cases {
        std::fs::write(dir.path().join("E.tla"), format!("{head}{body}====\n")).unwrap();
        std::fs::write(
            dir.path().join("E.cfg"),
            format!("INIT Init\nNEXT Next\n{checks}\n"),
        )
        .unwrap();
        let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
            .arg("-config")
            .arg(dir.path().join("E.cfg"))
            .arg(dir.path().join("E.tla"))
            .arg("-metadir")
            .arg(dir.path().join("states"))
            .env_remove("KRIPKE_TLC_JAR")
            .env_remove("KRIPKE_SANY_JAR")
            .env_remove("KRIPKE_TLA_LIBRARY")
            .output()
            .unwrap();

        let text = stdout(&got);
        assert_eq!(got.status.code(), Some(status), "{body}\n{text}");
        assert!(text.contains(&want), "{body}\n{text}");
        assert!(not.is_empty() || !text.contains(not), "{body}\n{text}");
    }
}

#[test]
fn kripke____evaluation_errors____exit_with_tlcs_status_for_where_they_happen() {
    let dir = tempfile::tempdir().unwrap();
    let head = "---- MODULE X ----\nEXTENDS Naturals, Sequences, TLC\nVARIABLE x\nInit == x = 0\nNext == x < 2 /\\ x' = x + 1\n";
    // Each: the module's rest, the configuration's check, TLC 2026.02.28's
    // status, and a line it prints.
    let cases = [
        (
            "Inv == x < 1 \\/ Head(<<>>) = 1\n",
            "INVARIANT Inv",
            76,
            "Error: Evaluating invariant Inv failed.",
        ),
        (
            "Inv == x < 1 \\/ Assert(FALSE, \"m\")\n",
            "INVARIANT Inv",
            76,
            "Error: Evaluating invariant Inv failed.",
        ),
        (
            "Inv == Head(<<>>) = 1\n",
            "INVARIANT Inv",
            75,
            "Error: Attempted to apply Head to the empty sequence.",
        ),
        (
            "Prop == [][x < 1 \\/ Head(<<>>) = 1]_x\n",
            "PROPERTY Prop",
            255,
            "Error: Evaluating action property Prop failed.",
        ),
        (
            "Prop == [][x < 1 \\/ Assert(FALSE, \"m\")]_x\n",
            "PROPERTY Prop",
            14,
            "Error: Evaluating action property Prop failed.",
        ),
        (
            "Live == <>(x = 5 \\/ (x = 0 \\/ Head(<<>>) = 1))\n",
            "PROPERTY Live",
            255,
            "The exception was a tlc2.tool.EvalException\n: Attempted to apply Head to the empty sequence. (line 6, col 31 to line 6, col 40 of module X)\nFinished in",
        ),
        (
            "Con == x < 1 \\/ <>(x = 2)\n",
            "CONSTRAINT Con",
            75,
            "\n: TLC encountered a temporal formula (<>A) when evaluating a predicate or action.\nline 6, col 17 to line 6, col 25 of module X\n",
        ),
    ];

    for (body, check, status, want) in cases {
        std::fs::write(dir.path().join("X.tla"), format!("{head}{body}====\n")).unwrap();
        std::fs::write(
            dir.path().join("X.cfg"),
            format!("INIT Init\nNEXT Next\n{check}\nCHECK_DEADLOCK FALSE\n"),
        )
        .unwrap();
        let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
            .arg("-config")
            .arg(dir.path().join("X.cfg"))
            .arg(dir.path().join("X.tla"))
            .arg("-metadir")
            .arg(dir.path().join("states"))
            .env_remove("KRIPKE_TLC_JAR")
            .env_remove("KRIPKE_SANY_JAR")
            .env_remove("KRIPKE_TLA_LIBRARY")
            .output()
            .unwrap();

        let text = stdout(&got);
        assert_eq!(got.status.code(), Some(status), "{body}\n{text}");
        assert!(text.contains(want), "{body}\n{text}");
    }
}

#[test]
fn kripke____invariants_and_constraints____are_checked_before_the_search_as_tlc_checks_them() {
    let dir = tempfile::tempdir().unwrap();
    let head = "---- MODULE C ----\nEXTENDS Naturals\nCONSTANT N\nVARIABLE x\nInit == x = 0\nNext == x' = x\n";
    let note = "\nNote that a bug can cause TLC to incorrectly report this error.\nIf you believe your TLA+ or PlusCal specification to be correct,\nplease check if this bug described in LevelNode.java starting at line 590ff affects you.\n";
    // Each: the definition checked, the configuration's line, TLC
    // 2026.02.28's status and a text it prints.
    let cases = [
        (
            "F == x' = x",
            "INVARIANT F",
            76,
            format!("Error: The invariant F is not a state predicate (one with no primes or temporal operators).{note}"),
        ),
        (
            "F == [](x = 0)",
            "INVARIANT F",
            76,
            "Error: The invariant F is not a state predicate (one with no primes or temporal operators).\n".to_owned(),
        ),
        (
            "F == N < 0",
            "INVARIANT F",
            151,
            "Error: The invariant of F is equal to FALSE\n".to_owned(),
        ),
        (
            "F == N < 0",
            "CONSTRAINT F",
            151,
            "Error: The constraint of F is equal to FALSE\n".to_owned(),
        ),
        (
            "F == N < 0",
            "ACTION_CONSTRAINT F",
            151,
            "Error: The action constraint of F is equal to FALSE\n".to_owned(),
        ),
        (
            "F == N > 0",
            "INVARIANT F",
            0,
            "Warning: The invariant F is a constant-level formula (i.e., it contains no variables, primes, or temporal operators) and evaluates to TRUE.".to_owned(),
        ),
        (
            "F == <>(x = 0)",
            "PROPERTY F",
            0,
            "Warning: Temporal properties (PROPERTY or PROPERTIES) are being verified without a behavior specification (SPECIFICATION). Only INIT and NEXT have been provided.".to_owned(),
        ),
        (
            "F == x = 0",
            "PROPERTY F",
            0,
            "Warning: The formula F is a state-level formula, but it was used as a PROPERTY (or PROPERTIES), where a temporal formula is typically expected. State-level formulas used as PROPERTY or PROPERTIES are only checked in the initial state.".to_owned(),
        ),
        (
            "F == x' = x",
            "PROPERTY F",
            151,
            "Error: The formula F at line 7, col 6 to line 7, col 11 of module C is an action-level formula (i.e., it contains no temporal operators).".to_owned(),
        ),
    ];

    for (def, check, status, want) in cases {
        std::fs::write(dir.path().join("C.tla"), format!("{head}{def}\n====\n")).unwrap();
        std::fs::write(
            dir.path().join("C.cfg"),
            format!("CONSTANT N = 3\nINIT Init\nNEXT Next\n{check}\n"),
        )
        .unwrap();
        let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
            .arg("-config")
            .arg(dir.path().join("C.cfg"))
            .arg(dir.path().join("C.tla"))
            .arg("-metadir")
            .arg(dir.path().join("states"))
            .env_remove("KRIPKE_TLC_JAR")
            .env_remove("KRIPKE_SANY_JAR")
            .env_remove("KRIPKE_TLA_LIBRARY")
            .output()
            .unwrap();

        let text = stdout(&got);
        assert_eq!(got.status.code(), Some(status), "{def}\n{text}");
        assert!(text.contains(&want), "{def}\n{text}");
    }
}

/// Runs kripke on `C.tla` in `dir` with `C.cfg` holding `cfg`.
fn kripke_with_cfg(dir: &Path, cfg: &str) -> Output {
    std::fs::write(dir.join("C.cfg"), cfg).unwrap();
    Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join("C.cfg"))
        .arg(dir.join("C.tla"))
        .arg("-metadir")
        .arg(dir.join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap()
}

const SMALL: &str = "---- MODULE C ----\nVARIABLE x\nInit == x = 0\nNext == x' = x\n\
                     Spec == Init /\\ [][Next]_x\n====\n";

#[test]
fn kripke____configuration_names_no_definition____is_tlcs_message_and_status_for_its_kind() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("C.tla"), SMALL).unwrap();
    // Each: the configuration, and TLC 2026.02.28's word for the entry
    // (`ALIAS` it ignores and `POSTCONDITION` fails in Java: kripke's).
    let cases = [
        ("SPECIFICATION Nope", "name"),
        ("INIT Nope\nNEXT Next", "initial predicate"),
        ("INIT Init\nNEXT Nope", "next state action"),
        ("SPECIFICATION Spec\nINVARIANT Nope", "invariant"),
        ("SPECIFICATION Spec\nPROPERTY Nope", "property"),
        ("SPECIFICATION Spec\nCONSTRAINT Nope", "constraint"),
        (
            "SPECIFICATION Spec\nACTION_CONSTRAINT Nope",
            "action constraint",
        ),
        ("SPECIFICATION Spec\nSYMMETRY Nope", "symmetry function"),
        ("SPECIFICATION Spec\nVIEW Nope", "view function"),
        ("SPECIFICATION Spec\nALIAS Nope", "alias"),
        ("SPECIFICATION Spec\nPOSTCONDITION Nope", "post condition"),
    ];

    for (cfg, kind) in cases {
        let got = kripke_with_cfg(dir.path(), cfg);

        let text = stdout(&got);
        let want = format!(
            "Error: The {kind} Nope specified in the configuration file\nis not defined in the \
             specification.\n"
        );
        assert_eq!(got.status.code(), Some(151), "{cfg}\n{text}");
        assert!(text.contains(&want), "{cfg}\n{text}");
    }
}

#[test]
fn kripke____specification_without_initial_predicate_or_action____is_tlcs_error_not_a_pass() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("C.tla"),
        "---- MODULE C ----\nVARIABLE x\nStep == [][x' = x]_x\nFair == WF_x(x' = x)\n\
         Only == x = 0\n====\n",
    )
    .unwrap();
    // Each: the configuration, TLC 2026.02.28's status and its message.
    let no_init = "Error: The configuration file did not specify the initial state predicate.";
    let no_next = "Error: No next state actions defined to generate successor states from.";
    let cases = [
        ("SPECIFICATION Step", 151, no_init),
        ("SPECIFICATION Fair", 151, no_init),
        ("SPECIFICATION Only", 75, no_next),
        ("INIT Only", 75, no_next),
    ];

    for (cfg, status, want) in cases {
        let got = kripke_with_cfg(dir.path(), cfg);

        let text = stdout(&got);
        assert_eq!(got.status.code(), Some(status), "{cfg}\n{text}");
        assert!(text.contains(want), "{cfg}\n{text}");
        assert!(!text.contains("No error has been found"), "{cfg}\n{text}");
    }
}

#[test]
fn kripke____assert_error____is_true_for_tlc_s_message_and_false_for_a_value() {
    let got = kripke("AssertedError", "AssertedError", &[]);

    // TLC 2026.02.28 and 2026.11.28: no error, 3 generated, 3 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("3 states generated, 3 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____assert_error_failing_in_other_words____is_refused_by_name() {
    let out = kripke_in("refused", "AssertErrorWords");

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(75), "{text}");
    assert!(
        text.contains(
            "not supported: AssertError of an expression that fails with kripke's message"
        ),
        "{text}"
    );
}

#[test]
fn kripke____constant_replaced_by_a_definition_that_reads_a_variable____is_refused_as_tlc() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("C.tla"),
        "---- MODULE C ----\nCONSTANT K\nVARIABLE x\nNow == x\nInit == x = 0\n\
         Next == x' = K\n====\n",
    )
    .unwrap();

    let got = kripke_with_cfg(dir.path(), "CONSTANT K <- Now\nINIT Init\nNEXT Next\n");

    // TLC 2026.02.28: this sentence, then what failed when it evaluated
    // the definition; status 151.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(151), "{text}");
    assert!(
        text.contains("Error: The configuration file substitutes constant K with non-constant Now"),
        "{text}"
    );
}

#[test]
fn kripke____enabled_among_a_specifications_initial_conjuncts____is_of_the_state_made() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("C.tla"),
        "---- MODULE C ----\nEXTENDS Naturals\nVARIABLE x\nInit == x \\in 0..3\n\
         Next == x < 2 /\\ x' = x + 1\nSpec == Init /\\ ENABLED Next /\\ [][Next]_x\n====\n",
    )
    .unwrap();

    let got = kripke_with_cfg(dir.path(), "SPECIFICATION Spec\nCHECK_DEADLOCK FALSE\n");

    // TLC 2026.02.28: the two initial states in which Next is enabled.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(text.contains("2 distinct states generated"), "{text}");
    assert!(
        text.contains("4 states generated, 3 distinct states found, 0 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____file_named_otherwise_than_its_module____is_refused_in_sanys_words() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("C.tla"),
        "---- MODULE Other ----\nVARIABLE x\nInit == x = 0\nNext == x' = x\n====\n",
    )
    .unwrap();

    let got = kripke_with_cfg(dir.path(), "INIT Init\nNEXT Next\n");

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(150), "{text}");
    assert!(
        text.contains(
            "File name 'C' does not match the name 'Other' of the top level module it contains."
        ),
        "{text}"
    );
}

#[test]
fn kripke____configuration_that_does_not_parse____names_the_file_with_tlcs_status() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("C.tla"), SMALL).unwrap();

    let got = kripke_with_cfg(dir.path(), "SPECIFICATION Spec\nBOGUS x\n");

    // TLC 2026.11.28's status; 2026.02.28 gives 255.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(151), "{text}");
    assert!(
        text.contains("C.cfg: line 2, column 1: expected a keyword, found BOGUS"),
        "{text}"
    );
}

#[test]
fn kripke____no_configuration_file____names_it_with_tlcs_status() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("C.tla"), SMALL).unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg(dir.path().join("C.tla"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .output()
        .unwrap();

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(151), "{text}");
    assert!(text.contains("Error: cannot read "), "{text}");
    assert!(text.contains("C.cfg"), "{text}");
}

#[test]
fn kripke____warnings____have_tlcs_hint_after_the_first_and_none_with_nowarning() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("W.tla"),
        "---- MODULE W ----\nEXTENDS Naturals\nVARIABLE x\nInit == x = 0\nNext == x' = x\nI == TRUE\nP == x = 0\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("W.cfg"),
        "INIT Init\nNEXT Next\nINVARIANT I\nPROPERTY P\n",
    )
    .unwrap();
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kripke"))
            .arg("-config")
            .arg(dir.path().join("W.cfg"))
            .arg(dir.path().join("W.tla"))
            .arg("-metadir")
            .arg(dir.path().join("states"))
            .args(extra)
            .env_remove("KRIPKE_TLC_JAR")
            .env_remove("KRIPKE_SANY_JAR")
            .env_remove("KRIPKE_TLA_LIBRARY")
            .output()
            .unwrap()
    };

    let warned = stdout(&run(&[]));
    let quiet = stdout(&run(&["-nowarning"]));

    // TLC 2026.02.28's order, its hint once, after the first.
    let hint = "(Use the -nowarning option to disable this warning.)";
    let first = warned.find("Warning: The invariant I").unwrap();
    let second = warned.find("Warning: The formula P").unwrap();
    assert!(first < warned.find(hint).unwrap(), "{warned}");
    assert!(warned.find(hint).unwrap() < second, "{warned}");
    assert_eq!(warned.matches(hint).count(), 1, "{warned}");
    assert!(!quiet.contains("Warning"), "{quiet}");
}

#[test]
fn kripke____semantic_errors____are_all_reported_as_sany_reports_them() {
    let dir = tempfile::tempdir().unwrap();
    let spec = dir.path().join("U.tla");
    std::fs::write(
        &spec,
        "---- MODULE U ----\nEXTENDS Naturals\nVARIABLE x\nF(a, b) == a + b\nInit == x = 0\nNext == x' = F(x) + y\n====\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("U.cfg"), "INIT Init\nNEXT Next\n").unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("U.cfg"))
        .arg(&spec)
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28's text and status for the same file.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(150), "{text}");
    assert!(
        text.contains(
            "Semantic errors:\n\n*** Errors: 2\n\nline 6, col 15 to line 6, col 17 of module U\n\nThe operator F requires 2 arguments.\n\n\nline 6, col 21 to line 6, col 21 of module U\n\nUnknown operator: `y'.\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("Error: Parsing or semantic analysis failed."),
        "{text}"
    );
}

#[test]
fn kripke____without_sany____prints_what_it_prints_through_sanys_export() {
    let root = repo();
    // What kripke-syntax does not lower yet: refused by name.
    let refused: [&str; 0] = [];
    let mut names: Vec<String> = std::fs::read_dir(root.join("tests/specs"))
        .unwrap()
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_suffix(".cfg")
                .map(str::to_owned)
        })
        .filter(|n| root.join(format!("tests/specs/{n}.tla")).exists())
        .filter(|n| {
            root.join(format!("crates/kripke-sany/tests/fixtures/{n}.xml"))
                .exists()
        })
        .filter(|n| !refused.contains(&n.as_str()))
        .collect();
    names.sort();
    let mut differ = Vec::new();

    for n in &names {
        let sany = kripke(n, n, &[]);
        let own = kripke_own(n, n);
        if masked(&sany) != masked(&own) || sany.status.code() != own.status.code() {
            differ.push(format!(
                "{n}:\n--- SANY's\n{}\n--- own\n{}",
                masked(&sany),
                masked(&own)
            ));
        }
    }

    assert!(names.len() > 20, "{names:?}");
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

#[test]
fn kripke____reachability_goals____report_each_shortest_trace_or_not_reached() {
    let one = kripke(
        "Counter",
        "Counter",
        &["-reach", "~Small,~TypeOK", "-workers", "1"],
    );
    let four = kripke(
        "Counter",
        "Counter",
        &["-reach", "~Small,~TypeOK", "-workers", "4"],
    );

    let text = stdout(&one);
    assert_eq!(one.status.code(), Some(0), "{text}");
    assert!(
        text.contains(
            "Goal ~Small is reached by this behavior:\nState 1: <Initial predicate>\nx = 0"
        ),
        "{text}"
    );
    assert!(text.contains("State 4: <Next line"), "{text}");
    assert!(text.contains("Goal ~TypeOK is not reached."), "{text}");
    assert!(
        text.contains("Model checking completed. No error has been found."),
        "{text}"
    );
    assert_eq!(masked(&one), masked(&four));
}

#[test]
fn kripke____every_goal_reached____stops_the_search() {
    let got = kripke("Counter", "Counter", &["-reach", "~Small"]);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("Every reachability goal is reached; the search stops there."),
        "{text}"
    );
}

#[test]
fn kripke____goal_without_a_definition____is_a_configuration_error() {
    let got = kripke("Counter", "Counter", &["-reach", "Nowhere"]);

    assert!(
        stdout(&got).contains("-reach: no definition Nowhere"),
        "{}",
        stdout(&got)
    );
}

#[test]
fn kripke____simulation_of_n_traces____is_the_same_at_any_worker_count() {
    let args = |w: &'static str| {
        [
            "-simulate",
            "num=40",
            "-depth",
            "12",
            "-seed",
            "3",
            "-workers",
            w,
        ]
    };
    let one = kripke("Shapes", "Shapes", &args("1"));
    let four = kripke("Shapes", "Shapes", &args("4"));

    let text = stdout(&one);
    assert!(
        text.contains("Running Random Simulation with seed 3 with 1 worker"),
        "{text}"
    );
    assert!(text.contains("traces generated"), "{text}");
    assert!(
        text.contains("Simulation using seed 3 and aril 0"),
        "{text}"
    );
    assert_eq!(one.status.code(), four.status.code());
    let body = |o: &Output| {
        masked(o)
            .lines()
            .filter(|l| !l.starts_with("Running"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(body(&one), body(&four));
}

#[test]
fn kripke____simulation_violating_an_invariant____prints_tlcs_trace_from_the_initial_predicate() {
    let one = kripke(
        "Counter",
        "CounterSmall",
        &["-simulate", "num=10", "-depth", "10", "-seed", "1"],
    );
    let four = kripke(
        "Counter",
        "CounterSmall",
        &[
            "-simulate",
            "num=10",
            "-depth",
            "10",
            "-seed",
            "1",
            "-workers",
            "4",
        ],
    );

    let text = stdout(&one);
    assert_eq!(one.status.code(), Some(12), "{text}");
    assert!(
        text.contains("Error: Invariant Small is violated."),
        "{text}"
    );
    assert!(text.contains("State 1: <Init line"), "{text}");
    assert!(text.contains("State 4: <Next line"), "{text}");
    let body = |o: &Output| {
        masked(o)
            .lines()
            .filter(|l| !l.starts_with("Running"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(body(&one), body(&four));
}

#[test]
fn kripke____simulation_result____has_its_seed_traces_and_actions() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("result.json");

    kripke(
        "Shapes",
        "Shapes",
        &[
            "-simulate",
            "num=5",
            "-depth",
            "4",
            "-seed",
            "9",
            "-result",
            path.to_str().unwrap(),
        ],
    );

    let json = std::fs::read_to_string(&path).unwrap();
    assert!(json.contains("\"seed\": 9"), "{json}");
    assert!(json.contains("\"traces\": 5"), "{json}");
    assert!(json.contains("\"actions\""), "{json}");
}

#[test]
fn kripke____tlcget_config_random_element_and_cdot____as_tlc() {
    let got = kripke("Configured", "Configured", &["-workers", "2"]);

    // TLC 2026.02.28 with -Dtlc2.tool.impl.Tool.cdot=true: the states in
    // the middle of `Inc \cdot Double` count as generated.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("7 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____postcondition____is_checked_after_the_search_as_tlc() {
    let holds = kripke("Postcondition", "Postcondition", &[]);
    let fails = kripke("Postcondition", "PostconditionFalse", &[]);

    assert_eq!(holds.status.code(), Some(0), "{}", stdout(&holds));
    assert!(stdout(&holds).contains("Model checking completed. No error has been found."));
    let text = stdout(&fails);
    assert_eq!(fails.status.code(), Some(10), "{text}");
    assert!(
        text.contains(
            "Error: Assumption line 13, col 15 to line 13, col 36 of module Postcondition is false."
        ),
        "{text}"
    );
    assert!(
        text.contains("4 states generated, 4 distinct states found, 0 states left on queue."),
        "{text}"
    );
    assert!(!text.contains("No error has been found"), "{text}");
}

#[test]
fn kripke____temporal_formula_in_the_specification____is_a_hypothesis_of_the_properties() {
    let holds = kripke("Hypothesis", "Hypothesis", &[]);
    let fails = kripke("Hypothesis", "HypothesisRecurs", &[]);

    assert_eq!(holds.status.code(), Some(0), "{}", stdout(&holds));
    let text = stdout(&fails);
    assert_eq!(fails.status.code(), Some(13), "{text}");
    assert!(text.contains("State 3: Stuttering"), "{text}");
}

#[test]
fn kripke____fairness_of_next_under_a_constraint____enabled_takes_no_constraint_as_tlc() {
    let holds = kripke("FairNext", "FairNext", &[]);
    let fails = kripke("FairNext", "FairNextFails", &[]);

    assert_eq!(holds.status.code(), Some(0), "{}", stdout(&holds));
    let text = stdout(&fails);
    assert_eq!(fails.status.code(), Some(13), "{text}");
    assert!(text.contains("State 5: Stuttering"), "{text}");
}

#[test]
fn kripke____postcondition_after_a_simulation____reads_its_stats_as_tlc() {
    let sim = ["-simulate", "num=3", "-depth", "4", "-seed", "7"];

    let holds = kripke("SimPost", "SimPost", &sim);
    let fails = kripke("SimPost", "SimPostFalse", &sim);

    let text = stdout(&holds);
    assert_eq!(holds.status.code(), Some(0), "{text}");
    // TLC 2026.02.28 gives the actions as empty records, `[]`.
    assert!(
        text.contains(
            "[ traces |-> 3,\n  behavior |-> [id |-> 3, actions |-> []],\n  worker |-> 0,\n  actions |-> [],"
        ),
        "{text}"
    );
    assert!(
        text.contains("  levelmean |-> 4,\n  levelvariance |-> 0 ]"),
        "{text}"
    );
    let text = stdout(&fails);
    assert_eq!(fails.status.code(), Some(10), "{text}");
    assert!(
        text.contains(
            "Error: Assumption line 12, col 14 to line 12, col 39 of module SimPost is false.\n\
             Progress: 13 states checked, 3 traces generated"
        ),
        "{text}"
    );
    assert!(!text.contains("Simulation using seed"), "{text}");
}

#[test]
fn kripke____values_longer_than_a_line____are_broken_as_tlc_breaks_them() {
    let out = kripke("Wrap", "Wrap", &[]);

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(12), "{text}");
    assert!(text.contains("\"hello\"  TRUE\n"), "{text}");
    assert!(
        text.contains(
            "/\\ x = [ alpha |-> 100,\n  beta |-> 2,\n  gamma |-> 3,\n  delta |-> 4,\n  \
             epsilon |-> 5,\n  zeta |-> 6,\n  eta |-> 7,\n  theta |-> 8 ]\n\
             /\\ y = { <<\"ten\">>,\n  <<\"one\", \"two\", \"three\">>,\n  \
             <<\"four\", \"five\", \"six\">>,\n  <<\"seven\", \"eight\", \"nine\">> }"
        ),
        "{text}"
    );
}

#[test]
fn kripke____temporal_property_in_a_simulation____checked_on_each_trace_as_tlc() {
    let sim = ["-simulate", "num=5", "-depth", "10", "-seed", "1"];
    let four = [&sim[..], &["-workers", "4"]].concat();

    let fails = kripke("SimLive", "SimLive", &sim);
    let fails4 = kripke("SimLive", "SimLive", &four);
    let holds = kripke("SimLive", "SimLiveHolds", &sim);
    let stutters = kripke("FairNext", "FairNextFails", &sim);

    let text = stdout(&fails);
    assert_eq!(fails.status.code(), Some(13), "{text}");
    assert!(
        text.contains(
            "Back to state 1: <Next line 7, col 9 to line 7, col 24 of module SimLive>\n\n\
             The number of states generated: 11"
        ),
        "{text}"
    );
    assert!(
        text.contains("Progress: 11 states checked, 1 traces generated (trace length: mean=0,"),
        "{text}"
    );
    let text4 = stdout(&fails4);
    assert_eq!(
        text.lines()
            .filter(|l| l.starts_with("State ") || l.starts_with("Back"))
            .collect::<Vec<_>>(),
        text4
            .lines()
            .filter(|l| l.starts_with("State ") || l.starts_with("Back"))
            .collect::<Vec<_>>()
    );
    assert_eq!(holds.status.code(), Some(0), "{}", stdout(&holds));
    let text = stdout(&stutters);
    assert_eq!(stutters.status.code(), Some(13), "{text}");
    assert!(
        text.contains("State 5: Stuttering\nThe number of states generated"),
        "{text}"
    );
}

#[test]
fn kripke____strings_made_during_the_search____are_values_as_tlc() {
    let out = kripke("MadeStrings", "MadeStrings", &[]);

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(12), "{text}");
    assert!(
        text.contains("/\\ seen = {\"n0\", \"n3\", \"n1\", \"n2\"}\n/\\ x = 3\n/\\ label = \"n3\""),
        "{text}"
    );
    assert!(
        text.contains("4 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____tlcget_revision____is_the_tlc_release_followed() {
    let out = kripke("Revision", "Revision", &["-deadlock"]);

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains("\"b9e4b69\"\n"), "{text}");
}

#[test]
fn kripke____recursive_operator_passing_its_operator_on____terminates_as_tlc() {
    let out = kripke("Recursive", "Recursive", &[]);

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains("3 distinct states found"), "{text}");
}

#[test]
fn kripke____false_assert____tlc_message_and_status() {
    let out = kripke("Asserted", "Asserted", &[]);

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(14), "{text}");
    assert!(
        text.contains(
            "Error: The first argument of Assert evaluated to FALSE; the second argument was:\n\
             <<\"x too big\", 2>>\nError: The behavior up to this point is:"
        ),
        "{text}"
    );
}

#[test]
fn kripke____search_that_finds_nothing____prints_tlc_outdegree_line() {
    let one = kripke("SimLive", "SimLiveHolds", &["-workers", "1"]);
    let four = kripke("SimLive", "SimLiveHolds", &["-workers", "4"]);

    let line = "The average outdegree of the complete state graph is 1 (minimum is 0, the maximum 1 \
                and the 95th percentile is 1).\n";
    assert!(stdout(&one).contains(line), "{}", stdout(&one));
    assert!(stdout(&four).contains(line), "{}", stdout(&four));
}

#[test]
fn kripke____two_forms_of_one_value____each_state_keeps_its_own_as_tlc() {
    let out = kripke("Forms", "Forms", &["-deadlock"]);

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains("5 distinct states found"), "{text}");
}

#[test]
fn kripke____recursion_too_deep____is_an_error_not_an_abort() {
    let out = kripke("Deep", "Deep", &[]);

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(75), "{text}");
    assert!(text.contains("operators applied more than "), "{text}");
}

/// Runs kripke, with its own front end, on `dir`'s `name.tla` and
/// `name.cfg`, a directory of `crates/kripke/tests`.
fn kripke_in(dir: &str, name: &str) -> Output {
    let dir = repo().join("crates/kripke/tests").join(dir);
    let meta = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.join(format!("{name}.cfg")))
        .arg("-metadir")
        .arg(meta.path())
        .arg(dir.join(format!("{name}.tla")))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap()
}

#[test]
fn kripke____extended_module_that_does_not_parse____is_reported_with_its_error() {
    let out = kripke_in("unparsed", "Unparsed");

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(150), "{text}");
    assert!(text.contains("Broken.tla: line "), "{text}");
    assert!(!text.contains("cannot find module"), "{text}");
}

#[test]
fn kripke____recursion_through_set_constructors____is_an_error_not_an_abort() {
    let out = kripke_in("recursion", "Perms");

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(75), "{text}");
    assert!(
        text.contains("a recursion that would overflow the stack"),
        "{text}"
    );
    assert!(text.contains("of module Perms"), "{text}");
}

#[test]
fn kripke____recursive_definition_without_parameters____is_an_error_not_an_abort() {
    let out = kripke_in("recursion", "Constant");

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(75), "{text}");
    assert!(text.contains("operators applied more than "), "{text}");
}

#[test]
fn kripke____recursion_through_a_replacement_of_the_configuration____is_an_error_not_an_abort() {
    let dir = repo().join("crates/kripke/tests/recursion");
    // An action replaced, which the walk of the initial predicate expands,
    // and a definition replaced that is evaluated to a value.
    for cfg in ["Cyclic.cfg", "CyclicValue.cfg"] {
        let meta = tempfile::tempdir().unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_kripke"))
            .arg("-config")
            .arg(dir.join(cfg))
            .arg("-metadir")
            .arg(meta.path())
            .arg(dir.join("Cyclic.tla"))
            .env_remove("KRIPKE_TLC_JAR")
            .env_remove("KRIPKE_TLA_LIBRARY")
            .output()
            .unwrap();

        let text = stdout(&out);
        assert_eq!(out.status.code(), Some(75), "{cfg}\n{text}");
        assert!(
            text.contains("a recursion that would overflow the stack"),
            "{cfg}\n{text}"
        );
    }
}

#[test]
fn kripke____enabled_of_an_instance_whose_variables_are_one____each_is_its_own_as_tlc() {
    let out = kripke_in("enabled", "Shared");

    // TLC 2026.02.28 and 2026.11.28: the invariant holds.
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(
        text.contains("3 states generated, 2 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____definition_that_is_a_variable_on_the_left_of_an_equation____is_assigned_as_tlc() {
    let out = kripke_in("assigned", "Named");

    // TLC 2026.02.28 (2026-11-29).
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(
        text.contains("13 states generated, 6 distinct states found, 0 states left on queue."),
        "{text}"
    );
    assert!(
        text.contains("The depth of the complete state graph search is 4."),
        "{text}"
    );
}

#[test]
fn kripke____instance_entered_inside_an_enabled____its_variables_are_what_stands_for_them() {
    let out = kripke_in("enabled", "Entered");

    // TLC 2026.02.28 and 2026.11.28: the invariant `ENABLED Next` holds.
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(
        text.contains("3 states generated, 2 distinct states found"),
        "{text}"
    );
}

/// A release build's limits on an expression's depth and height are those
/// its 64 MB threads hold; a debug build's frames are several times larger,
/// so its limits are lower, and it refuses what a release build checks.
#[test]
fn kripke____expression_nested_300_deep____is_read_as_tlc_reads_it_or_refused_in_a_debug_build() {
    let out = kripke_in("nested", "ElseIf");

    let text = stdout(&out);
    if cfg!(debug_assertions) {
        assert_eq!(out.status.code(), Some(150), "{text}");
        assert!(
            text.contains("expressions nested more than 128 deep"),
            "{text}"
        );
    } else {
        assert_eq!(out.status.code(), Some(0), "{text}");
        assert!(text.contains("301 distinct states found"), "{text}");
    }
}

#[test]
fn kripke____expression_nested_2500_high____is_checked_or_refused_in_a_debug_build() {
    let out = kripke_in("nested", "Tall");

    let text = stdout(&out);
    if cfg!(debug_assertions) {
        assert_eq!(out.status.code(), Some(150), "{text}");
        assert!(text.contains("more than 1000 operators high"), "{text}");
    } else {
        assert_eq!(out.status.code(), Some(0), "{text}");
        assert!(text.contains("7 distinct states found"), "{text}");
    }
}

/// TLC 2026.02.28 fails on this model (`the identifier x is either
/// undefined or not an operator`, evaluating the inner `ENABLED` in the
/// outer one's empty next state); kripke panicked on it. What is checked
/// here is that the walk ends, with the one state the model has.
#[test]
fn kripke____unchanged_entered_again_while_listing_its_variables____does_not_panic() {
    let out = kripke_in("reentered", "Outer");

    let text = stdout(&out);
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(!errors.contains("already mutably borrowed"), "{errors}");
    assert_eq!(out.status.code(), Some(0), "{text}{errors}");
    assert!(text.contains("1 distinct states found"), "{text}");
}

#[test]
fn kripke____implication_argument_and_assigned_unchanged_as_actions____tlcs_counts() {
    let out = kripke("ActionForms", "ActionForms", &[]);

    // TLC 2026.02.28 (2026-11-28).
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(
        text.contains("9 states generated, 4 distinct states found, 0 states left on queue."),
        "{text}"
    );
    assert!(
        text.contains("The depth of the complete state graph search is 4."),
        "{text}"
    );
}

#[test]
fn kripke____constant_replaced_by_a_constant____takes_its_value_as_tlc() {
    let out = kripke("ByConstant", "ByConstant", &[]);

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains("1 distinct states found"), "{text}");
}

#[test]
fn kripke____random_subset____k_elements_or_all_as_tlc() {
    let one = kripke("Randomized", "Randomized", &["-workers", "1"]);
    let four = kripke("Randomized", "Randomized", &["-workers", "4"]);

    assert_eq!(one.status.code(), Some(0), "{}", stdout(&one));
    assert!(
        stdout(&one).contains("3 distinct states found"),
        "{}",
        stdout(&one)
    );
    assert!(
        stdout(&four).contains("3 distinct states found"),
        "{}",
        stdout(&four)
    );
}

#[test]
fn kripke____ioenv____is_the_environment_as_tlc() {
    let out = kripke("Environ", "Environ", &[]);

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains("1 distinct states found"), "{text}");
}

#[test]
fn kripke____tlcset_exit____ends_the_run_with_no_error_as_tlc() {
    let search = kripke("Exits", "Exits", &["-workers", "4"]);
    let sim = kripke(
        "Exits",
        "Exits",
        &["-simulate", "num=50", "-depth", "20", "-seed", "1"],
    );

    let text = stdout(&search);
    assert_eq!(search.status.code(), Some(0), "{text}");
    assert!(
        text.contains("7 states generated, 7 distinct states found, 1 states left on queue."),
        "{text}"
    );
    let text = stdout(&sim);
    assert_eq!(sim.status.code(), Some(0), "{text}");
    assert!(
        text.contains("Progress: 7 states checked, 1 traces generated"),
        "{text}"
    );
}

#[test]
fn kripke____property_initial_condition____not_checked_by_a_simulation_as_tlc() {
    let search = kripke("SimInitial", "SimInitial", &[]);
    let sim = kripke(
        "SimInitial",
        "SimInitial",
        &["-simulate", "num=10", "-depth", "5"],
    );

    assert_eq!(search.status.code(), Some(13), "{}", stdout(&search));
    assert_eq!(sim.status.code(), Some(0), "{}", stdout(&sim));
}

#[test]
fn kripke____two_variables_of_one_quantifier____first_varies_fastest_as_tlc() {
    let out = kripke("Odometer", "Odometer", &[]);

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(12), "{text}");
    assert!(text.contains("State 2: <Next"), "{text}");
    assert!(text.contains("x = <<2, 1>>"), "{text}");
}

#[test]
fn kripke____initial_predicate_once_assigned____evaluates_the_rest_as_tlc() {
    let out = kripke("InitTail", "InitTail", &[]);

    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(
        text.contains("Finished computing initial states: 2 distinct states generated"),
        "{text}"
    );
}

/// Starts `kripke` on the endless `WalkWide` with `extra`, sends it SIGINT
/// once it has searched for a while, and waits for it.
#[cfg(unix)]
fn interrupted(extra: &[&str]) -> Output {
    let root = repo();
    let child = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-xml")
        .arg(root.join("crates/kripke-sany/tests/fixtures/Walk.xml"))
        .arg("-config")
        .arg(root.join("tests/specs/WalkWide.cfg"))
        .args(["-deadlock", "-workers", "2"])
        .args(extra)
        .arg(root.join("tests/specs/Walk"))
        .env_remove("KRIPKE_TLC_JAR")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let sent = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(sent.success());
    child.wait_with_output().unwrap()
}

#[cfg(unix)]
#[test]
fn kripke____sigint_with_checkpoints_on____stops_with_a_checkpoint_and_says_where() {
    let tmp = tempfile::tempdir().unwrap();
    let meta = tmp.path().join("meta");
    let shown = meta.display().to_string();

    // TLC's thirty minutes between checkpoints: none is due.
    let got = interrupted(&["-checkpoint", "30", "-metadir", &shown]);

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(255), "{text}");
    assert!(
        text.contains("The search was stopped before it finished."),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "Its checkpoint is in {shown}: -recover {shown} goes on from it."
        )),
        "{text}"
    );
    assert!(text.contains("distinct states found"), "{text}");
    assert!(meta.join("checkpoint.json").is_file());
}

#[cfg(unix)]
#[test]
fn kripke____sigint_without_checkpoints____ends_the_run_at_once() {
    use std::os::unix::process::ExitStatusExt;
    let tmp = tempfile::tempdir().unwrap();
    let meta = tmp.path().join("meta");

    let got = interrupted(&["-checkpoint", "0", "-metadir", &meta.display().to_string()]);

    // Killed by the signal: no status of its own, no summary.
    assert_eq!(got.status.code(), None);
    assert_eq!(got.status.signal(), Some(2));
    assert!(!stdout(&got).contains("The search was stopped"));
    assert!(!meta.join("checkpoint.json").exists());
}

/// kripke's own front end on `tests/specs/Counter`, with `extra` options.
fn own(cfg: &str, extra: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-metadir")
        .arg(dir.path())
        .arg("-config")
        .arg(repo().join(format!("tests/specs/{cfg}.cfg")))
        .args(extra)
        .arg(repo().join("tests/specs/Counter"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .output()
        .unwrap()
}

#[test]
fn kripke____inv_option____checks_the_expression_after_the_configuration_s() {
    let got = own("Counter", &["-inv", "x < 2"]);

    // TLC 2026.02.28: the expression is an invariant named by the time,
    // violated in the third state.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(text.contains("Error: Invariant __DebuggerExpr__"), "{text}");
    assert!(
        text.contains("is violated.\nError: The behavior up to this point is:"),
        "{text}"
    );
    assert!(
        text.contains(
            "State 3: <Next line 13, col 9 to line 13, col 39 of module Counter>\nx = 2\n"
        ),
        "{text}"
    );
}

#[test]
fn kripke____inv_option_that_does_not_parse____is_refused_in_tlc_s_words() {
    let got = own("Counter", &["-inv", "x <"]);

    // TLC 2026.02.28 prints its first sentence twice, without a space.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(150), "{text}");
    assert!(
        text.contains("Error: Parsing or semantic analysis failed.Parsing or semantic analysis failed.Syntax error while parsing breakpoint expression \"x <\""),
        "{text}"
    );
}

#[test]
fn kripke____post_condition_option____checks_the_module_s_operator_after_the_search() {
    let holds = own("Counter", &["-postCondition", "CounterDone!Four"]);
    let fails = own("Counter", &["-postCondition", "CounterDone!Five"]);

    // TLC 2026.02.28: Four holds; Five is reported as a false assumption,
    // exit 10.
    assert_eq!(holds.status.code(), Some(0), "{}", stdout(&holds));
    let text = stdout(&fails);
    assert_eq!(fails.status.code(), Some(10), "{text}");
    assert!(
        text.contains(
            "Error: Assumption line 5, col 9 to line 5, col 36 of module CounterDone is false."
        ),
        "{text}"
    );
}

#[test]
fn kripke____continue____prints_each_violation_then_tlc_s_pass() {
    let got = kripke("Continued", "Continued", &["-continue"]);

    // TLC 2026.02.28: six violations, each with its behavior, then "No
    // error has been found." and exit 0.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert_eq!(
        text.matches(" is violated.\nError: The behavior up to this point is:\n")
            .count(),
        6,
        "{text}"
    );
    assert!(
        text.contains("Error: Invariant NotTwo is violated.\nError: The behavior up to this point is:\nState 1: <Initial predicate>\n/\\ x = 0\n/\\ y = 0\n\nState 2: <Next line 7, col 12 to line 7, col 45 of module Continued>\n/\\ x = 1\n/\\ y = 0\n\nState 3: <Next line 7, col 12 to line 7, col 45 of module Continued>\n/\\ x = 2\n/\\ y = 0\n\nError: Invariant NoY is violated."),
        "{text}"
    );
    assert!(
        text.contains("Model checking completed. No error has been found."),
        "{text}"
    );
    assert!(
        text.contains("18 states generated, 12 distinct states found, 0 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____dump____writes_the_states_as_tlc_writes_them() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("states");

    let got = kripke("Counter", "Counter", &["-dump", file.to_str().unwrap()]);

    // TLC 2026.02.28 adds `.dump` and writes each state as found.
    assert_eq!(got.status.code(), Some(0), "{}", stdout(&got));
    let written = std::fs::read_to_string(dir.path().join("states.dump")).unwrap();
    assert_eq!(
        written,
        "State 1:\nx = 0\n\nState 2:\nx = 1\n\nState 3:\nx = 2\n\nState 4:\nx = 3\n\n"
    );
}

#[test]
fn kripke____dump_dot____writes_the_state_graph_as_tlc_draws_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("graph");

    let got = kripke(
        "Continued",
        "Continued",
        &[
            "-continue",
            "-dump",
            "dot,colorize,actionlabels",
            file.to_str().unwrap(),
        ],
    );

    // TLC 2026.02.28 (with -continue past the invariants): `.dot` added;
    // an edge a step generated (17), a node a state (12), the initial one
    // filled; ranks of the levels whose states have successors (the last
    // one's has none); one action's definition, so no legend.
    assert_eq!(got.status.code(), Some(0), "{}", stdout(&got));
    let written = std::fs::read_to_string(dir.path().join("graph.dot")).unwrap();
    assert!(written.starts_with("strict digraph DiskGraph {\nnode [shape=box,style=rounded]\nedge [colorscheme=\"paired12\"]\nnodesep=0.35;\nsubgraph cluster_graph {\ncolor=\"white\";\n"), "{written}");
    assert_eq!(written.matches(" -> ").count(), 17, "{written}");
    assert_eq!(
        written
            .matches("[label=\"Next\",color=\"2\",fontcolor=\"2\"];")
            .count(),
        17,
        "{written}"
    );
    assert_eq!(written.matches("style = filled]").count(), 1, "{written}");
    assert_eq!(written.matches(",tooltip=\"").count(), 11, "{written}");
    assert_eq!(written.matches("{rank = same; ").count(), 5, "{written}");
    assert!(written.ends_with(";}\n}\n}"), "{written}");
    assert!(!written.contains("cluster_legend"), "{written}");
}

#[test]
fn kripke____dump_trace_tla____writes_the_counterexample_as_tlc_does() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("found.tla");

    let got = kripke(
        "Counter",
        "CounterSmall",
        &["-dumpTrace", "tla", file.to_str().unwrap()],
    );

    // TLC 2026.02.28 with CommunityModules, byte for byte.
    assert_eq!(got.status.code(), Some(12), "{}", stdout(&got));
    let at = "[name |-> \"Next\", location |-> [beginLine |-> 13, beginColumn |-> 9, endLine |-> 13, endColumn |-> 39, module |-> \"Counter\"]]";
    let want = format!(
        "---- MODULE found ----\nLOCAL INSTANCE TLC\n\nCounterExample == \n\t[action |-> {{<<<<1, [x |-> 0]>>, {at}, <<2, [x |-> 1]>>>>, <<<<2, [x |-> 1]>>, {at}, <<3, [x |-> 2]>>>>, <<<<3, [x |-> 2]>>, {at}, <<4, [x |-> 3]>>>>}}, state |-> {{<<1, [x |-> 0]>>, <<2, [x |-> 1]>>, <<3, [x |-> 2]>>, <<4, [x |-> 3]>>}}]\n\n===="
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), want);
}

#[test]
fn kripke____dump_trace_to_a_missing_directory____still_prints_the_counterexample() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("missing/found.tla");

    let got = kripke(
        "Counter",
        "CounterSmall",
        &["-dumpTrace", "tla", file.to_str().unwrap()],
    );

    // TLC 2026.02.28 too prints the violation, the behavior, an error for
    // the file and the counts, and exits with 12.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    let at = |part: &str| text.find(part).unwrap_or_else(|| panic!("{part}: {text}"));
    assert!(at("Error: Invariant Small is violated.") < at("State 4: "));
    assert!(at("State 4: ") < at("Error: cannot write the dump: "));
    assert!(at("Error: cannot write the dump: ") < at("distinct states found"));
}

#[cfg(target_os = "linux")]
#[test]
fn kripke____dump_that_cannot_be_finished____keeps_the_verdict_and_fails() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("graph");
    std::os::unix::fs::symlink("/dev/full", dir.path().join("graph.dot")).unwrap();

    let got = kripke(
        "Counter",
        "Counter",
        &["-dump", "dot", file.to_str().unwrap()],
    );

    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(255), "{text}");
    assert!(text.contains("No error has been found."), "{text}");
    assert!(text.contains("Error: cannot write the dump: "), "{text}");
}

#[test]
fn kripke____dump_dot_constrained____draws_the_steps_outside_the_constraints() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("graph");

    let got = kripke(
        "Constrained",
        "Constrained",
        &["-dump", "dot,constrained", file.to_str().unwrap()],
    );

    // TLC 2026.02.28: the step to x = 2 labeled with a newline and the
    // constraint's place, x = 2 filled light yellow, x = 1 ranked.
    assert_eq!(got.status.code(), Some(0), "{}", stdout(&got));
    let written = std::fs::read_to_string(dir.path().join("graph.dot")).unwrap();
    assert!(written.contains(" [label=\"\nline 8, col 10 to line 8, col 14 of module Constrained\",color=\"black\",fontcolor=\"black\"];\n"), "{written}");
    assert!(
        written.contains(
            " [label=\"x = 2\",tooltip=\"x = 2\",style = filled, fillcolor=lightyellow];\n"
        ),
        "{written}"
    );
    assert_eq!(written.matches("{rank = same; ").count(), 2, "{written}");
}

#[test]
fn kripke____initial_states_all_outside_the_constraint____have_tlcs_depth_one() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("D.tla"),
        "---- MODULE D ----\nEXTENDS Integers\nVARIABLE x\nInit == x \\in {1, 2}\nNext == x' = x\nCon == x > 5\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("D.cfg"),
        "INIT Init\nNEXT Next\nCONSTRAINT Con\n",
    )
    .unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("D.cfg"))
        .arg(dir.path().join("D.tla"))
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28: 2 generated, none kept, and depth 1 all the same.
    let text = stdout(&got);
    assert!(
        text.contains("2 states generated, 0 distinct states found"),
        "{text}"
    );
    assert!(
        text.contains("The depth of the complete state graph search is 1."),
        "{text}"
    );
}

#[test]
fn kripke____except_outside_the_domain____warns_as_tlc_does() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("W.tla"),
        "---- MODULE W ----\nEXTENDS Integers\nVARIABLE f\nInit == f = <<0>>\n\
         Next == f[1] < 2 /\\ f' = [[f EXCEPT ![1] = @ + 1] EXCEPT ![5] = 0]\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("W.cfg"),
        "INIT Init\nNEXT Next\nCHECK_DEADLOCK FALSE\n",
    )
    .unwrap();
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kripke"))
            .args(extra)
            .arg("-config")
            .arg(dir.path().join("W.cfg"))
            .arg(dir.path().join("W.tla"))
            .arg("-metadir")
            .arg(dir.path().join("states"))
            .env_remove("KRIPKE_TLC_JAR")
            .env_remove("KRIPKE_SANY_JAR")
            .env_remove("KRIPKE_TLA_LIBRARY")
            .output()
            .unwrap()
    };

    let (warned, quiet) = (run(&[]), run(&["-nowarning"]));

    // TLC 2026.02.28: the warning once with its hint and once more without,
    // as TLC keeps the message printed with the hint; none with -nowarning.
    let warning = "Warning: The EXCEPT was applied to non-existing fields of the value at\nline 5, col 27 to line 5, col 49 of module W\n";
    let text = stdout(&warned);
    assert!(
        text.contains(&format!(
            "{warning}(Use the -nowarning option to disable this warning.)\n{warning}"
        )),
        "{text}"
    );
    assert_eq!(text.matches("Warning: The EXCEPT").count(), 2, "{text}");
    assert!(
        !stdout(&quiet).contains("Warning: The EXCEPT"),
        "{}",
        stdout(&quiet)
    );
}

#[test]
fn kripke____unchanged_of_a_constant_put_for_a_variable____holds() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("U.tla"),
        "---- MODULE U ----\nEXTENDS Naturals\nVARIABLES y\nk == 1\nINSTANCE Inner WITH x <- k\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("Inner.tla"),
        "---- MODULE Inner ----\nEXTENDS Naturals\nVARIABLES x, y\nInit == x \\in {1, 2} /\\ y = 0\n\
         Next == y < 3 /\\ y' = y + 1 /\\ UNCHANGED <<x>>\nSpec == Init /\\ [][Next]_<<x, y>>\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("U.cfg"),
        "SPECIFICATION Spec\nCHECK_DEADLOCK FALSE\n",
    )
    .unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("U.cfg"))
        .arg(dir.path().join("U.tla"))
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28 (its test Github702): `x` is the constant `k`, which no
    // step changes: 4 generated, 4 distinct.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("4 states generated, 4 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____specification_applied_to_arguments____is_taken_apart_as_tlc_does() {
    // TLC 2026.02.28 gives the same verdicts, 4 states generated, 3 distinct.
    let cases = [
        (
            "SPECIFICATION S\nPROPERTY Live\n",
            0,
            "No error has been found",
        ),
        (
            "SPECIFICATION U\nPROPERTY Live\n",
            13,
            "Temporal properties were violated",
        ),
        (
            "SPECIFICATION S\nINVARIANT Inv\n",
            12,
            "Invariant Inv is violated",
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("P.tla"),
        "---- MODULE P ----\nEXTENDS Naturals\nVARIABLE x\nStep(n) == x' = (x + 1) % n\n\
         Spec(n, Fair(_)) == x = 0 /\\ [][Step(n)]_x /\\ Fair(n)\nWFStep(n) == WF_x(Step(n))\n\
         None(n) == TRUE\nS == Spec(3, WFStep)\nU == Spec(3, None)\nLive == []<>(x = 2)\n\
         Inv == x < 2\n====\n",
    )
    .unwrap();

    let got: Vec<(Option<i32>, String)> = cases
        .iter()
        .map(|(cfg, _, _)| {
            std::fs::write(dir.path().join("P.cfg"), cfg).unwrap();
            let out = Command::new(env!("CARGO_BIN_EXE_kripke"))
                .arg("-config")
                .arg(dir.path().join("P.cfg"))
                .arg(dir.path().join("P.tla"))
                .arg("-metadir")
                .arg(dir.path().join("states"))
                .env_remove("KRIPKE_TLC_JAR")
                .env_remove("KRIPKE_SANY_JAR")
                .env_remove("KRIPKE_TLA_LIBRARY")
                .output()
                .unwrap();
            (out.status.code(), stdout(&out))
        })
        .collect();

    for ((_, status, says), (code, text)) in cases.iter().zip(&got) {
        assert_eq!(*code, Some(*status), "{text}");
        assert!(text.contains(says), "{text}");
    }
}

#[test]
fn kripke____parametrized_instance_as_the_specification____is_checked() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("Q.tla"),
        "---- MODULE Q ----\nEXTENDS Naturals\nVARIABLE y\nIM(x, k) == INSTANCE Qa\n\
         S == IM(y, 4)!Spec\nLive == <>(y = 3)\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("Qa.tla"),
        "---- MODULE Qa ----\nEXTENDS Naturals\nCONSTANT k\nVARIABLE x\n\
         Next == x < k /\\ x' = x + 1\nSpec == x = 0 /\\ [][Next]_x /\\ WF_x(Next)\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("Q.cfg"),
        "SPECIFICATION S\nPROPERTY Live\nCHECK_DEADLOCK FALSE\n",
    )
    .unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("Q.cfg"))
        .arg(dir.path().join("Q.tla"))
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28 (as its test61): 5 generated, 5 distinct, no error.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(
        text.contains("5 states generated, 5 distinct states found"),
        "{text}"
    );
}

#[test]
fn kripke____operator_symbols_replaced_in_the_configuration____are_bound_as_tlc_binds_them() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("O.tla"),
        "---- MODULE O ----\nEXTENDS Naturals, Sequences\nCONSTANT _++_, Plus(_, _)\n\
         PlusPlus(a, b) == <<a, b>>\nASSUME 2 ++ 4 = <<2, 4>>\nASSUME Plus(2, 4) = 6\n\
         ASSUME 1 \\o 2 = 3\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("O.cfg"),
        "CONSTANT\n  ++ <- PlusPlus\n  Plus <- +\n  \\o <- +\n",
    )
    .unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("O.cfg"))
        .arg(dir.path().join("O.tla"))
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28 (as its test30): every assumption holds.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(text.contains("No error has been found"), "{text}");
}

#[test]
fn kripke____evaluator_error_in_an_action_under_fairness____exits_as_tlc_does() {
    // TLC 2026.02.28: its worker adds the state to the behavior graph after
    // the error, and where the fairness's action fails there too it exits
    // with 255; otherwise its replay gives 75.
    let cases = [
        ("Up \\/ Bad", "WF_x(Bad)", true, 255),
        ("Bad \\/ Up", "WF_x(Bad)", true, 255),
        ("Up \\/ Bad", "SF_x(Bad)", true, 255),
        ("Up \\/ Bad", "WF_x(Up)", true, 75),
        ("Up \\/ Bad", "TRUE", true, 75),
        ("Up \\/ Bad", "WF_x(Bad)", false, 75),
    ];
    let dir = tempfile::tempdir().unwrap();

    let got: Vec<(Option<i32>, String)> = cases
        .iter()
        .map(|(next, fair, property, _)| {
            std::fs::write(
                dir.path().join("G.tla"),
                format!(
                    "---- MODULE G ----\nEXTENDS Integers\nVARIABLE x\nInit == x = 0\n\
                     Up == x < 3 /\\ x' = x + 1\n\
                     Bad == x = 1 /\\ x' = IF x > 5 THEN 0 ELSE x \\/ TRUE\n\
                     Next == {next}\nSpec == Init /\\ [][Next]_x /\\ {fair}\n\
                     Live == <>(x = 3)\n====\n"
                ),
            )
            .unwrap();
            let cfg = if *property {
                "SPECIFICATION Spec\nPROPERTY Live\n"
            } else {
                "SPECIFICATION Spec\n"
            };
            std::fs::write(dir.path().join("G.cfg"), cfg).unwrap();
            let out = Command::new(env!("CARGO_BIN_EXE_kripke"))
                .arg("-config")
                .arg(dir.path().join("G.cfg"))
                .arg(dir.path().join("G.tla"))
                .arg("-metadir")
                .arg(dir.path().join("states"))
                .env_remove("KRIPKE_TLC_JAR")
                .env_remove("KRIPKE_SANY_JAR")
                .env_remove("KRIPKE_TLA_LIBRARY")
                .output()
                .unwrap();
            (out.status.code(), stdout(&out))
        })
        .collect();

    for ((next, fair, _, status), (code, text)) in cases.iter().zip(&got) {
        assert_eq!(*code, Some(*status), "{next}, {fair}\n{text}");
        assert!(
            text.contains("Attempted to evaluate an expression of form P \\/ Q"),
            "{text}"
        );
    }
}

#[test]
fn kripke____recursive_operator_substituted_before_its_definition____is_bound() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("R.tla"),
        "---- MODULE R ----\nEXTENDS Naturals\nRECURSIVE g(_)\n\
         foo(n) == INSTANCE Ra WITH A <- g, b <- n\n\
         g(n) == IF n = 0 THEN 1 ELSE n * foo(n - 1)!h\n\
         ASSUME g(4) = 24\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("Ra.tla"),
        "---- MODULE Ra ----\nCONSTANT A(_), b\nh == A(b)\n====\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("R.cfg"), "").unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("R.cfg"))
        .arg(dir.path().join("R.tla"))
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28 (as its test203): the assumption holds.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(0), "{text}");
    assert!(text.contains("No error has been found"), "{text}");
}

#[test]
fn kripke____always_of_a_state_predicate_in_the_specification____is_refused_in_tlcs_words() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("A.tla"),
        "---- MODULE A ----\nEXTENDS Naturals\nVARIABLE x\n\
         Spec == x = 0 /\\ [][x' = x]_x /\\ [](x < 3)\n====\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("A.cfg"), "SPECIFICATION Spec\n").unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("A.cfg"))
        .arg(dir.path().join("A.tla"))
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28 (as its test Github525): its words, and 255.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(255), "{text}");
    assert!(
        text.contains(
            "Error: TLC cannot handle the temporal formula line 4, col 37 to line 4, col 41 \
             of module A"
        ),
        "{text}"
    );
}

#[test]
fn kripke____unbounded_choose_in_the_next_state_action____is_tlcs_evaluator_error() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("C.tla"),
        "---- MODULE C ----\nEXTENDS Integers\nVARIABLE x\nInit == x = 0\n\
         Next == x' = (CHOOSE y : y = 1)\n====\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("C.cfg"), "INIT Init\nNEXT Next\n").unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("C.cfg"))
        .arg(dir.path().join("C.tla"))
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28: a Java exception in its words, its place on the last
    // line, and 75.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(75), "{text}");
    assert!(
        text.contains(
            "The exception was a java.lang.RuntimeException\n: TLC attempted to evaluate an \
             unbounded CHOOSE.\nMake sure that the expression is of form CHOOSE x \\in S: P(x).\n\
             line 5, col 15 to line 5, col 30 of module C"
        ),
        "{text}"
    );
}

#[test]
fn kripke____temporal_definition_applied_to_a_variable____reads_it_in_each_state() {
    // TLC 2026.02.28: A(s) and A(s + 1) hold, B(s) and C(s) are violated
    // (no fairness), Double(Test2, s) and DoubleStateProp(s) hold.
    let cases = [
        ("A(s)", 0),
        ("A(s + 1)", 0),
        ("B(s)", 13),
        ("C(s)", 13),
        ("Double(Test2, s)", 0),
        ("DoubleStateProp(s)", 0),
    ];
    let dir = tempfile::tempdir().unwrap();

    let got: Vec<(Option<i32>, String)> = cases
        .iter()
        .map(|(property, _)| {
            std::fs::write(
                dir.path().join("T.tla"),
                format!(
                    "---- MODULE T ----\nEXTENDS Naturals\nVARIABLE s\nInit == s = 0\n\
                     Next == IF s < 8 THEN s' = s + 1 ELSE s' = 0\nSPEC == Init /\\ [][Next]_s\n\
                     A(a) == [](a >= 0)\nB(a) == <>(a = 3)\nC(a) == []<>(a = 0)\n\
                     Property(ns(_), a) == [](ns(a))\nDouble(ns(_), a) == Property(ns, a)\n\
                     StateProp(a) == [](a \\in 0..8)\nDoubleStateProp(a) == StateProp(a)\n\
                     Test2(e) == e \\in 0..8\nP == {property}\n====\n"
                ),
            )
            .unwrap();
            std::fs::write(
                dir.path().join("T.cfg"),
                "SPECIFICATION SPEC\nCHECK_DEADLOCK FALSE\nPROPERTY P\n",
            )
            .unwrap();
            let out = Command::new(env!("CARGO_BIN_EXE_kripke"))
                .arg("-config")
                .arg(dir.path().join("T.cfg"))
                .arg(dir.path().join("T.tla"))
                .arg("-metadir")
                .arg(dir.path().join("states"))
                .env_remove("KRIPKE_TLC_JAR")
                .env_remove("KRIPKE_SANY_JAR")
                .env_remove("KRIPKE_TLA_LIBRARY")
                .output()
                .unwrap();
            (out.status.code(), stdout(&out))
        })
        .collect();

    for ((property, status), (code, text)) in cases.iter().zip(&got) {
        assert_eq!(*code, Some(*status), "{property}\n{text}");
    }
}

#[test]
fn kripke____instance_operator_passed_as_an_operator_argument____is_applied() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("W.tla"),
        "---- MODULE W ----\nEXTENDS Naturals\nVARIABLE s\nInit == s = 0\n\
         Next == IF s < 8 THEN s' = s + 1 ELSE s' = 0\nSPEC == Init /\\ [][Next]_s\n\
         Property(ns(_), a) == [](ns(a))\nL == INSTANCE Wa\nP == Property(L!T, s)\n\
         Q == Property(L!U, s)\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("Wa.tla"),
        "---- MODULE Wa ----\nEXTENDS Naturals\nT(e) == e < 9\nU(e) == e < 8\n====\n",
    )
    .unwrap();
    let run = |property: &str| {
        std::fs::write(
            dir.path().join("W.cfg"),
            format!("SPECIFICATION SPEC\nCHECK_DEADLOCK FALSE\nPROPERTY {property}\n"),
        )
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_kripke"))
            .arg("-config")
            .arg(dir.path().join("W.cfg"))
            .arg(dir.path().join("W.tla"))
            .arg("-metadir")
            .arg(dir.path().join("states"))
            .env_remove("KRIPKE_TLC_JAR")
            .env_remove("KRIPKE_SANY_JAR")
            .env_remove("KRIPKE_TLA_LIBRARY")
            .output()
            .unwrap()
    };

    let (holds, violated) = (run("P"), run("Q"));

    // TLC 2026.02.28 (as its test Github1161): P holds, Q is violated at 8,
    // an invariant named after the definition whose body is the `[]`.
    assert_eq!(holds.status.code(), Some(0), "{}", stdout(&holds));
    let text = stdout(&violated);
    assert_eq!(violated.status.code(), Some(12), "{text}");
    assert!(
        text.contains("Error: Invariant Property is violated."),
        "{text}"
    );
}

#[test]
fn kripke____always_of_a_state_predicate_through_definitions____is_named_as_tlc_names_it() {
    // TLC 2026.02.28: the innermost definition whose body is the `[]`.
    let cases = [("B", "A"), ("C", "A"), ("D", "D"), ("E", "D")];
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("X.tla"),
        "---- MODULE X ----\nEXTENDS Naturals\nVARIABLE s\nInit == s = 0\n\
         Next == IF s < 8 THEN s' = s + 1 ELSE s' = 0\nSPEC == Init /\\ [][Next]_s\n\
         A(a) == [](a < 5)\nB == A(s)\nC == B\nD == [](s < 5)\nE == D\n====\n",
    )
    .unwrap();

    let got: Vec<String> = cases
        .iter()
        .map(|(property, _)| {
            std::fs::write(
                dir.path().join("X.cfg"),
                format!("SPECIFICATION SPEC\nPROPERTY {property}\n"),
            )
            .unwrap();
            let out = Command::new(env!("CARGO_BIN_EXE_kripke"))
                .arg("-config")
                .arg(dir.path().join("X.cfg"))
                .arg(dir.path().join("X.tla"))
                .arg("-metadir")
                .arg(dir.path().join("states"))
                .env_remove("KRIPKE_TLC_JAR")
                .env_remove("KRIPKE_SANY_JAR")
                .env_remove("KRIPKE_TLA_LIBRARY")
                .output()
                .unwrap();
            stdout(&out)
        })
        .collect();

    for ((property, shown), text) in cases.iter().zip(&got) {
        assert!(
            text.contains(&format!("Error: Invariant {shown} is violated.")),
            "{property}\n{text}"
        );
    }
}

#[test]
fn kripke____fairness_action_leaving_a_variable_of_its_subscript____fails_as_tlc_fails() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("F.tla"),
        "---- MODULE F ----\nEXTENDS Naturals\nVARIABLES x, z\nvars == <<x, z>>\n\
         Init == x = 0 /\\ z = 0\nUp == x < 2 /\\ x' = x + 1\n\
         Next == Up /\\ UNCHANGED z\nSpec == Init /\\ [][Next]_vars /\\ WF_vars(Up)\n\
         Live == <>(x = 2)\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("F.cfg"),
        "SPECIFICATION Spec\nPROPERTY Live\n",
    )
    .unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("F.cfg"))
        .arg(dir.path().join("F.tla"))
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28: its error for `Up`, which leaves `z'` without a
    // value, met where the initial state goes into the behavior graph,
    // after its successor is queued; 255.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(255), "{text}");
    assert!(
        text.contains(
            "does not specify the primed value of the variable z occurring in the state formula v."
        ),
        "{text}"
    );
    assert!(
        text.contains("2 states generated, 2 distinct states found, 1 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____enabled_of_a_primed_variable_reached_through_definitions____is_taken_as_tlc_takes_it()
{
    // TLC 2026.02.28 (its tests Github725c, d and e): each invariant holds.
    let invariants = [
        "ENABLED (I!F \\in {0, 1, 2})",
        "ENABLED ((LET y == a' IN y) = 0)",
        "ENABLED (I!G' = 0)",
    ];
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("Inner.tla"),
        "---- MODULE Inner ----\nVARIABLE x\nF == x'\nG == x\n====\n",
    )
    .unwrap();

    let got: Vec<(Option<i32>, String)> = invariants
        .iter()
        .map(|inv| {
            std::fs::write(
                dir.path().join("E.tla"),
                format!(
                    "---- MODULE E ----\nVARIABLE a\nI == INSTANCE Inner WITH x <- a\n\
                     Init == a = 0\nNext == UNCHANGED a\nInv == {inv}\n====\n"
                ),
            )
            .unwrap();
            std::fs::write(
                dir.path().join("E.cfg"),
                "INIT Init\nNEXT Next\nINVARIANT Inv\n",
            )
            .unwrap();
            let out = Command::new(env!("CARGO_BIN_EXE_kripke"))
                .arg("-config")
                .arg(dir.path().join("E.cfg"))
                .arg(dir.path().join("E.tla"))
                .arg("-metadir")
                .arg(dir.path().join("states"))
                .env_remove("KRIPKE_TLC_JAR")
                .env_remove("KRIPKE_SANY_JAR")
                .env_remove("KRIPKE_TLA_LIBRARY")
                .output()
                .unwrap();
            (out.status.code(), stdout(&out))
        })
        .collect();

    for (inv, (code, text)) in invariants.iter().zip(&got) {
        assert_eq!(*code, Some(0), "{inv}\n{text}");
    }
}

#[test]
fn kripke____function_whose_values_are_actions____is_walked_as_tlc_walks_it() {
    let dir = tempfile::tempdir().unwrap();
    let run = |next: &str| {
        std::fs::write(
            dir.path().join("A.tla"),
            format!(
                "---- MODULE A ----\nEXTENDS Naturals\nVARIABLE x\nN[n \\in {{1, 2, 3}}] == x' = n\n\
                 Init == x = 0\nNext == {next}\n====\n"
            ),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("A.cfg"),
            "INIT Init\nNEXT Next\nCHECK_DEADLOCK FALSE\n",
        )
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_kripke"))
            .arg("-config")
            .arg(dir.path().join("A.cfg"))
            .arg(dir.path().join("A.tla"))
            .arg("-metadir")
            .arg(dir.path().join("states"))
            .env_remove("KRIPKE_TLC_JAR")
            .env_remove("KRIPKE_SANY_JAR")
            .env_remove("KRIPKE_TLA_LIBRARY")
            .output()
            .unwrap()
    };

    let (walked, outside) = (run("\\E i \\in {1, 2, 3} : N[i]"), run("N[x + 1]"));

    // TLC 2026.02.28 (as its test coverage/I): 13 generated, 4 distinct;
    // and outside the domain, its words and 75.
    let text = stdout(&walked);
    assert_eq!(walked.status.code(), Some(0), "{text}");
    assert!(
        text.contains("13 states generated, 4 distinct states found"),
        "{text}"
    );
    let text = stdout(&outside);
    assert_eq!(outside.status.code(), Some(75), "{text}");
    assert!(
        text.contains(
            "In applying the function\n[n \\in {1, 2, 3} |-> <expression line 4, col 23 to line 4, \
             col 28 of module A>],\nthe first argument is:\n4which is not in its domain."
        ),
        "{text}"
    );
}

#[test]
fn kripke____subsets_kept_by_a_condition_on_each_element____are_listed_from_the_kept_elements() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("S.tla"),
        "---- MODULE S ----\nEXTENDS FiniteSets, Naturals\n\
         ASSUME Cardinality({E \\in SUBSET (SUBSET (1..6)) : \\A e \\in E : Cardinality(e) = 2}) \
         = 32768\nVARIABLE x\n\
         Init == x \\in {E \\in SUBSET (SUBSET {1, 2, 3, 4}) : \\A e \\in E : Cardinality(e) = 2}\n\
         Next == UNCHANGED x\nInv == Cardinality(x) < 4\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("S.cfg"),
        "INIT Init\nNEXT Next\nINVARIANT Inv\n",
    )
    .unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("S.cfg"))
        .arg(dir.path().join("S.tla"))
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // The assumption: 2^15 sets of pairs of 1..6, where SUBSET (SUBSET
    // (1..6)) has 2^64 elements. The initial states in TLC 2026.02.28's
    // order: the first violating the invariant is TLC's.
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains(
            "Error: Invariant Inv is violated by the initial state:\nx = {{1, 2}, {1, 3}, {1, 4}, {2, 3}}"
        ),
        "{text}"
    );
}

#[test]
fn kripke____state_violating_an_invariant_under_a_view____is_printed_as_found() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("V.tla"),
        "---- MODULE V ----\nEXTENDS Naturals\nVARIABLES x, n\nInit == x \\in {0, 2} /\\ n = 0\n\
         Next == n < 3 /\\ n' = n + 1 /\\ UNCHANGED x\nInv == n < 2\nCon == x = 2\nView == n\n====\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("V.cfg"),
        "INIT Init\nNEXT Next\nINVARIANT Inv\nCONSTRAINT Con\nVIEW View\n",
    )
    .unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("V.cfg"))
        .arg(dir.path().join("V.tla"))
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();

    // TLC 2026.02.28: the states before the violating one rebuilt by their
    // view's fingerprint (`x = 0`, the first with it), the violating one as
    // the search found it (`x = 2`, which the constraint keeps).
    let text = stdout(&got);
    assert_eq!(got.status.code(), Some(12), "{text}");
    assert!(
        text.contains(
            "State 2: <Next line 5, col 9 to line 5, col 42 of module V>\n/\\ n = 1\n/\\ x = 0\n"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "State 3: <Next line 5, col 9 to line 5, col 42 of module V>\n/\\ n = 2\n/\\ x = 2\n"
        ),
        "{text}"
    );
}

/// Runs kripke on a model of a sequence growing to two elements and a
/// boolean, whose invariant `inv` reads `s`, and returns its exit status
/// and output.
fn replayed(inv: &str) -> (Option<i32>, String) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("R.tla"),
        format!(
            "---- MODULE R ----\nEXTENDS Naturals, Sequences\nVARIABLES s, b\n\
             Init == s = <<>> /\\ b = FALSE\n\
             Next == Len(s) < 2 /\\ s' = Append(s, 0) /\\ b' \\in BOOLEAN\nInv == {inv}\n====\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("R.cfg"),
        "INIT Init\nNEXT Next\nINVARIANT Inv\n",
    )
    .unwrap();

    let got = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-config")
        .arg(dir.path().join("R.cfg"))
        .arg(dir.path().join("R.tla"))
        .arg("-metadir")
        .arg(dir.path().join("states"))
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();
    (got.status.code(), stdout(&got))
}

#[test]
fn kripke____invariant_failing_again_in_the_replay____exits_with_75() {
    let (code, text) = replayed("Len(s) < 1 \\/ (s \\/ TRUE)");

    // TLC 2026.02.28: the replay of the error adds the sibling `b = TRUE`,
    // whose invariant fails too.
    assert_eq!(code, Some(75), "{text}");
    assert!(
        text.contains("2 states generated, 3 distinct states found, 0 states left on queue."),
        "{text}"
    );
}

#[test]
fn kripke____invariant_holding_in_the_replay____queues_the_sibling() {
    let (code, text) = replayed("Len(s) < 1 \\/ b \\/ (s \\/ TRUE)");

    // TLC 2026.02.28: the replay adds and queues the sibling `b = TRUE`,
    // whose invariant holds, and the run keeps its 76.
    assert_eq!(code, Some(76), "{text}");
    assert!(
        text.contains("2 states generated, 3 distinct states found, 1 states left on queue."),
        "{text}"
    );
}
