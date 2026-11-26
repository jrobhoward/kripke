//! A breadth-first search over `kripke-eval`, for tests: TLC's counts
//! (initial states, distinct states, states generated, depth) and the
//! first violation, to compare with TLC's results. `kripke-check` is the
//! real search; this one is small on purpose.

// Each test crate that includes this module uses only part of it.
#![allow(dead_code)]

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use kripke_cfg::Config;
use kripke_eval::{EvalError, Model};
use kripke_ir::{Arg, BuiltIn, Expr, OpRef};
use kripke_value::{Bump, Value, encode};

/// What a search found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explored {
    pub initial: usize,
    pub distinct: usize,
    pub generated: usize,
    pub depth: usize,
    /// The first invariant or property violated, or "deadlock".
    pub violation: Option<String>,
}

/// The repository's root.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A test model: its SANY fixture and its configuration in `tests/specs`.
pub fn fixture(name: &str) -> (Model, Config) {
    let xml = std::fs::read_to_string(
        repo().join(format!("crates/kripke-sany/tests/fixtures/{name}.xml")),
    )
    .unwrap();
    let config = kripke_cfg::read(&repo().join(format!("tests/specs/{name}.cfg"))).unwrap();
    let spec = kripke_sany::from_xml(&xml).unwrap();
    (Model::new(spec, &config).unwrap(), config)
}

fn body<'a>(model: &'a Model, name: &str) -> &'a Expr {
    &model.spec().def(model.def(name).unwrap()).body
}

/// The `A` of a property `[][A]_v`, as `[A]_v`.
fn step_property(e: &Expr) -> Option<&Expr> {
    match e.as_apply()? {
        (OpRef::BuiltIn(BuiltIn::Always), [Arg::Expr(inner)], _) => match inner.as_apply()? {
            (OpRef::BuiltIn(BuiltIn::SquareAct), _, _) => Some(inner),
            _ => None,
        },
        _ => None,
    }
}

fn key<'v>(model: &Model, state: &[Value<'v>], arena: &'v Bump) -> Vec<u8> {
    let mut out = Vec::new();
    for v in state {
        encode(v, model.symbols(), arena, &mut out).unwrap();
    }
    out
}

/// A state, in the exploration's arena.
type State<'v> = &'v [Value<'v>];

/// Explores the model breadth first, as TLC with one worker.
pub fn explore(
    model: &Model,
    config: &Config,
    check_deadlock: bool,
) -> Result<Explored, EvalError> {
    // One arena for the whole exploration: the models tested are small.
    let arena = &Bump::new();
    let behavior = model.behavior(config)?;
    let next = behavior.next.expect("a next-state action");
    let invariants: Vec<(&str, &Expr)> = config
        .invariants
        .iter()
        .map(|n| (n.text.as_str(), body(model, &n.text)))
        .collect();
    let constraints: Vec<&Expr> = config
        .constraints
        .iter()
        .map(|n| body(model, &n.text))
        .collect();
    // Only `[][A]_v` properties: liveness is `kripke-check`'s.
    let properties: Vec<(&str, &Expr)> = config
        .properties
        .iter()
        .filter_map(|n| step_property(body(model, &n.text)).map(|p| (n.text.as_str(), p)))
        .collect();

    let mut seen = HashSet::new();
    let mut queue: VecDeque<(State<'_>, usize)> = VecDeque::new();
    let mut out = Explored {
        initial: 0,
        distinct: 0,
        generated: 0,
        depth: 0,
        violation: None,
    };

    // TLC's order for each new state (ModelChecker.doNext): the
    // constraints decide whether it is in the model; one in the model and
    // not seen before is counted; one not seen before, or outside the
    // model, has its invariants checked; and only one in the model is
    // explored further.
    // `None` stops the exploration; `Some(queued)` says whether the state
    // goes on the queue.
    let mut admit =
        |state: State<'_>, level: usize, out: &mut Explored| -> Result<Option<bool>, EvalError> {
            let mut in_model = true;
            for c in &constraints {
                if !model.holds(c, state, arena)? {
                    in_model = false;
                    break;
                }
            }
            let unseen = !in_model || seen.insert(key(model, state, arena));
            if in_model && unseen {
                out.distinct += 1;
                out.depth = out.depth.max(level);
            }
            if unseen {
                for (name, inv) in &invariants {
                    if !model.holds(inv, state, arena)? {
                        out.violation = Some((*name).to_owned());
                        return Ok(None);
                    }
                }
            }
            Ok(Some(in_model && unseen))
        };

    let mut initial = Vec::new();
    model.init_states(&behavior.init, arena, &mut |s| {
        initial.push(s);
        Ok(())
    })?;
    for s in initial {
        out.generated += 1;
        out.initial += 1;
        match admit(s, 1, &mut out)? {
            None => return Ok(out),
            Some(true) => queue.push_back((s, 1)),
            Some(false) => {}
        }
    }
    while let Some((state, level)) = queue.pop_front() {
        let mut successors = Vec::new();
        model.next_states(next, state, arena, &mut |t| {
            successors.push(t);
            Ok(())
        })?;
        if successors.is_empty() && check_deadlock {
            out.violation = Some("deadlock".to_owned());
            return Ok(out);
        }
        for t in successors {
            out.generated += 1;
            match admit(t, level + 1, &mut out)? {
                None => return Ok(out),
                Some(true) => queue.push_back((t, level + 1)),
                Some(false) => {}
            }
            // Action properties hold of every step, to a new state or not.
            for (name, p) in &properties {
                if !model.holds_on_step(p, state, t, arena)? {
                    out.violation = Some((*name).to_owned());
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}
