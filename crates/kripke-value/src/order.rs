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

use crate::error::ValueError;
use crate::set::elements;
use crate::value::Value;

/// TLC's comparison of two values.
///
/// # Errors
///
/// [`ValueError::Incomparable`] for values TLC does not compare, and the
/// errors of enumerating a lazy set that must be compared element by
/// element.
pub fn tlc_cmp(a: &Value, b: &Value) -> Result<Ordering, ValueError> {
    use Value::{Bool, Int, Interval, Model, Str};
    match (a, b) {
        (Model { name: x, typ: tx }, Model { name: y, typ: ty }) => match (tx, ty) {
            (Some(p), Some(q)) if p != q => Err(incomparable(a, b)),
            _ => Ok(x.cmp(y)),
        },
        (Model { typ: Some(_), .. }, _) | (_, Model { typ: Some(_), .. }) => {
            Err(incomparable(a, b))
        }
        (Model { .. }, _) => Ok(Ordering::Less),
        (_, Model { .. }) => Ok(Ordering::Greater),
        (Bool(x), Bool(y)) => Ok(x.cmp(y)),
        (Int(x), Int(y)) => Ok(x.cmp(y)),
        (Str(x), Str(y)) => Ok(x.cmp(y)),
        (Interval(alo, ahi), Interval(blo, bhi)) => {
            let (na, nb) = (interval_len(*alo, *ahi), interval_len(*blo, *bhi));
            Ok(na.cmp(&nb).then(if na == 0 {
                Ordering::Equal
            } else {
                alo.cmp(blo)
            }))
        }
        _ if a.is_set() && b.is_set() => {
            let (xs, ys) = (elements(a)?, elements(b)?);
            if xs.len() != ys.len() {
                return Ok(xs.len().cmp(&ys.len()));
            }
            for (x, y) in xs.iter().zip(ys.iter()) {
                let c = tlc_cmp(x, y)?;
                if c != Ordering::Equal {
                    return Ok(c);
                }
            }
            Ok(Ordering::Equal)
        }
        _ if a.is_function() && b.is_function() => function_cmp(a, b),
        _ => Err(incomparable(a, b)),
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
pub fn tlc_eq(a: &Value, b: &Value) -> Result<bool, ValueError> {
    // A value is equal to itself: a function application's argument is
    // often the very value in the function's domain.
    if !matches!(a, Value::Lazy(_)) && Value::same(a, b) {
        return Ok(true);
    }
    match (a, b) {
        (Value::Model { typ: None, .. }, other) | (other, Value::Model { typ: None, .. })
            if !matches!(other, Value::Model { .. }) =>
        {
            Ok(false)
        }
        (Value::Lazy(x), Value::Lazy(y)) if same_infinite(x, y) => Ok(true),
        // Element by element, stopping at the first difference, as TLC's
        // `TupleValue.equals` and `RecordValue.equals`.
        (Value::Tuple(xs), Value::Tuple(ys)) => {
            if xs.len() != ys.len() {
                return Ok(false);
            }
            for (x, y) in xs.iter().zip(ys.iter()) {
                if !tlc_eq(x, y)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        (Value::Record(xs), Value::Record(ys)) => {
            if xs.len() != ys.len() {
                return Ok(false);
            }
            for ((nx, x), (ny, y)) in xs.iter().zip(ys.iter()) {
                if nx != ny || !tlc_eq(x, y)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => Ok(tlc_cmp(a, b)? == Ordering::Equal),
    }
}

/// `Nat = Nat`, `Int = Int` and `STRING = STRING`, which cannot be
/// decided by enumeration.
fn same_infinite(a: &crate::value::LazySet, b: &crate::value::LazySet) -> bool {
    use crate::value::LazySet::{Int, Nat, Strings};
    matches!((a, b), (Nat, Nat) | (Int, Int) | (Strings, Strings))
}

fn incomparable(a: &Value, b: &Value) -> ValueError {
    ValueError::Incomparable {
        left: a.kind(),
        right: b.kind(),
    }
}

fn interval_len(lo: i32, hi: i32) -> i64 {
    (i64::from(hi) - i64::from(lo) + 1).max(0)
}

/// Functions by domain size, then domain elements in order, then values.
fn function_cmp(a: &Value, b: &Value) -> Result<Ordering, ValueError> {
    let (Some(na), Some(nb)) = (a.function_len(), b.function_len()) else {
        return Err(incomparable(a, b));
    };
    if na != nb {
        return Ok(na.cmp(&nb));
    }
    let (Some(xs), Some(ys)) = (a.pairs(), b.pairs()) else {
        return Err(incomparable(a, b));
    };
    for ((kx, _), (ky, _)) in xs.zip(ys) {
        let c = tlc_cmp(&kx, &ky)?;
        if c != Ordering::Equal {
            return Ok(c);
        }
    }
    let (Some(xs), Some(ys)) = (a.pairs(), b.pairs()) else {
        return Err(incomparable(a, b));
    };
    for ((_, vx), (_, vy)) in xs.zip(ys) {
        let c = tlc_cmp(vx, vy)?;
        if c != Ordering::Equal {
            return Ok(c);
        }
    }
    Ok(Ordering::Equal)
}

/// A stable merge sort with a comparison that can fail: the first error
/// ends the sort. (The standard library's sorts may panic when a
/// comparison is not a total order, which an erring one is not.)
///
/// # Errors
///
/// The first error `cmp` returns.
pub fn try_sort<T, E>(
    items: Vec<T>,
    mut cmp: impl FnMut(&T, &T) -> Result<Ordering, E>,
) -> Result<Vec<T>, E> {
    fn merge<T, E>(
        left: Vec<T>,
        right: Vec<T>,
        cmp: &mut impl FnMut(&T, &T) -> Result<Ordering, E>,
    ) -> Result<Vec<T>, E> {
        let mut out = Vec::with_capacity(left.len() + right.len());
        let mut left = left.into_iter().peekable();
        let mut right = right.into_iter().peekable();
        while let (Some(l), Some(r)) = (left.peek(), right.peek()) {
            let take_right = cmp(l, r)? == Ordering::Greater;
            let next = if take_right {
                right.next()
            } else {
                left.next()
            };
            out.extend(next);
        }
        out.extend(left);
        out.extend(right);
        Ok(out)
    }
    fn sort<T, E>(
        mut items: Vec<T>,
        cmp: &mut impl FnMut(&T, &T) -> Result<Ordering, E>,
    ) -> Result<Vec<T>, E> {
        if items.len() <= 1 {
            return Ok(items);
        }
        let right = items.split_off(items.len() / 2);
        let left = sort(items, cmp)?;
        let right = sort(right, cmp)?;
        merge(left, right, cmp)
    }
    sort(items, &mut cmp)
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod order_tests;
