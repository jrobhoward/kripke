//! TLC's order and equality of values.
//!
//! Follows the `compareTo` and `equals` methods of TLC's
//! `tlc2.value.impl` classes (MIT): booleans `FALSE < TRUE`; integers
//! numerically; strings and model values by symbol (TLC's intern order);
//! an untyped model value below every value that is not a model value; a
//! typed model value comparable only with model values of its type or
//! untyped ones; sets by size, then element by element in normalized
//! order; functions (tuples and records included) by domain size, then
//! domain elements, then values. Any other pair is an error, as in TLC
//! (`1 = "a"` is an error, not `FALSE`).

use std::cmp::Ordering;

use bumpalo::Bump;

use crate::error::ValueError;
use crate::set::elements;
use crate::value::{Lambda, LazySet, Value};

/// TLC's comparison of two values. `arena` holds the elements of a
/// described set that must be listed to be compared.
///
/// # Errors
///
/// [`ValueError::Incomparable`] for values TLC does not compare, and the
/// errors of enumerating a lazy set that must be compared element by
/// element.
pub fn tlc_cmp<'v>(a: &Value<'v>, b: &Value<'v>, arena: &'v Bump) -> Result<Ordering, ValueError> {
    cmp_in(a, b, arena, &mut None)
}

/// The two values TLC compares where a comparison fails, the one it asks
/// first on the left (TLC's `a.equals(b)` or `a.compareTo(b)`).
pub type Blame<'v> = Option<(Value<'v>, Value<'v>)>;

fn cmp_in<'v>(
    a: &Value<'v>,
    b: &Value<'v>,
    arena: &'v Bump,
    blame: &mut Blame<'v>,
) -> Result<Ordering, ValueError> {
    use Value::{Bool, Int, Interval, Model, Str};
    match (a, b) {
        (Model { name: x, typ: tx }, Model { name: y, typ: ty }) => match (tx, ty) {
            (Some(p), Some(q)) if p != q => Err(blamed(a, b, blame)),
            _ => Ok(x.cmp(y)),
        },
        (Model { typ: Some(_), .. }, _) | (_, Model { typ: Some(_), .. }) => {
            Err(blamed(a, b, blame))
        }
        (Model { .. }, _) => Ok(Ordering::Less),
        (_, Model { .. }) => Ok(Ordering::Greater),
        // TLC counts a `FcnLambdaValue`'s domain to compare it, with
        // anything, itself too: an error, its domain being infinite.
        (Value::Lambda(l), _) | (_, Value::Lambda(l)) => Err(uncountable(l)),
        (Bool(x), Bool(y)) => Ok(x.cmp(y)),
        (Int(x), Int(y)) => Ok(x.cmp(y)),
        (Str(x), Str(y)) => Ok(x.cmp(y)),
        // Strings made during the search after the specification's, as
        // TLC interns them after; among themselves by text.
        (Str(_), Value::Text(_)) => Ok(Ordering::Less),
        (Value::Text(_), Str(_)) => Ok(Ordering::Greater),
        (Value::Text(x), Value::Text(y)) => Ok(x.cmp(y)),
        (Interval(alo, ahi), Interval(blo, bhi)) => {
            let (na, nb) = (interval_len(*alo, *ahi), interval_len(*blo, *bhi));
            Ok(na.cmp(&nb).then(if na == 0 {
                Ordering::Equal
            } else {
                alo.cmp(blo)
            }))
        }
        _ if a.is_set() && b.is_set() => {
            let (xs, ys) = (elements(a, arena)?, elements(b, arena)?);
            if xs.len() != ys.len() {
                return Ok(xs.len().cmp(&ys.len()));
            }
            for (x, y) in xs.iter().zip(ys.iter()) {
                let c = cmp_in(x, y, arena, blame)?;
                if c != Ordering::Equal {
                    return Ok(c);
                }
            }
            Ok(Ordering::Equal)
        }
        _ if a.is_function() && b.is_function() => function_cmp(a, b, arena, blame),
        _ => Err(blamed(a, b, blame)),
    }
}

/// TLC's equality of two values: an untyped model value differs from
/// every value that is not a model value; other pairs TLC does not
/// compare are errors.
///
/// # Errors
///
/// [`ValueError::Incomparable`] for values TLC does not test for
/// equality, and the errors of enumerating a lazy set.
pub fn tlc_eq<'v>(a: &Value<'v>, b: &Value<'v>, arena: &'v Bump) -> Result<bool, ValueError> {
    eq(a, b, arena, false, &mut None)
}

