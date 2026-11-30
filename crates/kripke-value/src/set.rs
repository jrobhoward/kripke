//! Sets: their elements, size and membership, for every representation.
//!
//! A finite set's elements come out normalized (TLC's order), lazy sets
//! being enumerated on demand. Membership is decided without enumerating
//! where the set's description allows it (`f \in [S -> T]` checks `f`'s
//! domain and values; `x \in Nat` checks `x`).

use std::ops::ControlFlow;

use bumpalo::Bump;

use crate::error::ValueError;
use crate::order::{tlc_cmp, tlc_eq, tlc_eq_blaming};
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
        // As the factors of a product, below: TLC's enumerator stops at the
        // first empty field set, in its order of the fields. (Its `size`
        // counts them all, so that printing such a set, which counts it,
        // fails in TLC where kripke prints `{}`.)
        LazySet::Records(fields) => {
            let mut acc = 1u64;
            for (_, s) in *fields {
                let n = size_of(s)?;
                if n == 0 {
                    return Ok(0);
                }
                acc = too_large(acc.checked_mul(n))?;
            }
            Ok(acc)
        }
        // As TLC's enumerator goes through the factors: an empty one makes
        // the product empty, those after it not looked at.
        LazySet::Product(sets) => {
            let mut acc = 1u64;
            for s in *sets {
                let n = size_of(s)?;
                if n == 0 {
                    return Ok(0);
                }
                acc = too_large(acc.checked_mul(n))?;
            }
            Ok(acc)
        }
        LazySet::KSubset { k, base } => {
            let n = size_of(base)?;
            let k = k_of(*k, n)?;
            too_large(binomial(n, k))
        }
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
    // Subsets, functions and tuples of a product are made in TLC's order
    // from normalized parts, and a filter, an intersection or a difference
    // keeps a normalized set's elements in its order, so they need no
    // sorting (and no sort of values that compare slowly, as sets of
    // pairs do).
    let mut in_order = false;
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
            in_order = true;
        }
        LazySet::Nat | LazySet::Int | LazySet::Strings | LazySet::Seq(_) => {
            return Err(ValueError::Infinite("an infinite set"));
        }
        // TLC's order of sets: by size, then element by element; of a
        // normalized base, the subsets of each size as combinations of
        // its indices in lexicographic order.
        LazySet::Subset(s) => {
            let base = elements(&s, arena)?;
            let n = base.len();
            if n >= 64 {
                return Err(ValueError::Infinite(
                    "SUBSET of a set of 64 elements or more",
                ));
            }
            let _ = for_each_combination(n, &mut |idx| {
                let mut members = Values::with_capacity_in(idx.len(), arena);
                members.extend(idx.iter().map(|&i| base[i]));
                // Already in order and without duplicates.
                out.push(Value::Set(members.into_bump_slice()));
                ControlFlow::<()>::Continue(())
            });
            in_order = true;
        }
        // As `SUBSET`'s subsets of one size: in TLC's order of sets.
        LazySet::KSubset { k, base } => {
            let base = elements(&base, arena)?;
            let k = k_of(k, base.len() as u64)?;
            combinations(base, k, false, &mut out, arena);
            in_order = true;
        }
        LazySet::Functions { domain, range } => {
            let domain = elements(&domain, arena)?;
            let range = elements(&range, arena)?;
            for choice in product_indices(&vec![range.len(); domain.len()]) {
                let mut pairs = crate::value::Pairs::with_capacity_in(domain.len(), arena);
                pairs.extend(domain.iter().copied().zip(choice.iter().map(|&i| range[i])));
                out.push(Value::function(pairs)?);
            }
            // One domain, values compared in its order, the last one
            // turning fastest: in TLC's order of functions.
            in_order = true;
        }
        LazySet::Records(fields) => {
            // The field sets in order, as TLC's enumerator lists them: an
            // empty one makes the set empty, those after it not listed.
            let mut sets = Vec::with_capacity(fields.len());
            for (_, s) in fields.iter() {
                let listed = elements(s, arena)?;
                if listed.is_empty() {
                    return Ok(&[]);
                }
                sets.push(listed);
            }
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
        LazySet::Product(factors) => {
            // The factors in order, as TLC's enumerator lists them: an
            // empty one makes the product empty, those after it not listed
            // (`{} \X <<1>>` is empty, `<<1>> \X {}` an error).
            let mut sets = Vec::with_capacity(factors.len());
            for s in factors.iter() {
                let listed = elements(s, arena)?;
                if listed.is_empty() {
                    return Ok(&[]);
                }
                sets.push(listed);
            }
            for choice in product_indices(&sets.iter().map(|s| s.len()).collect::<Vec<_>>()) {
                let mut tuple = Values::with_capacity_in(sets.len(), arena);
                tuple.extend(choice.iter().zip(&sets).map(|(&i, s)| s[i]));
                out.push(Value::tuple(tuple));
            }
            // Tuples of one length, compared component by component, the
            // last one turning fastest: in TLC's order.
            in_order = true;
        }
        LazySet::Cup(a, b) => {
            if infinite(&a) || infinite(&b) {
                return Err(ValueError::Infinite("a union with an infinite set"));
            }
            out.extend_from_slice(elements(&a, arena)?);
            out.extend_from_slice(elements(&b, arena)?);
        }
        // Some of one normalized set's elements, in its order.
        LazySet::Cap(a, b) => {
            match (infinite(&a), infinite(&b)) {
                (false, _) => filtered(&a, &b, true, &mut out, arena)?,
                (true, false) => filtered(&b, &a, true, &mut out, arena)?,
                (true, true) => {
                    return Err(ValueError::Infinite("an intersection of infinite sets"));
                }
            }
            in_order = true;
        }
        LazySet::Diff(a, b) => {
            if infinite(&a) {
                return Err(ValueError::Infinite("a difference from an infinite set"));
            }
            filtered(&a, &b, false, &mut out, arena)?;
            in_order = true;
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
    if in_order {
        debug_assert!(
            out.windows(2)
                .all(|w| tlc_cmp(&w[0], &w[1], arena).is_ok_and(|c| c == std::cmp::Ordering::Less)),
            "a set made in order is not in TLC's order"
        );
    } else {
        let n = normalize(&mut out, arena)?;
        out.truncate(n);
    }
    Ok(out.into_bump_slice())
}

/// A set's elements in the order TLC enumerates them for a quantifier,
/// `CHOOSE`, `x' \in S` and printing: [`elements`]' normalized order,
/// except for `kSubset(k, S)`, whose subsets TLC's override lists by
/// their largest element first (`{1, 2}, {1, 3}, {2, 3}, {1, 4}`).
///
/// # Errors
///
/// Those of [`elements`].
pub fn elements_in_tlc_order<'v>(
    set: &Value<'v>,
    arena: &'v Bump,
) -> Result<&'v [Value<'v>], ValueError> {
    let Value::Lazy(LazySet::KSubset { k, base }) = set else {
        return elements(set, arena);
    };
    let base = elements(base, arena)?;
    let k = k_of(*k, base.len() as u64)?;
    let n = binomial(base.len() as u64, k).unwrap_or(u64::MAX);
    if n > MAX_ELEMENTS {
        return Err(ValueError::TooLarge(n));
    }
    let mut out = Values::new_in(arena);
    combinations(base, k, true, &mut out, arena);
    Ok(out.into_bump_slice())
}

