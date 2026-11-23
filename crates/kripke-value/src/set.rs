//! Sets: their elements, size and membership, for every representation.
//!
//! A finite set's elements come out normalized (TLC's order), lazy sets
//! being enumerated on demand. Membership is decided without enumerating
//! where the set's description allows it (`f \in [S -> T]` checks `f`'s
//! domain and values; `x \in Nat` checks `x`).

use std::borrow::Cow;
use std::sync::Arc;

use crate::error::ValueError;
use crate::order::tlc_eq;
use crate::value::{LazySet, Value, normalize};

/// The most elements kripke enumerates: TLC's sets are indexed by 32-bit
/// integers.
pub const MAX_ELEMENTS: u64 = i32::MAX as u64;

/// The number of elements of a set; `None` for a value that is not a set.
///
/// # Errors
///
/// [`ValueError::Infinite`] for an infinite set and
/// [`ValueError::TooLarge`] past [`MAX_ELEMENTS`].
pub fn cardinality(set: &Value) -> Result<Option<u64>, ValueError> {
    let n = match set {
        Value::Set(elements) => elements.len() as u64,
        Value::Interval(lo, hi) => (i64::from(*hi) - i64::from(*lo) + 1).max(0).unsigned_abs(),
        Value::Lazy(lazy) => lazy_cardinality(lazy)?,
        _ => return Ok(None),
    };
    Ok(Some(n))
}

fn size_of(set: &Value) -> Result<u64, ValueError> {
    cardinality(set)?.ok_or(ValueError::Incomparable {
        left: "set",
        right: set.kind(),
    })
}

fn lazy_cardinality(lazy: &LazySet) -> Result<u64, ValueError> {
    let too_large = |n: Option<u64>| {
        n.filter(|&n| n <= MAX_ELEMENTS)
            .ok_or(ValueError::TooLarge(u64::MAX))
    };
    match lazy {
        LazySet::Nat => Err(ValueError::Infinite("Nat")),
        LazySet::Int => Err(ValueError::Infinite("Int")),
        LazySet::Strings => Err(ValueError::Infinite("STRING")),
        LazySet::Seq(_) => Err(ValueError::Infinite("Seq(S)")),
        LazySet::Subset(s) => {
            let n = u32::try_from(size_of(s)?).map_err(|_| ValueError::TooLarge(u64::MAX))?;
            too_large(2u64.checked_pow(n))
        }
        LazySet::Functions { domain, range } => {
            let d = u32::try_from(size_of(domain)?).map_err(|_| ValueError::TooLarge(u64::MAX))?;
            too_large(size_of(range)?.checked_pow(d))
        }
        LazySet::Records(fields) => fields
            .iter()
            .try_fold(1u64, |acc, (_, s)| too_large(acc.checked_mul(size_of(s)?))),
        LazySet::Product(sets) => sets
            .iter()
            .try_fold(1u64, |acc, s| too_large(acc.checked_mul(size_of(s)?))),
    }
}

/// A set's elements, normalized.
///
/// # Errors
///
/// [`ValueError::Incomparable`] for a value that is not a set,
/// [`ValueError::Infinite`] for an infinite set, and
/// [`ValueError::TooLarge`] past [`MAX_ELEMENTS`].
pub fn elements(set: &Value) -> Result<Cow<'_, [Value]>, ValueError> {
    match set {
        Value::Set(elements) => Ok(Cow::Borrowed(elements)),
        Value::Interval(lo, hi) => {
            size_of(set)?;
            Ok(Cow::Owned((*lo..=*hi).map(Value::Int).collect()))
        }
        Value::Lazy(lazy) => {
            let n = lazy_cardinality(lazy)?;
            if n > MAX_ELEMENTS {
                return Err(ValueError::TooLarge(n));
            }
            Ok(Cow::Owned(enumerate(lazy)?))
        }
        other => Err(ValueError::Incomparable {
            left: "set",
            right: other.kind(),
        }),
    }
}