/// [`tlc_eq`], and where it fails the two values TLC tests for equality
/// in `blame`.
///
/// # Errors
///
/// Those of [`tlc_eq`].
pub fn tlc_eq_blaming<'v>(
    a: &Value<'v>,
    b: &Value<'v>,
    arena: &'v Bump,
    blame: &mut Blame<'v>,
) -> Result<bool, ValueError> {
    eq(a, b, arena, false, blame)
}

/// TLC's `a.equals(b)` as `=` and `#` ask it, `a` on the left: as
/// [`tlc_eq`], and an error for a record against a function that is no
/// record, at any depth, which TLC's `RecordValue.equals` refuses whatever
/// the sizes (`[a |-> 1, b |-> 2] = <<1>>`).
///
/// # Errors
///
/// As [`tlc_eq`], and [`ValueError::Incomparable`] for such a record.
pub fn tlc_equals<'v>(a: &Value<'v>, b: &Value<'v>, arena: &'v Bump) -> Result<bool, ValueError> {
    eq(a, b, arena, true, &mut None)
}

/// [`tlc_equals`], and where it fails the two values TLC tests for
/// equality in `blame`.
///
/// # Errors
///
/// Those of [`tlc_equals`].
pub fn tlc_equals_blaming<'v>(
    a: &Value<'v>,
    b: &Value<'v>,
    arena: &'v Bump,
    blame: &mut Blame<'v>,
) -> Result<bool, ValueError> {
    eq(a, b, arena, true, blame)
}

