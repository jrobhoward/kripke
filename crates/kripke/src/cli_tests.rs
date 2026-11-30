#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::ffi::OsString;
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use super::{CheckArgs, Command, Mode, USAGE, Workers, parse};
use crate::error::CliError;

fn args(line: &str) -> Vec<OsString> {
    line.split_whitespace().map(OsString::from).collect()
}

fn check(line: &str) -> CheckArgs {
    match parse(args(line)) {
        Ok(Command::Check(check)) => *check,
        other => panic!("expected a check from {line:?}, got {other:?}"),
    }
}

#[test]
fn parse____spec_alone____gives_tlc_defaults() {
    let line = "Failover.tla";

    let got = check(line);

    assert_eq!(
        got,
        CheckArgs {
            spec: PathBuf::from("Failover.tla"),
            config: None,
            workers: Workers::Count(NonZeroUsize::MIN),
            check_deadlock: true,
            checkpoint_minutes: None,
            metadir: None,
            recover: None,
            mode: Mode::Exhaustive,
            depth: None,
            fp: None,
            fpmem: None,
            queuemem: None,
            seed: None,
            result: None,
            xml: None,
            tui: false,
            no_warning: false,
            reach: Vec::new(),
            dump: None,
            dump_trace: Vec::new(),
            continue_after: false,
            max_set_size: None,
            invariants: Vec::new(),
            postcondition: None,
            view: false,
            difftrace: false,
            user_file: None,
            aril: None,
        }
    );
}

#[test]
fn parse____inv_and_post_condition____keep_each_expression_and_split_the_name() {
    let line = [
        "-inv",
        "x < 2",
        "-inv",
        "x # 7",
        "-postCondition",
        "Lib!Done",
        "Spec",
    ];

    let got = match parse(line.map(OsString::from)) {
        Ok(Command::Check(check)) => *check,
        other => panic!("expected a check, got {other:?}"),
    };

    assert_eq!(got.invariants, ["x < 2", "x # 7"]);
    assert_eq!(
        got.postcondition,
        Some(("Lib".to_owned(), "Done".to_owned()))
    );
}

#[test]
fn parse____post_condition_without_a_module____is_refused_as_tlc_does() {
    let line = "-postCondition Done Spec";

    let got = parse(args(line));

    assert!(matches!(
        got,
        Err(CliError::InvalidValue {
            option: "-postCondition",
            ..
        })
    ));
}

#[test]
fn parse____reach____splits_its_goals_at_commas() {
    let got = check("-reach NoA,~NoB -reach C Spec");

    assert_eq!(got.reach, ["NoA", "~NoB", "C"]);
}

#[test]
fn parse____dr_run_exhaustive_line____reads_every_option() {
    let line = "-workers 12 -deadlock -noGenerateSpecTE -checkpoint 30 -metadir runs/Wide \
                -config Wide.cfg Spec.tla";

    let got = check(line);

    assert_eq!(got.workers, Workers::Count(NonZeroUsize::new(12).unwrap()));
    assert!(!got.check_deadlock);
    assert_eq!(got.checkpoint_minutes, Some(30));
    assert_eq!(got.metadir, Some(PathBuf::from("runs/Wide")));
    assert_eq!(got.config, Some(PathBuf::from("Wide.cfg")));
    assert_eq!(got.spec, PathBuf::from("Spec.tla"));
    assert_eq!(got.mode, Mode::Exhaustive);
}

#[test]
fn parse____fpmem____reads_a_share_in_millionths() {
    let got = check("-fpmem 0.4 Spec");

    assert_eq!(got.fpmem, Some(400_000));
}

#[test]
fn parse____queuemem____reads_megabytes_and_refuses_what_is_not_a_number() {
    let got = check("-queuemem 256 Spec");

    assert_eq!(got.queuemem, Some(256));
    assert_eq!(check("-queuemem 0 Spec").queuemem, Some(0));
    assert!(matches!(
        parse(args("-queuemem lots Spec")),
        Err(CliError::InvalidValue {
            option: "-queuemem",
            ..
        })
    ));
}

#[test]
fn parse____fpmem_outside_zero_to_one____is_refused() {
    for value in ["0", "1", "1.5", "-0.1", "half"] {
        let line = format!("-fpmem {value} Spec");

        let got = parse(line.split_whitespace().map(OsString::from));

        assert!(
            matches!(
                got,
                Err(CliError::InvalidValue {
                    option: "-fpmem",
                    ..
                })
            ),
            "{value}: {got:?}"
        );
    }
}

