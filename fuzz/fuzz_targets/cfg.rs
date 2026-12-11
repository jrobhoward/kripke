//! Arbitrary text as a TLC configuration: `kripke_cfg::parse` never
//! panics, and what it accepts prints back to text that parses to the
//! same configuration (positions aside).

#![no_main]

use kripke_cfg::{CfgValue, Config, ConstantEntry, Name, Pos};
use libfuzzer_sys::fuzz_target;

fn value(v: &CfgValue) -> String {
    match v {
        CfgValue::Int(i) => i.to_string(),
        CfgValue::Str(s) => format!("\"{s}\""),
        CfgValue::Bool(true) => "TRUE".to_owned(),
        CfgValue::Bool(false) => "FALSE".to_owned(),
        CfgValue::ModelValue(m) => m.clone(),
        CfgValue::Set(vs) => {
            let items: Vec<String> = vs.iter().map(value).collect();
            format!("{{{}}}", items.join(", "))
        }
    }
}

fn module(m: Option<&Name>) -> String {
    m.map(|m| format!("[{}] ", m.text)).unwrap_or_default()
}

/// The configuration as text, a section a line.
fn print(c: &Config) -> String {
    let mut out = String::new();
    let single = [
        ("INIT", &c.init),
        ("NEXT", &c.next),
        ("SPECIFICATION", &c.specification),
        ("VIEW", &c.view),
        ("SYMMETRY", &c.symmetry),
        ("ALIAS", &c.alias),
        ("_PERIODIC", &c.periodic),
        ("_RL_REWARD", &c.rl_reward),
    ];
    for (keyword, name) in single {
        if let Some(n) = name {
            out.push_str(&format!("{keyword} {}\n", n.text));
        }
    }
    if let Some(b) = c.check_deadlock {
        out.push_str(&format!(
            "CHECK_DEADLOCK {}\n",
            if b { "TRUE" } else { "FALSE" }
        ));
    }
    for entry in &c.constants {
        match entry {
            ConstantEntry::Value {
                name,
                args,
                module: m,
                value: v,
            } => {
                let args = if args.is_empty() {
                    String::new()
                } else {
                    // A space after `(`: an argument may be an operator
                    // symbol, and `(**)` would be a comment.
                    let a: Vec<String> = args.iter().map(value).collect();
                    format!("( {})", a.join(", "))
                };
                out.push_str(&format!(
                    "CONSTANT {}{args} = {}{}\n",
                    name.text,
                    module(m.as_ref()),
                    value(v)
                ));
            }
            ConstantEntry::Replace {
                name,
                module: m,
                with,
            } => {
                out.push_str(&format!(
                    "CONSTANT {} <- {}{}\n",
                    name.text,
                    module(m.as_ref()),
                    with.text
                ));
            }
        }
    }
    let lists = [
        ("INVARIANT", &c.invariants),
        ("PROPERTY", &c.properties),
        ("CONSTRAINT", &c.constraints),
        ("ACTION_CONSTRAINT", &c.action_constraints),
        ("POSTCONDITION", &c.postconditions),
        ("_POSSIBLE", &c.possible),
    ];
    for (keyword, names) in lists {
        for n in names {
            out.push_str(&format!("{keyword} {}\n", n.text));
        }
    }
    out
}

/// The configuration with every position the same.
fn unplaced(mut c: Config) -> Config {
    let zero = |n: &mut Name| n.pos = Pos { line: 0, column: 0 };
    for n in [
        &mut c.init,
        &mut c.next,
        &mut c.specification,
        &mut c.view,
        &mut c.symmetry,
        &mut c.alias,
        &mut c.periodic,
        &mut c.rl_reward,
    ]
    .into_iter()
    .flatten()
    {
        zero(n);
    }
    for list in [
        &mut c.invariants,
        &mut c.properties,
        &mut c.constraints,
        &mut c.action_constraints,
        &mut c.postconditions,
        &mut c.possible,
    ] {
        list.iter_mut().for_each(zero);
    }
    for entry in &mut c.constants {
        match entry {
            ConstantEntry::Value { name, module, .. } => {
                zero(name);
                module.iter_mut().for_each(zero);
            }
            ConstantEntry::Replace { name, module, with } => {
                zero(name);
                module.iter_mut().for_each(zero);
                zero(with);
            }
        }
    }
    c
}

fuzz_target!(|text: &str| {
    let Ok(config) = kripke_cfg::parse(text) else {
        return;
    };
    let printed = print(&config);
    match kripke_cfg::parse(&printed) {
        Ok(again) => assert_eq!(
            unplaced(again),
            unplaced(config),
            "the printed form:\n{printed}"
        ),
        Err(e) => panic!("the printed form does not parse ({e}):\n{printed}"),
    }
});