/// A lazy set's elements, normalized; its size has been checked.
fn enumerate(lazy: &LazySet) -> Result<Vec<Value>, ValueError> {
    match lazy {
        LazySet::Nat | LazySet::Int | LazySet::Strings | LazySet::Seq(_) => {
            Err(ValueError::Infinite("an infinite set"))
        }
        LazySet::Subset(s) => {
            let base = elements(s)?;
            let mut subsets = Vec::new();
            for mask in 0..(1u64 << base.len()) {
                let members = base
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| mask & (1 << i) != 0)
                    .map(|(_, v)| v.clone())
                    .collect::<Vec<_>>();
                // Already in order and without duplicates.
                subsets.push(Value::Set(Arc::from(members)));
            }
            normalize(subsets)
        }
        LazySet::Functions { domain, range } => {
            let domain = elements(domain)?;
            let range = elements(range)?;
            let mut functions = Vec::new();
            for choice in product_indices(&vec![range.len(); domain.len()]) {
                let pairs = domain
                    .iter()
                    .cloned()
                    .zip(choice.iter().map(|&i| range[i].clone()))
                    .collect();
                functions.push(Value::function(pairs)?);
            }
            normalize(functions)
        }
        LazySet::Records(fields) => {
            let sets = fields
                .iter()
                .map(|(_, s)| elements(s).map(Cow::into_owned))
                .collect::<Result<Vec<_>, _>>()?;
            let mut records = Vec::new();
            for choice in product_indices(&sets.iter().map(Vec::len).collect::<Vec<_>>()) {
                let fields = fields
                    .iter()
                    .zip(&choice)
                    .zip(&sets)
                    .map(|(((name, _), &i), set)| (*name, set[i].clone()))
                    .collect();
                records.push(Value::record(fields)?);
            }
            normalize(records)
        }
        LazySet::Product(sets) => {
            let sets = sets
                .iter()
                .map(|s| elements(s).map(Cow::into_owned))
                .collect::<Result<Vec<_>, _>>()?;
            let mut tuples = Vec::new();
            for choice in product_indices(&sets.iter().map(Vec::len).collect::<Vec<_>>()) {
                tuples.push(Value::tuple(
                    choice
                        .iter()
                        .zip(&sets)
                        .map(|(&i, s)| s[i].clone())
                        .collect(),
                ));
            }
            normalize(tuples)
        }
    }
}

/// Every choice of one index below each of `sizes`, in odometer order.
fn product_indices(sizes: &[usize]) -> Vec<Vec<usize>> {
    if sizes.contains(&0) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut current = vec![0; sizes.len()];
    loop {
        out.push(current.clone());
        let mut position = sizes.len();
        loop {
            if position == 0 {
                return out;
            }
            position -= 1;
            current[position] += 1;
            if current[position] < sizes[position] {
                break;
            }
            current[position] = 0;
        }
    }
}

/// Whether `element` is in `set`.
///
/// # Errors
///
/// [`ValueError::Incomparable`] when `set` is not a set or `element`
/// cannot be compared with its elements (an untyped model value is simply
/// not a member), and the errors of enumerating a set that must be
/// enumerated.
pub fn contains(set: &Value, element: &Value) -> Result<bool, ValueError> {
    if let Value::Model { typ: None, .. } = element
        && !matches!(set, Value::Set(_))
    {
        return Ok(false);
    }
    match set {
        Value::Set(elements) => {
            for e in elements.iter() {
                if tlc_eq(e, element)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Value::Interval(lo, hi) => match element {
            Value::Int(n) => Ok(lo <= n && n <= hi),
            other => Err(ValueError::Incomparable {
                left: "integer",
                right: other.kind(),
            }),
        },
        Value::Lazy(lazy) => lazy_contains(lazy, element),
        other => Err(ValueError::Incomparable {
            left: "set",
            right: other.kind(),
        }),
    }
}

fn lazy_contains(lazy: &LazySet, element: &Value) -> Result<bool, ValueError> {
    match lazy {
        LazySet::Nat => Ok(matches!(element, Value::Int(n) if *n >= 0)),
        LazySet::Int => Ok(matches!(element, Value::Int(_))),
        LazySet::Strings => Ok(matches!(element, Value::Str(_))),
        LazySet::Seq(s) => {
            let Value::Tuple(items) = element else {
                return Ok(false);
            };
            for item in items.iter() {
                if !contains(s, item)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Subset(s) => {
            if !element.is_set() {
                return Ok(false);
            }
            for e in elements(element)?.iter() {
                if !contains(s, e)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Functions { domain, range } => {
            let (Some(pairs), Some(n)) = (element.pairs(), element.function_len()) else {
                return Ok(false);
            };
            let domain = elements(domain)?;
            if n != domain.len() {
                return Ok(false);
            }
            for ((k, v), d) in pairs.zip(domain.iter()) {
                if !tlc_eq(&k, d)? || !contains(range, v)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Records(fields) => {
            let Value::Record(actual) = element else {
                return Ok(false);
            };
            if actual.len() != fields.len() {
                return Ok(false);
            }
            for ((name, set), (actual_name, value)) in fields.iter().zip(actual.iter()) {
                if name != actual_name || !contains(set, value)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Product(sets) => {
            let Value::Tuple(components) = element else {
                return Ok(false);
            };
            if components.len() != sets.len() {
                return Ok(false);
            }
            for (set, value) in sets.iter().zip(components.iter()) {
                if !contains(set, value)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
    }
}

#[cfg(test)]
#[path = "set_tests.rs"]
mod set_tests;