/// `k` as a size of subsets of a set of `n` elements, as TLC's `kSubset`
/// takes it: between 0 and `n`.
fn k_of(k: i32, n: u64) -> Result<u64, ValueError> {
    u64::try_from(k)
        .ok()
        .filter(|&k| k <= n)
        .ok_or(ValueError::KSubset { k, n })
}

/// The number of subsets of `k` elements of a set of `n`, if it fits.
fn binomial(n: u64, k: u64) -> Option<u64> {
    let k = k.min(n - k);
    let mut c: u128 = 1;
    for i in 0..k {
        c = c * u128::from(n - i) / u128::from(i + 1);
        if c > u128::from(u64::MAX) {
            return None;
        }
    }
    u64::try_from(c).ok()
}

/// The subsets of `k` elements of normalized `base`, each normalized,
/// pushed to `out`: in lexicographic order of their indices (TLC's order
/// of sets of one size), or with `colex` in TLC's `kSubset` order, where
/// the last index turns slowest.
fn combinations<'v>(
    base: &[Value<'v>],
    k: u64,
    colex: bool,
    out: &mut Values<'v>,
    arena: &'v Bump,
) {
    let n = base.len();
    let k = usize::try_from(k).unwrap_or(n);
    let mut idx: Vec<usize> = (0..k).collect();
    loop {
        let mut members = Values::with_capacity_in(k, arena);
        members.extend(idx.iter().map(|&i| base[i]));
        // Already in order and without duplicates.
        out.push(Value::Set(members.into_bump_slice()));
        if colex {
            // The first index that can move up without meeting the next,
            // moved, and those before it back to the start.
            let Some(i) = (0..k).find(|&i| idx[i] + 1 < idx.get(i + 1).copied().unwrap_or(n))
            else {
                break;
            };
            idx[i] += 1;
            for (j, slot) in idx.iter_mut().enumerate().take(i) {
                *slot = j;
            }
        } else {
            // The rightmost index that can move, moved, and those after it
            // just past it.
            let Some(i) = (0..k).rev().find(|&i| idx[i] < n - k + i) else {
                break;
            };
            idx[i] += 1;
            for j in i + 1..k {
                idx[j] = idx[j - 1] + 1;
            }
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

/// Whether `element` is among `elements`, which are in TLC's order, by
/// binary search; `None` when a comparison fails.
fn search<'v>(elements: &[Value<'v>], element: &Value<'v>, arena: &'v Bump) -> Option<bool> {
    let (mut lo, mut hi) = (0, elements.len());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match tlc_cmp(&elements[mid], element, arena).ok()? {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => return Some(true),
        }
    }
    Some(false)
}

