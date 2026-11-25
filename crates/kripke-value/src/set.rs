//! Sets: their elements, size and membership, for every representation.
//!
//! A finite set's elements come out normalized (TLC's order), lazy sets
//! being enumerated on demand. Membership is decided without enumerating
//! where the set's description allows it (`f \in [S -> T]` checks `f`'s
//! domain and values; `x \in Nat` checks `x`).

use bumpalo::Bump;

use crate::error::ValueError;
use crate::order::tlc_eq;
use crate::value::{LazySet, Value, Values, normalize};

/// The most elements kripke enumerates: TLC's sets are indexed by 32-bit
/// integers.
pub const MAX_ELEMENTS: u64 = i32::MAX as u64;

/// The number of elements of a set; `None` for a value that is not a set.
///
/// # Errors
///
/// [`ValueError::Infinite`] for an infinite set and
/// [`ValueError::TooLarge`] past [`MAX_ELEMENTS`].
pub fn cardinality(set: &Value<'_>) -> Result<Option<u64>, ValueError> {
    let n = match set {
        Value::Set(elements) => elements.len() as u64,
        Value::Interval(lo, hi) => (i64::from(*hi) - i64::from(*lo) + 1).max(0).unsigned_abs(),
        Value::Lazy(lazy) => lazy_cardinality(lazy)?,
        _ => return Ok(None),
    };
    Ok(Some(n))
}

fn size_of(set: &Value<'_>) -> Result<u64, ValueError> {
    cardinality(set)?.ok_or(ValueError::Incomparable {
        left: "set",
        right: set.kind(),
    })
}

fn lazy_cardinality(lazy: &LazySet<'_>) -> Result<u64, ValueError> {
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
        LazySet::Unkept => Err(ValueError::Unkept),
        // Listed to be counted, where they can be (`enumerate`).
        LazySet::Cup(..)
        | LazySet::Cap(..)
        | LazySet::Diff(..)
        | LazySet::Union(_)
        | LazySet::Filter { .. } => {
            let arena = Bump::new();
            Ok(enumerate(lazy, &arena)?.len() as u64)
        }
    }
}

/// Whether `set` is infinite (rather than finite, or not a set).
fn infinite(set: &Value<'_>) -> bool {
    matches!(cardinality(set), Err(ValueError::Infinite(_)))
}

/// The elements of `from` that are in `other` (`keep`), or not.
fn filtered<'v>(
    from: &Value<'v>,
    other: &Value<'v>,
    keep: bool,
    out: &mut Values<'v>,
    arena: &'v Bump,
) -> Result<(), ValueError> {
    for x in elements(from, arena)? {
        if contains(other, x, arena)? == keep {
            out.push(*x);
        }
    }
    Ok(())
}

/// A set's elements, normalized: a finite set's own, or listed in
/// `arena`.
///
/// # Errors
///
/// [`ValueError::Incomparable`] for a value that is not a set,
/// [`ValueError::Infinite`] for an infinite set, and
/// [`ValueError::TooLarge`] past [`MAX_ELEMENTS`].
pub fn elements<'v>(set: &Value<'v>, arena: &'v Bump) -> Result<&'v [Value<'v>], ValueError> {
    match *set {
        Value::Set(elements) => Ok(elements),
        Value::Interval(lo, _) => {
            let n = usize::try_from(size_of(set)?).map_err(|_| ValueError::TooLarge(u64::MAX))?;
            Ok(arena.alloc_slice_fill_iter(
                (0..n).map(|i| Value::Int(lo.wrapping_add(i32::try_from(i).unwrap_or(i32::MAX)))),
            ))
        }
        Value::Lazy(lazy) => {
            let n = lazy_cardinality(lazy)?;
            if n > MAX_ELEMENTS {
                return Err(ValueError::TooLarge(n));
            }
            enumerate(lazy, arena)
        }
        other => Err(ValueError::Incomparable {
            left: "set",
            right: other.kind(),
        }),
    }
}