#[test]
fn parse____workers_auto____gives_auto() {
    let line = "-workers auto Spec";

    let got = check(line);

    assert_eq!(got.workers, Workers::Auto);
}

#[test]
fn parse____simulate_with_num____reads_trace_count() {
    let line = "-simulate num=3000000 -depth 80 -deadlock -config Fixed.cfg Links.tla";

    let got = check(line);

    assert_eq!(
        got.mode,
        Mode::Simulate {
            traces: Some(NonZeroU64::new(3_000_000).unwrap())
        }
    );
    assert_eq!(got.depth, Some(NonZeroU32::new(80).unwrap()));
    assert_eq!(got.spec, PathBuf::from("Links.tla"));
}

#[test]
fn parse____simulate_before_spec____does_not_take_spec_as_its_list() {
    let line = "-simulate Spec.tla";

    let got = check(line);

    assert_eq!(got.mode, Mode::Simulate { traces: None });
    assert_eq!(got.spec, PathBuf::from("Spec.tla"));
}

#[test]
fn parse____simulate_file_key____is_refused() {
    let line = "-simulate file=traces,num=10 Spec";

    let got = parse(args(line));

    assert!(matches!(
        got,
        Err(CliError::InvalidValue {
            option: "-simulate",
            ..
        })
    ));
}

#[test]
fn parse____unknown_option____is_refused() {
    let line = "-lnchek final Spec";

    let got = parse(args(line));

    assert_eq!(got, Err(CliError::UnknownOption("-lnchek".to_owned())));
}

#[test]
fn parse____lncheck_of_tlcs_modes____is_accepted() {
    let lines = [
        "-lncheck final Spec",
        "-lncheck seqfinal Spec",
        "-lncheck off Spec",
        "-lncheck DEFAULT Spec",
    ];

    let got: Vec<bool> = lines.iter().map(|l| parse(args(l)).is_ok()).collect();

    assert_eq!(got, [true, true, true, true]);
}

#[test]
fn parse____lncheck_of_another_mode____is_refused() {
    let line = "-lncheck sometimes Spec";

    let got = parse(args(line));

    assert!(matches!(
        got,
        Err(CliError::InvalidValue {
            option: "-lncheck",
            ..
        })
    ));
}

#[test]
fn parse____trace_printing_options____are_kept() {
    let line = "-view -difftrace -userFile out.txt -aril 5 Spec";

    let got = check(line);

    assert!(got.view && got.difftrace);
    assert_eq!(got.user_file, Some(PathBuf::from("out.txt")));
    assert_eq!(got.aril, Some(5));
}

#[test]
fn parse____options_without_effect____are_accepted() {
    let line = "-fpbits 30 -gzip -teSpecOutDir te Spec";

    let got = check(line);

    assert_eq!(got.spec, PathBuf::from("Spec"));
}

#[test]
fn parse____fpbits_past_30____is_refused_as_in_tlc() {
    let line = "-fpbits 31 Spec";

    let got = parse(args(line));

    assert!(matches!(
        got,
        Err(CliError::InvalidValue {
            option: "-fpbits",
            ..
        })
    ));
}

#[test]
fn parse____tlc_options_not_implemented____are_refused_by_name() {
    let options = [
        "-terse",
        "-dfid",
        "-generate",
        "-loadTrace",
        "-cleanup",
        "-tool",
        "-coverage",
        "-debugger",
    ];

    let got: Vec<_> = options
        .iter()
        .map(|o| parse(args(&format!("{o} Spec"))))
        .collect();

    for (option, result) in options.iter().zip(got) {
        assert!(
            matches!(result, Err(CliError::Refused { option: o, .. }) if o == *option),
            "{option}: {result:?}"
        );
    }
}

#[test]
fn parse____option_without_value____is_refused() {
    let line = "Spec -workers";

    let got = parse(args(line));

    assert_eq!(got, Err(CliError::MissingValue("-workers")));
}

#[test]
fn parse____zero_workers____is_refused() {
    let line = "-workers 0 Spec";

    let got = parse(args(line));

    assert!(matches!(
        got,
        Err(CliError::InvalidValue {
            option: "-workers",
            ..
        })
    ));
}

