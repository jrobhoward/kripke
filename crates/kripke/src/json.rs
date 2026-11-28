//! Counterexamples in the JSON result (`-result FILE`).
//!
//! A trace is a list of steps, each with TLC's label of its action, the
//! label's parts (the action's name, its module and location) and the
//! state's variables in TLC's order, each as TLC prints it (`tla`) and as
//! JSON (`json`), so that a caller need not parse TLA+ values.
//!
//! A value's JSON form: `TRUE` and `FALSE` are booleans, integers are
//! numbers, strings are strings, a tuple or sequence is an array, and a
//! record is an object. What JSON has no form for is an object of one
//! key that starts with `#`, which no record field does: `{"#set": [...]}`
//! for a set, its elements in TLC's order; `{"#function": [[k, v], ...]}`
//! for a function that is neither a tuple nor a record;
//! `{"#model": "a"}` for a model value; and `{"#tla": "..."}`, the value
//! as TLC prints it, for a set kept as a description (`SUBSET S`, `Nat`)
//! or an interval too long to list.

use kripke_check::{LassoEnd, Step};
use kripke_eval::Model;
use kripke_value::Value;
use serde::Serialize;
use serde_json::{Map, Value as Json, json};

/// The longest interval listed element by element.
const INTERVAL_LISTED: i64 = 1 << 16;

/// One state of a trace.
#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct StepJson {
    /// Its place in the trace, from 1, as TLC numbers states.
    number: usize,
    /// TLC's label: `<Initial predicate>`, or
    /// `<Next line 13, col 9 to line 13, col 39 of module M>`.
    label: String,
    /// The label's action: a definition with its arguments, or
    /// `Initial predicate`.
    action: String,
    /// The module the action is located in.
    module: Option<String>,
    /// Where the action is.
    location: Option<Location>,
    /// The state as the configuration's `ALIAS` shows it.
    alias: Option<String>,
    /// The variables, in TLC's order.
    variables: Vec<Variable>,
}

/// A span of a module's text, lines and columns from 1, the end
/// included, as TLC gives them.
#[derive(Debug, Serialize, PartialEq, Eq, Clone, Copy)]
pub(crate) struct Location {
    line: u32,
    column: u32,
    end_line: u32,
    end_column: u32,
}

/// A variable's value in a state.
#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct Variable {
    name: String,
    /// As TLC prints it.
    tla: String,
    /// As JSON (the module's documentation has the forms).
    json: Json,
}

/// The parts of one of TLC's labels: the action, and its module and
/// location when the label has them.
pub(crate) fn label_parts(label: &str) -> (String, Option<String>, Option<Location>) {
    let inner = label
        .strip_prefix('<')
        .and_then(|l| l.strip_suffix('>'))
        .unwrap_or(label);
    let located = || {
        // From the end: an action's arguments may hold any text.
        let (rest, module) = inner.rsplit_once(" of module ")?;
        let (rest, end_column) = rest.rsplit_once(", col ")?;
        let (rest, end_line) = rest.rsplit_once(" to line ")?;
        let (rest, column) = rest.rsplit_once(", col ")?;
        let (action, line) = rest.rsplit_once(" line ")?;
        let location = Location {
            line: line.parse().ok()?,
            column: column.parse().ok()?,
            end_line: end_line.parse().ok()?,
            end_column: end_column.parse().ok()?,
        };
        Some((action.to_owned(), module.to_owned(), location))
    };
    match located() {
        Some((action, module, location)) => (action, Some(module), Some(location)),
        None => (inner.to_owned(), None, None),
    }
}

/// A value as JSON.
pub(crate) fn value_json(model: &Model, value: &Value<'_>) -> Json {
    let symbols = model.symbols();
    let list = |items: &[Value<'_>]| -> Json {
        Json::Array(items.iter().map(|v| value_json(model, v)).collect())
    };
    let as_tla = || json!({ "#tla": value.show(symbols).to_string() });
    match value {
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(i) => Json::from(*i),
        Value::Str(s) => Json::String(symbols.text(*s).to_owned()),
        Value::Text(t) => Json::String((*t).to_owned()),
        Value::Model { name, .. } => json!({ "#model": symbols.text(*name) }),
        Value::Tuple(items) => list(items),
        Value::Record(fields) => {
            let mut object = Map::new();
            for (field, v) in *fields {
                object.insert(symbols.text(*field).to_owned(), value_json(model, v));
            }
            Json::Object(object)
        }
        Value::Set(items) => json!({ "#set": list(items) }),
        Value::Interval(lo, hi) => {
            if i64::from(*hi) - i64::from(*lo) >= INTERVAL_LISTED {
                as_tla()
            } else {
                json!({ "#set": (*lo..=*hi).map(Json::from).collect::<Vec<_>>() })
            }
        }
        Value::Fcn(f) => {
            let pairs: Vec<Json> = f
                .domain
                .iter()
                .zip(f.values)
                .map(|(k, v)| Json::Array(vec![value_json(model, k), value_json(model, v)]))
                .collect();
            json!({ "#function": pairs })
        }
        Value::Lazy(_) | Value::Lambda(_) => as_tla(),
    }
}

/// A trace's steps.
pub(crate) fn trace_json(model: &Model, trace: &[Step]) -> Vec<StepJson> {
    trace
        .iter()
        .enumerate()
        .map(|(i, step)| {
            let (action, module, location) = label_parts(&step.label);
            StepJson {
                number: i + 1,
                label: step.label.clone(),
                action,
                module,
                location,
                alias: step.alias.clone(),
                variables: model
                    .variables()
                    .iter()
                    .zip(step.state)
                    .map(|(&v, value)| Variable {
                        name: model.spec().decl(v).name.clone(),
                        tla: model.show_value(value),
                        json: value_json(model, value),
                    })
                    .collect(),
            }
        })
        .collect()
}

/// How a liveness counterexample's cycle closes.
#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct LassoJson {
    /// The last state stutters for ever.
    stuttering: bool,
    /// The state the last one steps back to, by its number in the trace.
    back_to: Option<usize>,
    /// TLC's label of that step.
    label: Option<String>,
    /// The label's action.
    action: Option<String>,
}

/// A lasso's end.
pub(crate) fn lasso_json(end: &LassoEnd) -> LassoJson {
    match end {
        LassoEnd::Stuttering => LassoJson {
            stuttering: true,
            back_to: None,
            label: None,
            action: None,
        },
        LassoEnd::Back { to, label } => LassoJson {
            stuttering: false,
            back_to: Some(*to),
            label: Some(label.clone()),
            action: Some(label_parts(label).0),
        },
    }
}

#[cfg(test)]
#[path = "json_tests.rs"]
mod json_tests;
