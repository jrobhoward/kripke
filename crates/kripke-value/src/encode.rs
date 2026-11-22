//! The canonical encoding of a value: the bytes a fingerprint hashes.
//!
//! Equal values encode to the same bytes and different values to
//! different bytes: every value is a tag followed by its content, and
//! every variable-length part carries its length. Strings and model values
//! are encoded by their text, not their symbol, so an encoding does not
//! depend on intern order. Sets are encoded element by element in
//! normalized order, whatever their representation (`1..3` and `{1, 2, 3}`
//! encode alike); functions as their `(argument, value)` pairs, whatever
//! their representation (`<<a>>` and `[x \in {1} |-> a]` encode alike).
//! The infinite sets are encoded by name.

use crate::error::ValueError;
use crate::set::elements;
use crate::symbol::Symbols;
use crate::value::{LazySet, Value};

const BOOL: u8 = 1;
const INT: u8 = 2;
const STR: u8 = 3;
const MODEL: u8 = 4;
const SET: u8 = 5;
const FUNCTION: u8 = 6;
const INFINITE: u8 = 7;

fn length(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(&(n as u64).to_le_bytes());
}

fn text(out: &mut Vec<u8>, tag: u8, text: &str) {
    out.push(tag);
    length(out, text.len());
    out.extend_from_slice(text.as_bytes());
}

/// Appends the canonical encoding of `value` to `out`.
///
/// # Errors
///
/// [`ValueError::TooLarge`] for a lazy set too large to enumerate.
pub fn encode(value: &Value, symbols: &Symbols, out: &mut Vec<u8>) -> Result<(), ValueError> {
    match value {
        Value::Bool(b) => out.extend_from_slice(&[BOOL, u8::from(*b)]),
        Value::Int(n) => {
            out.push(INT);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::Str(s) => text(out, STR, symbols.text(*s)),
        Value::Model { name, .. } => text(out, MODEL, symbols.text(*name)),
        Value::Lazy(lazy) if matches!(**lazy, LazySet::Seq(_)) => {
            out.extend_from_slice(&[INFINITE, 3]);
            if let LazySet::Seq(base) = &**lazy {
                encode(base, symbols, out)?;
            }
        }
        Value::Lazy(lazy) if matches!(**lazy, LazySet::Nat | LazySet::Int | LazySet::Strings) => {
            let name = match **lazy {
                LazySet::Nat => 0,
                LazySet::Int => 1,
                _ => 2,
            };
            out.extend_from_slice(&[INFINITE, name]);
        }
        set if set.is_set() => {
            let elements = elements(set)?;
            out.push(SET);
            length(out, elements.len());
            for e in elements.iter() {
                encode(e, symbols, out)?;
            }
        }
        function => {
            let pairs = function.function_pairs().unwrap_or_default();
            out.push(FUNCTION);
            length(out, pairs.len());
            for (k, v) in &pairs {
                encode(k, symbols, out)?;
                encode(v, symbols, out)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "encode_tests.rs"]
mod encode_tests;