fn eq<'v>(
    a: &Value<'v>,
    b: &Value<'v>,
    arena: &'v Bump,
    strict: bool,
    blame: &mut Blame<'v>,
) -> Result<bool, ValueError> {
    // A value is equal to itself: a function application's argument is
    // often the very value in the function's domain.
    if !matches!(a, Value::Lazy(_) | Value::Lambda(_)) && Value::same(a, b) {
        return Ok(true);
    }
    match (a, b) {
        (Value::Model { typ: None, .. }, other) | (other, Value::Model { typ: None, .. })
            if !matches!(other, Value::Model { .. }) =>
        {
            Ok(false)
        }
        (Value::Lazy(x), Value::Lazy(y)) if same_infinite(x, y) => Ok(true),
        _ if strict && record_against_non_record(a, b) => Err(blamed(a, b, blame)),
        // Element by element, stopping at the first difference, as TLC's
        // `TupleValue.equals` and `RecordValue.equals`.
        (Value::Tuple(xs), Value::Tuple(ys)) => {
            if xs.len() != ys.len() {
                return Ok(false);
            }
            for (x, y) in xs.iter().zip(ys.iter()) {
                if !eq(x, y, arena, strict, blame)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        // The fields' names first, then their values, as TLC's
        // `RecordValue.equals`: records of other fields differ without
        // their values being compared.
        (Value::Record(xs), Value::Record(ys)) => {
            if xs.len() != ys.len() || xs.iter().zip(ys.iter()).any(|((nx, _), (ny, _))| nx != ny) {
                return Ok(false);
            }
            for ((_, x), (_, y)) in xs.iter().zip(ys.iter()) {
                if !eq(x, y, arena, strict, blame)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => Ok(cmp_in(a, b, arena, blame)? == Ordering::Equal),
    }
}

/// The error of counting a function's infinite domain.
pub(crate) fn uncountable(l: &Lambda<'_>) -> ValueError {
    match crate::set::cardinality(&l.domain) {
        Err(e) => e,
        Ok(_) => ValueError::Infinite("the domain of a function"),
    }
}

/// A record tested for equality with a function that is no record, as
/// TLC's `RecordValue.equals` refuses it whatever the sizes: a tuple but
/// the empty one, or a function on values not all strings (kripke holds
/// every function on strings as a record). The other way round, TLC
/// compares sizes first, as kripke does. Not in the ordering: which of two
/// values a sort puts on the left is the sort's.
fn record_against_non_record(a: &Value<'_>, b: &Value<'_>) -> bool {
    matches!(
        (a, b),
        (Value::Record(_), Value::Tuple(items)) if !items.is_empty()
    ) || matches!((a, b), (Value::Record(_), Value::Fcn(_)))
}

/// `Nat = Nat`, `Int = Int` and `STRING = STRING`, which cannot be
/// decided by enumeration.
fn same_infinite(a: &LazySet<'_>, b: &LazySet<'_>) -> bool {
    use LazySet::{Int, Nat, Strings};
    matches!((a, b), (Nat, Nat) | (Int, Int) | (Strings, Strings))
}

/// [`incomparable`], `a` and `b` kept in `blame`.
fn blamed<'v>(a: &Value<'v>, b: &Value<'v>, blame: &mut Blame<'v>) -> ValueError {
    *blame = Some((*a, *b));
    incomparable(a, b)
}

fn incomparable(a: &Value<'_>, b: &Value<'_>) -> ValueError {
    ValueError::Incomparable {
        left: a.kind(),
        right: b.kind(),
    }
}

fn interval_len(lo: i32, hi: i32) -> i64 {
    (i64::from(hi) - i64::from(lo) + 1).max(0)
}

/// Functions by domain size, then domain elements in order, then values.
fn function_cmp<'v>(
    a: &Value<'v>,
    b: &Value<'v>,
    arena: &'v Bump,
    blame: &mut Blame<'v>,
) -> Result<Ordering, ValueError> {
    // Two tuples of one length, or two records of the same fields, have
    // the same domain: their values decide, compared in its order, as
    // below but without walking the keys.
    let values = match (a, b) {
        (Value::Tuple(x), Value::Tuple(y)) if x.len() == y.len() => Some((x.iter(), y.iter())),
        _ => None,
    };
    if let Some((xs, ys)) = values {
        for (x, y) in xs.zip(ys) {
            let c = cmp_in(x, y, arena, blame)?;
            if c != Ordering::Equal {
                return Ok(c);
            }
        }
        return Ok(Ordering::Equal);
    }
    if let (Value::Record(x), Value::Record(y)) = (a, b)
        && x.len() == y.len()
        && x.iter().zip(y.iter()).all(|(p, q)| p.0 == q.0)
    {
        for ((_, vx), (_, vy)) in x.iter().zip(y.iter()) {
            let c = cmp_in(vx, vy, arena, blame)?;
            if c != Ordering::Equal {
                return Ok(c);
            }
        }
        return Ok(Ordering::Equal);
    }
    let (Some(na), Some(nb)) = (a.function_len(), b.function_len()) else {
        return Err(blamed(a, b, blame));
    };
    if na != nb {
        return Ok(na.cmp(&nb));
    }
    let (Some(xs), Some(ys)) = (a.pairs(), b.pairs()) else {
        return Err(blamed(a, b, blame));
    };
    for ((kx, _), (ky, _)) in xs.zip(ys) {
        let c = cmp_in(&kx, &ky, arena, blame)?;
        if c != Ordering::Equal {
            return Ok(c);
        }
    }
    let (Some(xs), Some(ys)) = (a.pairs(), b.pairs()) else {
        return Err(blamed(a, b, blame));
    };
    for ((_, vx), (_, vy)) in xs.zip(ys) {
        let c = cmp_in(&vx, &vy, arena, blame)?;
        if c != Ordering::Equal {
            return Ok(c);
        }
    }
    Ok(Ordering::Equal)
}

/// Sorts `items` in place: a stable merge sort with a comparison that can
/// fail, the first error ending the sort and leaving `items` in no
/// particular order. (The standard library's sorts may panic when a
/// comparison is not a total order, which an erring one is not.) The
/// halves are split and merged as they always were here, so the same
/// items are compared in the same order and fail alike.
///
/// # Errors
///
/// The first error `cmp` returns.
pub fn try_sort<T: Copy, E>(
    items: &mut [T],
    mut cmp: impl FnMut(&T, &T) -> Result<Ordering, E>,
) -> Result<(), E> {
    let Some(&first) = items.first() else {
        return Ok(());
    };
    let half = items.len() / 2 + 1;
    let mut stack = [first; 16];
    let mut heap = Vec::new();
    let buf: &mut [T] = if half <= stack.len() {
        &mut stack[..]
    } else {
        heap.resize(half, first);
        &mut heap[..]
    };
    sort(items, buf, &mut cmp)
}

fn sort<T: Copy, E>(
    items: &mut [T],
    buf: &mut [T],
    cmp: &mut impl FnMut(&T, &T) -> Result<Ordering, E>,
) -> Result<(), E> {
    if items.len() <= 1 {
        return Ok(());
    }
    let mid = items.len() / 2;
    sort(&mut items[..mid], buf, cmp)?;
    sort(&mut items[mid..], buf, cmp)?;
    // The left half aside, then merged back from the front: the next
    // place written is never past the next of the right half to read.
    buf[..mid].copy_from_slice(&items[..mid]);
    let (mut i, mut j, mut k) = (0, mid, 0);
    while i < mid && j < items.len() {
        if cmp(&buf[i], &items[j])? == Ordering::Greater {
            items[k] = items[j];
            j += 1;
        } else {
            items[k] = buf[i];
            i += 1;
        }
        k += 1;
    }
    while i < mid {
        items[k] = buf[i];
        i += 1;
        k += 1;
    }
    Ok(())
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod order_tests;