/// Whether `element` is in `set`.
///
/// # Errors
///
/// [`ValueError::Incomparable`] when `set` is not a set or `element`
/// cannot be compared with its elements (an untyped model value is simply
/// not a member, except of `SUBSET S`), [`ValueError::NotMember`] when a
/// set kept as a description holds values of another kind than `element`
/// (as TLC's `member`), and the errors of enumerating a set that must be
/// enumerated.
pub fn contains<'v>(
    set: &Value<'v>,
    element: &Value<'v>,
    arena: &'v Bump,
) -> Result<bool, ValueError> {
    contains_blaming(set, element, arena, &mut None)
}

/// What a membership test refused, as TLC's message names it.
#[derive(Debug, Clone, Copy)]
pub enum Refused<'v> {
    /// A value of another kind than a described set's elements, inner
    /// sets included (`"a"` and `Nat` for `"a" \in Nat \cup {"b"}`): the
    /// value and the set.
    Member(Value<'v>, Value<'v>),
    /// Two values tested for equality that TLC does not compare (an
    /// element of a listed set against the value): the one TLC asks first,
    /// then the other.
    Equality(Value<'v>, Value<'v>),
}

/// [`contains`], and where it fails what it refused in `blame`.
///
/// # Errors
///
/// Those of [`contains`].
pub fn contains_blaming<'v>(
    set: &Value<'v>,
    element: &Value<'v>,
    arena: &'v Bump,
    blame: &mut Option<Refused<'v>>,
) -> Result<bool, ValueError> {
    // An untyped model value is in no set of other values (TLC's
    // comparison is false, not an error); the operations on sets decide
    // from their operands, which may hold it (`Int \cup {NULL}`), and
    // TLC's `SubsetValue.member` refuses anything that is not a set.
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
                        | LazySet::Subset(_)
                )
        )
    {
        return Ok(false);
    }
    match set {
        Value::Set(elements) => {
            // A set's elements are in TLC's order: a binary search, as
            // TLC's `SetEnumValue.member` does; where two values do not
            // compare, the scan below decides, as before.
            if let Some(found) = search(elements, element, arena) {
                return Ok(found);
            }
            for e in elements.iter() {
                let mut pair = None;
                match tlc_eq_blaming(e, element, arena, &mut pair) {
                    Ok(true) => return Ok(true),
                    Ok(false) => {}
                    Err(err) => {
                        *blame = pair.map(|(a, b)| Refused::Equality(a, b));
                        return Err(err);
                    }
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
        Value::Lazy(lazy) => lazy_contains(lazy, element, arena, blame),
        other => Err(ValueError::Incomparable {
            left: "set",
            right: other.kind(),
        }),
    }
}

/// [`ValueError::NotMember`]: `element`, of another kind than `set`'s
/// elements.
fn not_member(element: &Value<'_>, set: &'static str) -> ValueError {
    ValueError::NotMember {
        element: element.kind(),
        set,
    }
}

/// Membership in a set kept as a description, as TLC's `member` of each
/// kind of set decides it: a value of another kind than the elements is
/// an error, not false (an untyped model value is decided in
/// [`contains`]).
fn lazy_contains<'v>(
    lazy: &'v LazySet<'v>,
    element: &Value<'v>,
    arena: &'v Bump,
    blame: &mut Option<Refused<'v>>,
) -> Result<bool, ValueError> {
    let mut refuse = |element: &Value<'v>, set: &'static str| {
        *blame = Some(Refused::Member(*element, Value::Lazy(lazy)));
        not_member(element, set)
    };
    match lazy {
        LazySet::Filter { domain, test } => {
            Ok(contains_blaming(domain, element, arena, blame)? && test.holds(element, arena)?)
        }
        LazySet::Unkept => Err(ValueError::Unkept),
        LazySet::Nat => match element {
            Value::Int(n) => Ok(*n >= 0),
            other => Err(refuse(other, "Nat")),
        },
        LazySet::Int => match element {
            Value::Int(_) => Ok(true),
            other => Err(refuse(other, "Int")),
        },
        LazySet::Strings => match element {
            Value::Str(_) | Value::Text(_) => Ok(true),
            other => Err(refuse(other, "STRING")),
        },
        LazySet::Seq(s) => {
            let Some(items) = element.as_seq() else {
                return Err(refuse(element, "a set of sequences"));
            };
            for item in items.iter() {
                if !contains_blaming(s, item, arena, blame)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Subset(s) => {
            if !element.is_set() {
                return Err(refuse(element, "a set of subsets"));
            }
            for e in elements(element, arena)? {
                if !contains_blaming(s, e, arena, blame)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::KSubset { k, base } => {
            if !element.is_set() {
                return Err(refuse(element, "a set of subsets"));
            }
            if u64::try_from(*k).ok() != Some(size_of(element)?) {
                return Ok(false);
            }
            for e in elements(element, arena)? {
                if !contains_blaming(base, e, arena, blame)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Functions { domain, range } => {
            // TLC counts the function's domain first.
            if let Value::Lambda(l) = element {
                return Err(crate::order::uncountable(l));
            }
            let (Some(pairs), Some(n)) = (element.pairs(), element.function_len()) else {
                return Err(refuse(element, "a set of functions"));
            };
            let domain = elements(domain, arena)?;
            if n != domain.len() {
                return Ok(false);
            }
            for ((k, v), d) in pairs.zip(domain.iter()) {
                if !tlc_eq(&k, d, arena)? || !contains_blaming(range, &v, arena, blame)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Records(fields) => {
            let actual = match element {
                Value::Record(actual) => actual,
                // The empty function is the empty record too.
                Value::Tuple([]) => return Ok(false),
                other => return Err(refuse(other, "a set of records")),
            };
            if actual.len() != fields.len() {
                return Ok(false);
            }
            for ((name, set), (actual_name, value)) in fields.iter().zip(actual.iter()) {
                if name != actual_name || !contains_blaming(set, value, arena, blame)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Cup(a, b) => Ok(contains_blaming(a, element, arena, blame)?
            || contains_blaming(b, element, arena, blame)?),
        LazySet::Union(sets) => {
            for s in elements(sets, arena)? {
                if contains_blaming(s, element, arena, blame)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        LazySet::Cap(a, b) => Ok(contains_blaming(a, element, arena, blame)?
            && contains_blaming(b, element, arena, blame)?),
        LazySet::Diff(a, b) => Ok(contains_blaming(a, element, arena, blame)?
            && !contains_blaming(b, element, arena, blame)?),
        LazySet::Product(sets) => {
            let Value::Tuple(components) = element else {
                return Err(refuse(element, "a Cartesian product"));
            };
            if components.len() != sets.len() {
                return Ok(false);
            }
            for (set, value) in sets.iter().zip(components.iter()) {
                if !contains_blaming(set, value, arena, blame)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
    }
}

/// Each subset of `0..n` as its indices in increasing order, in TLC's
/// order of `SUBSET` of a normalized set of `n` elements: by size, then the
/// subsets of each size as combinations in lexicographic order. Stops when
/// `f` breaks, with its value.
pub fn for_each_combination<B>(
    n: usize,
    f: &mut dyn FnMut(&[usize]) -> ControlFlow<B>,
) -> ControlFlow<B> {
    for k in 0..=n {
        let mut idx: Vec<usize> = (0..k).collect();
        loop {
            f(&idx)?;
            // The next combination: the rightmost index that can move,
            // moved, and those after it just past it.
            let Some(i) = (0..k).rev().find(|&i| idx[i] < n - k + i) else {
                break;
            };
            idx[i] += 1;
            for j in i + 1..k {
                idx[j] = idx[j - 1] + 1;
            }
        }
    }
    ControlFlow::Continue(())
}

#[cfg(test)]
#[path = "set_tests.rs"]
mod set_tests;