#[test]
fn parse____no_spec____is_refused() {
    let line = "-workers 4";

    let got = parse(args(line));

    assert_eq!(got, Err(CliError::MissingSpec));
}

#[test]
fn parse____two_specs____is_refused() {
    let line = "A.tla B.tla";

    let got = parse(args(line));

    assert_eq!(got, Err(CliError::ExtraArgument("B.tla".to_owned())));
}

#[test]
fn parse____recover_with_simulate____is_refused() {
    let line = "-recover runs/x -simulate Spec";

    let got = parse(args(line));

    assert_eq!(got, Err(CliError::Conflict("-recover", "-simulate")));
}

#[test]
fn parse____invalid_value_before_help____is_refused() {
    let line = "-workers nonsense -help";

    let got = parse(args(line));

    assert_eq!(
        got,
        Err(CliError::InvalidValue {
            option: "-workers",
            value: "nonsense".to_owned(),
            expected: "a positive number or auto",
        })
    );
}

#[test]
fn parse____help_first____gives_help() {
    let line = "-help Spec";

    let got = parse(args(line));

    assert_eq!(got, Ok(Command::Help));
}

#[test]
fn parse____kripke_options____read_result_and_xml() {
    let line = "-result out.json -xml Spec.xml Spec";

    let got = check(line);

    assert_eq!(got.result, Some(PathBuf::from("out.json")));
    assert_eq!(got.xml, Some(PathBuf::from("Spec.xml")));
}

#[cfg(feature = "tui")]
#[test]
fn parse____tui____asks_for_the_terminal_view() {
    let line = "-tui Failover.tla";

    let got = check(line);

    assert!(got.tui);
}

#[cfg(not(feature = "tui"))]
#[test]
fn parse____tui_in_a_build_without_it____is_refused_naming_the_feature() {
    let line = "-tui Failover.tla";

    let got = parse(args(line));

    assert_eq!(got, Err(CliError::NotBuilt("-tui", "tui")));
}

#[test]
fn usage____help_and_version____listed_with_the_options() {
    let environment = USAGE.find("Environment:").unwrap();

    let help = USAGE.find("  -help ").unwrap();
    let version = USAGE.find("  -version ").unwrap();

    assert!(help < environment && version < environment, "{USAGE}");
}

#[test]
fn usage____xml____replaces_either_front_end() {
    let text = USAGE.split_whitespace().collect::<Vec<_>>().join(" ");

    let got = text.contains(
        "-xml FILE read SANY's XML export from FILE, instead of kripke's own front end or SANY",
    );

    assert!(got, "{USAGE}");
}

#[test]
fn parse____continue_with_simulate____is_refused() {
    let line = "-continue -simulate Spec";

    let got = parse(args(line));

    assert_eq!(got, Err(CliError::Conflict("-continue", "-simulate")));
}

#[test]
fn parse____max_set_size____reads_a_positive_number() {
    let got = check("-maxSetSize 3000000 Spec");

    assert_eq!(got.max_set_size, NonZeroU64::new(3_000_000));
    assert!(matches!(
        parse(args("-maxSetSize 0 Spec")),
        Err(CliError::InvalidValue {
            option: "-maxSetSize",
            ..
        })
    ));
}

#[test]
fn parse____dump____reads_a_file_or_dot_with_its_choices() {
    let states = check("-dump states.txt Spec");
    let graph = check("-dump dot,colorize,actionlabels g.dot Spec");

    assert_eq!(
        states.dump,
        Some(kripke_check::DumpOptions {
            path: PathBuf::from("states.txt"),
            dot: None
        })
    );
    assert_eq!(
        graph.dump.and_then(|d| d.dot),
        Some(kripke_check::DotOptions {
            action_labels: true,
            colorize: true,
            constrained: false
        })
    );
    assert!(matches!(
        parse(args("-dump dot,unknown g Spec")),
        Err(CliError::InvalidValue {
            option: "-dump",
            ..
        })
    ));
}

#[test]
fn parse____dump_trace____takes_tla_and_refuses_json() {
    let got = check("-dumpTrace tla a.tla -dumpTrace tla b.tla Spec");

    assert_eq!(
        got.dump_trace,
        [PathBuf::from("a.tla"), PathBuf::from("b.tla")]
    );
    assert!(matches!(
        parse(args("-dumpTrace json t.json Spec")),
        Err(CliError::InvalidValue {
            option: "-dumpTrace",
            ..
        })
    ));
}
