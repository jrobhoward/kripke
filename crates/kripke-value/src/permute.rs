//! Renaming model values: what a symmetry permutation does to a state.

use std::sync::Arc;

use crate::error::ValueError;
use crate::symbol::Symbol;
use crate::value::{LazySet, Value, normalize};

/// `value` with each model value named in `map` replaced by its image,
/// sets and functions normalized again (their order may change).
///
/// # Errors
///
/// [`ValueError::Incomparable`] if renaming makes elements incomparable
/// (an image of another kind), and the errors of building the results.
pub fn permute(value: &Value, map: &[(Symbol, Value)]) -> Result<Value, ValueError> {
    Ok(match value {
        Value::Model { name, .. } => map
            .iter()
            .find(|(from, _)| from == name)
            .map_or_else(|| value.clone(), |(_, to)| to.clone()),
        Value::Bool(_) | Value::Int(_) | Value::Str(_) | Value::Interval(..) => value.clone(),
        Value::Set(items) => Value::Set(
            normalize(
                items
                    .iter()
                    .map(|v| permute(v, map))
                    .collect::<Result<_, _>>()?,
            )?
            .into(),
        ),
        Value::Tuple(items) => Value::Tuple(
            items
                .iter()
                .map(|v| permute(v, map))
                .collect::<Result<Vec<_>, _>>()?
                .into(),
        ),
        Value::Record(fields) => Value::Record(
            fields
                .iter()
                .map(|(n, v)| Ok((*n, permute(v, map)?)))
                .collect::<Result<Vec<_>, ValueError>>()?
                .into(),
        ),
        Value::Fcn(f) => Value::function(
            f.domain
                .iter()
                .zip(f.values.iter())
                .map(|(k, v)| Ok((permute(k, map)?, permute(v, map)?)))
                .collect::<Result<_, ValueError>>()?,
        )?,
        Value::Lazy(lazy) => Value::Lazy(Arc::new(match &**lazy {
            LazySet::Subset(s) => LazySet::Subset(permute(s, map)?),
            LazySet::Seq(s) => LazySet::Seq(permute(s, map)?),
            LazySet::Functions { domain, range } => LazySet::Functions {
                domain: permute(domain, map)?,
                range: permute(range, map)?,
            },
            LazySet::Records(fields) => LazySet::Records(
                fields
                    .iter()
                    .map(|(n, s)| Ok((*n, permute(s, map)?)))
                    .collect::<Result<Vec<_>, ValueError>>()?
                    .into(),
            ),
            LazySet::Product(sets) => LazySet::Product(
                sets.iter()
                    .map(|s| permute(s, map))
                    .collect::<Result<Vec<_>, _>>()?
                    .into(),
            ),
            other => other.clone(),
        })),
    })
}

#[cfg(test)]
#[path = "permute_tests.rs"]
mod permute_tests;
