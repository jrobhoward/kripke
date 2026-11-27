//! The Json module's readers, as TLC's `tlc2.overrides.Json` gives them
//! (probed against TLC 2026.02.28 with CommunityModules): an object is a
//! record (a function of its keys where the specification never names
//! one; `{}` the empty record), an array a tuple, a string a string, `true` and `false`
//! booleans, a number an integer, its fraction cut off and wrapped to 32
//! bits as Java's `intValue` wraps it; `null` is refused.

use kripke_value::{Bump, Pairs, Symbols, Value};

/// `text` read as JSON: one value, or with `lines` one value a line,
/// blank lines skipped, as the tuple of them (`ndJsonDeserialize`).
///
/// # Errors
///
/// The JSON's own errors, and `null`, as TLC words it.
pub(crate) fn read<'v>(
    text: &str,
    lines: bool,
    symbols: &Symbols,
    arena: &'v Bump,
) -> Result<Value<'v>, String> {
    if !lines {
        return value(&parse(text)?, symbols, arena);
    }
    let mut items = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        items.push(value(&parse(line)?, symbols, arena)?);
    }
    Ok(Value::Tuple(arena.alloc_slice_copy(&items)))
}

fn parse(text: &str) -> Result<serde_json::Value, String> {
    serde_json::from_str(text).map_err(|e| format!("Cannot parse JSON: {e}"))
}

/// A number as TLC's Json gives it: an integer that fits in 64 bits wrapped
/// to 32 as Java's `long` to `int` cast; any other cut to its whole part
/// first (past 2^53 that is the double's, where TLC uses the exact
/// decimal).
#[allow(clippy::cast_possible_truncation)]
fn integer(n: &serde_json::Number) -> i32 {
    if let Some(i) = n.as_i64() {
        i as i32
    } else if let Some(u) = n.as_u64() {
        u as i32
    } else {
        let whole = n.as_f64().unwrap_or(0.0).trunc();
        whole.rem_euclid(4_294_967_296.0) as u32 as i32
    }
}

fn value<'v>(
    json: &serde_json::Value,
    symbols: &Symbols,
    arena: &'v Bump,
) -> Result<Value<'v>, String> {
    Ok(match json {
        serde_json::Value::Null => {
            return Err("Cannot convert value: unsupported JSON value null".to_owned());
        }
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => Value::Int(integer(n)),
        serde_json::Value::String(s) => Value::text(s, symbols, arena),
        serde_json::Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for v in items {
                out.push(value(v, symbols, arena)?);
            }
            Value::Tuple(arena.alloc_slice_copy(&out))
        }
        // `{}` is TLC's record of no fields, which it prints `[]`.
        serde_json::Value::Object(fields) if fields.is_empty() => Value::EMPTY_RECORD,
        serde_json::Value::Object(fields) => {
            let mut pairs = Pairs::with_capacity_in(fields.len(), arena);
            for (k, v) in fields {
                pairs.push((Value::text(k, symbols, arena), value(v, symbols, arena)?));
            }
            Value::function(pairs).map_err(|e| e.to_string())?
        }
    })
}

#[cfg(test)]
#[path = "json_tests.rs"]
mod json_tests;
