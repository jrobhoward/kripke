//! Expressions that read a state, which assumptions cannot reach: primes,
//! `UNCHANGED`, `ENABLED`, actions in their forms, action properties and
//! constraints, and temporal formulas under fairness. Each case is a small
//! specification of two variables checked through the binary and kripke's
//! own front end, against TLC 2026.02.28's exit status, states generated,
//! distinct states and depth at one worker, taken when the case was
//! written.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::process::Command;

/// A specification: its definitions after `VARIABLES x, y` and `vars ==
/// <<x, y>>`, its configuration's entries (`INIT Init` and `NEXT Next`
/// unless they name a `SPECIFICATION`), and what TLC gave.
struct Case {
    name: &'static str,
    definitions: &'static str,
    config: &'static str,
    /// Exit status, states generated, distinct states, depth.
    tlc: (Option<i32>, u64, u64, u64),
}

const CASES: &[Case] = &[
    Case {
        name: "unchanged_one",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' = (x + 1) % 4 /\\ UNCHANGED y",
        config: "",
        tlc: (Some(0), 5, 4, 4),
    },
    Case {
        name: "unchanged_tuple",
        definitions: "Init == x = 0 /\\ y = 0\nNext == \\/ x' = (x + 1) % 3 /\\ y' = 1 - y\n        \\/ UNCHANGED vars",
        config: "",
        tlc: (Some(0), 13, 6, 6),
    },
    Case {
        name: "unchanged_definition",
        definitions: "Init == x = 0 /\\ y = 5\nD == y\nNext == x' = (x + 1) % 3 /\\ UNCHANGED D",
        config: "",
        tlc: (Some(0), 4, 3, 3),
    },
    Case {
        name: "in_set",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' \\in {(x + 1) % 5, (x + 2) % 5} /\\ y' = x",
        config: "",
        tlc: (Some(0), 23, 11, 4),
    },
    Case {
        name: "exists",
        definitions: "Init == x = 0 /\\ y = 0\nNext == \\E d \\in 1..2 : x' = (x + d) % 5 /\\ y' = d",
        config: "",
        tlc: (Some(0), 23, 11, 4),
    },
    Case {
        name: "if_then_else",
        definitions: "Init == x = 0 /\\ y = 0\nNext == IF x < 2 THEN x' = x + 1 /\\ y' = y ELSE x' = 0 /\\ y' = 1 - y",
        config: "",
        tlc: (Some(0), 7, 6, 6),
    },
    Case {
        name: "case",
        definitions: "Init == x = 0 /\\ y = 0\nNext == CASE x = 0 -> x' = 1 /\\ y' = y\n          [] x = 1 -> x' = 2 /\\ y' = (y + 1) % 3\n          [] OTHER -> x' = 0 /\\ y' = y",
        config: "",
        tlc: (Some(0), 10, 9, 9),
    },
    Case {
        name: "primed_definition",
        definitions: "Init == x = 0 /\\ y = 0\nS == x + y\nNext == x' = (x + 1) % 3 /\\ y' = (y + x) % 2 /\\ S' >= S - 2",
        config: "",
        tlc: (Some(0), 7, 6, 6),
    },
    Case {
        name: "primed_read_after_assignment",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' = (x + 1) % 4 /\\ y' = x' * 2",
        config: "",
        tlc: (Some(0), 5, 4, 4),
    },
    Case {
        name: "except",
        definitions: "Init == x = [i \\in 1..2 |-> 0] /\\ y = 0\nNext == \\E i \\in 1..2 : x' = [x EXCEPT ![i] = (@ + 1) % 3] /\\ y' = i",
        config: "",
        tlc: (Some(0), 39, 19, 6),
    },
    Case {
        name: "enabled_invariant",
        definitions: "Init == x = 0 /\\ y = 0\nInc == x < 3 /\\ x' = x + 1 /\\ UNCHANGED y\nNext == Inc \\/ (x = 3 /\\ x' = 0 /\\ y' = 1 - y)\nInv == (x < 3) = ENABLED Inc",
        config: "INVARIANT Inv",
        tlc: (Some(0), 9, 8, 8),
    },
    Case {
        name: "action_property",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' = (x + 1) % 4 /\\ UNCHANGED y\nUp == [][x' = x + 1 \\/ x' = 0]_x",
        config: "PROPERTY Up",
        tlc: (Some(0), 5, 4, 4),
    },
    Case {
        name: "action_property_violated",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' = (x + 1) % 4 /\\ UNCHANGED y\nUp == [][x' = x + 1]_x",
        config: "PROPERTY Up",
        tlc: (Some(13), 5, 4, 4),
    },
    Case {
        name: "action_constraint",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' \\in 0..4 /\\ y' = y\nSmallSteps == x' - x \\in {0, 1}",
        config: "ACTION_CONSTRAINT SmallSteps",
        tlc: (Some(0), 26, 5, 5),
    },
    Case {
        name: "level_constraint",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' = x + 1 /\\ y' = y\nShallow == TLCGet(\"level\") < 5",
        config: "CONSTRAINT Shallow",
        tlc: (Some(0), 5, 4, 4),
    },
    Case {
        name: "prime_before_assignment",
        definitions: "Init == x = 0 /\\ y = 0\nNext == y' = x' + 1 /\\ x' = (x + 1) % 3",
        config: "",
        tlc: (Some(75), 1, 1, 1),
    },
    Case {
        name: "unassigned_variable",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' = (x + 1) % 3",
        config: "",
        tlc: (Some(75), 2, 1, 1),
    },
    Case {
        name: "leads_to_under_fairness",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' = (x + 1) % 3 /\\ UNCHANGED y\nSpec == Init /\\ [][Next]_vars /\\ WF_vars(Next)\nProp == (x = 0) ~> (x = 2)",
        config: "SPECIFICATION Spec\nPROPERTY Prop",
        tlc: (Some(0), 4, 3, 3),
    },
    Case {
        name: "eventually_without_fairness",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' = (x + 1) % 3 /\\ UNCHANGED y\nSpec == Init /\\ [][Next]_vars\nProp == <>(x = 2)",
        config: "SPECIFICATION Spec\nPROPERTY Prop",
        tlc: (Some(13), 4, 3, 3),
    },
    Case {
        name: "always_eventually",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' = (x + 1) % 3 /\\ UNCHANGED y\nSpec == Init /\\ [][Next]_vars /\\ WF_vars(Next)\nProp == []<>(x = 0)",
        config: "SPECIFICATION Spec\nPROPERTY Prop",
        tlc: (Some(0), 4, 3, 3),
    },
    Case {
        name: "eventually_always_violated",
        definitions: "Init == x = 0 /\\ y = 0\nNext == x' = (x + 1) % 3 /\\ UNCHANGED y\nSpec == Init /\\ [][Next]_vars /\\ WF_vars(Next)\nProp == <>[](x = 0)",
        config: "SPECIFICATION Spec\nPROPERTY Prop",
        tlc: (Some(13), 4, 3, 3),
    },
    Case {
        name: "strong_fairness",
        definitions: "Init == x = 0 /\\ y = 0\nA == x' = 1 - x /\\ UNCHANGED y\nB == x = 1 /\\ y' = 1 - y /\\ UNCHANGED x\nSpec == Init /\\ [][A \\/ B]_vars /\\ WF_vars(A) /\\ SF_vars(B)\nProp == []<>(y = 1)",
        config: "SPECIFICATION Spec\nPROPERTY Prop",
        tlc: (Some(0), 7, 4, 4),
    },
    Case {
        name: "weak_fairness_not_enough",
        definitions: "Init == x = 0 /\\ y = 0\nA == x' = 1 - x /\\ UNCHANGED y\nB == x = 1 /\\ y' = 1 - y /\\ UNCHANGED x\nSpec == Init /\\ [][A \\/ B]_vars /\\ WF_vars(A) /\\ WF_vars(B)\nProp == []<>(y = 1)",
        config: "SPECIFICATION Spec\nPROPERTY Prop",
        tlc: (Some(13), 7, 4, 4),
    },
    Case {
        name: "enabled_in_property",
        definitions: "Init == x = 0 /\\ y = 0\nInc == x < 2 /\\ x' = x + 1 /\\ UNCHANGED y\nSpec == Init /\\ [][Inc]_vars /\\ WF_vars(Inc)\nProp == <>[](~ENABLED Inc)",
        config: "SPECIFICATION Spec\nPROPERTY Prop",
        tlc: (Some(11), 3, 3, 3),
    },
    // Quantifiers whose bodies make several megabytes: in an action's loop
    // over a variable's next values, and in a large `SUBSET`'s, where
    // definitions keep their values.
    Case {
        name: "wide_quantifier_in_a_loop",
        definitions: "Init == x = 0 /\\ y = 0\nUp == {v \\in 0..3 : v >= x}\nNext == /\\ x' \\in 0..3\n        /\\ (\\A i \\in 1..1500 : LET f == [j \\in 1..100 |-> i * j + x'] IN f[1] = i + x' /\\ (i > 1400 => x' \\in Up)) = TRUE\n        /\\ y' = y",
        config: "",
        tlc: (Some(0), 11, 4, 2),
    },
    Case {
        name: "wide_quantifier_in_a_subset",
        definitions: "Init == x = 0 /\\ y = 0\nUp == {v \\in 0..3 : v >= x}\nNext == x' = (x + 1) % 4 /\\ y' = y\nInv == \\E S \\in SUBSET (1..7) : S = {2} /\\ \\A i \\in 1..1500 : LET f == [j \\in 1..100 |-> i * j] IN f[1] = i /\\ (i > 1400 => x \\in Up)",
        config: "INVARIANT Inv",
        tlc: (Some(0), 5, 4, 4),
    },
];

