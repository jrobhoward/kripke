//! Renaming model values: what a symmetry permutation does to a state.

use bumpalo::Bump;

use crate::error::ValueError;
use crate::symbol::Symbol;
use crate::value::{Fields, LazySet, Pairs, Value, Values};

/// `value` with each model value named in `map` replaced by its image,
/// sets and functions normalized again (their order may change), made in
/// `arena`.
///
/// # Errors
///
/// [`ValueError::Incomparable`] if renaming makes elements incomparable
/// (an image of another kind), and the errors of building the results.
pub fn permute<'v>(
    value: &Value<'v>,
    map: &[(Symbol, Value<'v>)],
    arena: &'v Bump,
) -> Result<Value<'v>, ValueError> {
    let each = |items: &[Value<'v>]| -> Result<Values<'v>, ValueError> {
        let mut out = Values::with_capacity_in(items.len(), arena);
        for v in items {
            out.push(permute(v, map, arena)?);
        }
        Ok(out)
    };
    let fields = |items: &[(Symbol, Value<'v>)]| -> Result<Fields<'v>, ValueError> {
        let mut out = Fields::with_capacity_in(items.len(), arena);
        for (n, v) in items {
            out.push((*n, permute(v, map, arena)?));
        }
        Ok(out)
    };
    Ok(match *value {
        Value::Model { name, .. } => map
            .iter()
            .find(|(from, _)| *from == name)
            .map_or(*value, |(_, to)| *to),
        // A function over an infinite set has no fingerprint to take
        // (`encode` refuses it): left as it is.
        Value::Bool(_)
        | Value::Int(_)
        | Value::Str(_)
        | Value::Text(_)
        | Value::Interval(..)
        | Value::Lambda(_) => *value,
        Value::Set(items) => Value::set(each(items)?)?,
        Value::Tuple(items) => Value::tuple(each(items)?),
        Value::Record(items) => Value::Record(fields(items)?.into_bump_slice()),
        Value::Fcn(f) => {
            let mut pairs = Pairs::with_capacity_in(f.domain.len(), arena);
            for (k, v) in f.domain.iter().zip(f.values.iter()) {
                pairs.push((permute(k, map, arena)?, permute(v, map, arena)?));
            }
            Value::function(pairs)?
        }
        Value::Lazy(lazy) => Value::lazy(
            match *lazy {
                LazySet::Subset(s) => LazySet::Subset(permute(&s, map, arena)?),
                LazySet::Seq(s) => LazySet::Seq(permute(&s, map, arena)?),
                LazySet::Functions { domain, range } => LazySet::Functions {
                    domain: permute(&domain, map, arena)?,
                    range: permute(&range, map, arena)?,
                },
                LazySet::Records(items) => LazySet::Records(fields(items)?.into_bump_slice()),
                LazySet::Product(sets) => LazySet::Product(each(sets)?.into_bump_slice()),
                LazySet::Cup(a, b) => {
                    LazySet::Cup(permute(&a, map, arena)?, permute(&b, map, arena)?)
                }
                LazySet::Cap(a, b) => {
                    LazySet::Cap(permute(&a, map, arena)?, permute(&b, map, arena)?)
                }
                LazySet::Union(s) => LazySet::Union(permute(&s, map, arena)?),
                LazySet::KSubset { k, base } => LazySet::KSubset {
                    k,
                    base: permute(&base, map, arena)?,
                },
                // Listed, then permuted as a set.
                LazySet::Filter { .. } => {
                    let items = crate::set::enumerate(lazy, arena)?;
                    return permute(&Value::Set(items), map, arena);
                }
                LazySet::Diff(a, b) => {
                    LazySet::Diff(permute(&a, map, arena)?, permute(&b, map, arena)?)
                }
                other => other,
            },
            arena,
        ),
    })
}

#[cfg(test)]
#[path = "permute_tests.rs"]
mod permute_tests;