/// A lazy set's elements, normalized; its size has been checked.
pub(crate) fn enumerate<'v>(
    lazy: &LazySet<'v>,
    arena: &'v Bump,
) -> Result<&'v [Value<'v>], ValueError> {
    let mut out = Values::new_in(arena);
    match *lazy {
        LazySet::Unkept => return Err(ValueError::Unkept),
        // The domain's elements that satisfy the predicate, in the
        // domain's order, as TLC's `SetPredValue` lists them.
        LazySet::Filter { domain, test } => {
            for e in elements(&domain, arena)? {
                if test.holds(e, arena)? {
                    out.push(*e);
                }
            }
        }
        LazySet::Nat | LazySet::Int | LazySet::Strings | LazySet::Seq(_) => {
            return Err(ValueError::Infinite("an infinite set"));
        }
        LazySet::Subset(s) => {
            let base = elements(&s, arena)?;
            for mask in 0..(1u64 << base.len()) {
                let mut members = Values::new_in(arena);
                members.extend(
                    base.iter()
                        .enumerate()
                        .filter(|(i, _)| mask & (1 << i) != 0)
                        .map(|(_, v)| *v),
                );
                // Already in order and without duplicates.
                out.push(Value::Set(members.into_bump_slice()));
            }
        }
        LazySet::Functions { domain, range } => {
            let domain = elements(&domain, arena)?;
            let range = elements(&range, arena)?;
            for choice in product_indices(&vec![range.len(); domain.len()]) {
                let mut pairs = crate::value::Pairs::with_capacity_in(domain.len(), arena);
                pairs.extend(domain.iter().copied().zip(choice.iter().map(|&i| range[i])));
                out.push(Value::function(pairs)?);
            }
        }
        LazySet::Records(fields) => {
            let sets = fields
                .iter()
                .map(|(_, s)| elements(s, arena))
                .collect::<Result<Vec<_>, _>>()?;
            for choice in product_indices(&sets.iter().map(|s| s.len()).collect::<Vec<_>>()) {
                let mut record = crate::value::Fields::with_capacity_in(fields.len(), arena);
                record.extend(
                    fields
                        .iter()
                        .zip(&choice)
                        .zip(&sets)
                        .map(|(((name, _), &i), set)| (*name, set[i])),
                );
                out.push(Value::record(record)?);
            }
        }
        LazySet::Product(sets) => {
            let sets = sets
                .iter()
                .map(|s| elements(s, arena))
                .collect::<Result<Vec<_>, _>>()?;
            for choice in product_indices(&sets.iter().map(|s| s.len()).collect::<Vec<_>>()) {
                let mut tuple = Values::with_capacity_in(sets.len(), arena);
                tuple.extend(choice.iter().zip(&sets).map(|(&i, s)| s[i]));
                out.push(Value::tuple(tuple));
            }
        }
        LazySet::Cup(a, b) => {
            if infinite(&a) || infinite(&b) {
                return Err(ValueError::Infinite("a union with an infinite set"));
            }
            out.extend_from_slice(elements(&a, arena)?);
            out.extend_from_slice(elements(&b, arena)?);
        }
        LazySet::Cap(a, b) => match (infinite(&a), infinite(&b)) {
            (false, _) => filtered(&a, &b, true, &mut out, arena)?,
            (true, false) => filtered(&b, &a, true, &mut out, arena)?,
            (true, true) => {
                return Err(ValueError::Infinite("an intersection of infinite sets"));
            }
        },
        LazySet::Diff(a, b) => {
            if infinite(&a) {
                return Err(ValueError::Infinite("a difference from an infinite set"));
            }
            filtered(&a, &b, false, &mut out, arena)?;
        }
        LazySet::Union(sets) => {
            for s in elements(&sets, arena)? {
                if infinite(s) {
                    return Err(ValueError::Infinite("a union of an infinite set"));
                }
                out.extend_from_slice(elements(s, arena)?);
            }
        }
    }
    let n = normalize(&mut out, arena)?;
    out.truncate(n);
    Ok(out.into_bump_slice())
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
pub fn contains<'v>(
    set: &Value<'v>,
    element: &Value<'v>,
    arena: &'v Bump,
) -> Result<bool, ValueError> {
    // An untyped model value is in no set of other values (TLC's
    // comparison is false, not an error); the operations on sets decide
    // from their operands, which may hold it (`Int \cup {NULL}`).
    if let Value::Model { typ: None, .. } = element
        && !matches!(
            set,
            Value::Set(_)
                | Value::Lazy(
                    LazySet::Cup(..)
                        | LazySet::Cap(..)
                        | LazySet::Diff(..)
                        | LazySet::Union(_)
                        | LazySet::Filter { .. }
                )
        )
    {
        return Ok(false);
    }
    match set {
        Value::Set(elements) => {
            for e in elements.iter() {
                if tlc_eq(e, element, arena)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Value::Interval(lo, hi) => match element {
            Value::Int(n) => Ok(lo <= n && n <= hi),
            // An empty interval is also the domain of an empty function
            // (`DOMAIN EmptyBag`), which TLC keeps as the empty set.
            _ if lo > hi => Ok(false),
            other => Err(ValueError::Incomparable {
                left: "integer",
                right: other.kind(),
            }),
        },
        Value::Lazy(lazy) => lazy_contains(lazy, element, arena),
        other => Err(ValueError::Incomparable {
            left: "set",
            right: other.kind(),
        }),
    }
}

fn lazy_contains<'v>(
    lazy: &LazySet<'v>,
    element: &Value<'v>,
    arena: &'v Bump,
) -> Result<bool, ValueError> {
    match lazy {
        LazySet::Filter { domain, test } => {
            Ok(contains(domain, element, arena)? && test.holds(element, arena)?)
        }
        LazySet::Unkept => Err(ValueError::Unkept),
        LazySet::Nat => Ok(matches!(element, Value::Int(n) if *n >= 0)),
        LazySet::Int => Ok(matches!(element, Value::Int(_))),
        LazySet::Strings => Ok(matches!(element, Value::Str(_))),
        LazySet::Seq(s) => {
            let Value::Tuple(items) = element else {
                return Ok(false);
            };
            for item in items.iter() {
                if !contains(s, item, arena)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Subset(s) => {
            if !element.is_set() {
                return Ok(false);
            }
            for e in elements(element, arena)? {
                if !contains(s, e, arena)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Functions { domain, range } => {
            let (Some(pairs), Some(n)) = (element.pairs(), element.function_len()) else {
                return Ok(false);
            };
            let domain = elements(domain, arena)?;
            if n != domain.len() {
                return Ok(false);
            }
            for ((k, v), d) in pairs.zip(domain.iter()) {
                if !tlc_eq(&k, d, arena)? || !contains(range, &v, arena)? {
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
                if name != actual_name || !contains(set, value, arena)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Cup(a, b) => Ok(contains(a, element, arena)? || contains(b, element, arena)?),
        LazySet::Union(sets) => {
            for s in elements(sets, arena)? {
                if contains(s, element, arena)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        LazySet::Cap(a, b) => Ok(contains(a, element, arena)? && contains(b, element, arena)?),
        LazySet::Diff(a, b) => Ok(contains(a, element, arena)? && !contains(b, element, arena)?),
        LazySet::Product(sets) => {
            let Value::Tuple(components) = element else {
                return Ok(false);
            };
            if components.len() != sets.len() {
                return Ok(false);
            }
            for (set, value) in sets.iter().zip(components.iter()) {
                if !contains(set, value, arena)? {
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