/// What a run gave: exit status, states generated, distinct states, depth.
fn run(case: &Case) -> ((Option<i32>, u64, u64, u64), String) {
    let dir = tempfile::tempdir().unwrap();
    let spec = dir.path().join("S.tla");
    let cfg = dir.path().join("S.cfg");
    std::fs::write(
        &spec,
        format!(
            "---- MODULE S ----\nEXTENDS Naturals, TLC\nVARIABLES x, y\nvars == <<x, y>>\n{}\n====\n",
            case.definitions
        ),
    )
    .unwrap();
    let config = if case.config.contains("SPECIFICATION") {
        case.config.to_owned()
    } else {
        format!("INIT Init\nNEXT Next\n{}", case.config)
    };
    std::fs::write(&cfg, config).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_kripke"))
        .arg("-workers")
        .arg("1")
        .arg("-metadir")
        .arg(dir.path().join("meta"))
        .arg("-config")
        .arg(&cfg)
        .arg(&spec)
        .env_remove("KRIPKE_SANY_JAR")
        .env_remove("KRIPKE_TLC_JAR")
        .env_remove("KRIPKE_TLA_LIBRARY")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let counts = text
        .lines()
        .find_map(|l| {
            let (generated, rest) = l.split_once(" states generated, ")?;
            let (distinct, _) = rest.split_once(" distinct states found")?;
            Some((generated.parse().ok()?, distinct.parse().ok()?))
        })
        .unwrap_or((0, 0));
    let depth = text
        .lines()
        .find_map(|l| {
            l.strip_prefix("The depth of the complete state graph search is ")?
                .strip_suffix('.')?
                .parse()
                .ok()
        })
        .unwrap_or(0);
    ((out.status.code(), counts.0, counts.1, depth), text)
}

#[test]
fn specifications____reading_states____give_tlcs_status_counts_and_depth() {
    let cases = CASES;

    let got: Vec<_> = cases.iter().map(|c| (c, run(c))).collect();

    let differ: Vec<String> = got
        .iter()
        .filter(|(c, (found, _))| *found != c.tlc)
        .map(|(c, (found, text))| format!("{}: TLC {:?}, kripke {found:?}\n{text}", c.name, c.tlc))
        .collect();
    assert!(cases.len() >= 24);
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
