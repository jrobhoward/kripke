//! The value type and its constructors.
//!
//! Constructors normalize, so that equal values have one representation:
//! a set is sorted in TLC's order without duplicates; a function whose
//! domain is empty or `1..n` is a tuple; a function whose domain is all
//! strings is a record with fields in symbol order. Equality and order
//! (`crate::order`) and the encoding fingerprints hash (`crate::encode`)
//! rely on it.

use std::sync::Arc;

use crate::error::ValueError;
use crate::order::{tlc_cmp, tlc_eq, try_sort};
use crate::symbol::{Symbol, Symbols, model_type};

/// A function that is neither a tuple nor a record: its domain sorted in
/// TLC's order without duplicates, and the value at each.
#[derive(Debug, Clone)]
pub struct Fcn {
    /// The domain, normalized.
    pub domain: Box<[Value]>,
    /// The value at each element of the domain, in the same order.
    pub values: Box<[Value]>,
}

/// A set kept as a description rather than its elements: infinite, or
/// finite but too large to list until something asks for its elements.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum LazySet {
    /// `Nat`.
    Nat,
    /// `Int`.
    Int,
    /// `STRING`.
    Strings,
    /// `Seq(S)`: the finite sequences of elements of `S`.
    Seq(Value),
    /// `SUBSET S`.
    Subset(Value),
    /// `[S -> T]`.
    Functions {
        /// The domain `S`.
        domain: Value,
        /// The range `T`.
        range: Value,
    },
    /// `[f1 : S1, f2 : S2]`, fields in symbol order.
    Records(Box<[(Symbol, Value)]>),
    /// `S1 \X S2 \X ...`.
    Product(Box<[Value]>),
}

/// A TLA+ value as TLC computes it.
#[derive(Debug, Clone)]
pub enum Value {
    /// `TRUE` or `FALSE`.
    Bool(bool),
    /// An integer; TLC's integers are 32-bit.
    Int(i32),
    /// A string.
    Str(Symbol),
    /// A model value, with its type if it is typed ([`model_type`]).
    Model {
        /// Its name.
        name: Symbol,
        /// Its type, for a typed model value.
        typ: Option<u8>,
    },
    /// A finite set, normalized.
    Set(Arc<[Value]>),
    /// `lo..hi`, empty when `hi < lo`.
    Interval(i32, i32),
    /// A tuple or sequence: a function with domain `1..n`, or the empty
    /// function.
    Tuple(Arc<[Value]>),
    /// A record: a function on a non-empty set of strings, fields in
    /// symbol order.
    Record(Arc<[(Symbol, Value)]>),
    /// Any other function.
    Fcn(Arc<Fcn>),
    /// A set kept as a description.
    Lazy(Arc<LazySet>),
}

impl Value {
    /// `TRUE`.
    pub const TRUE: Self = Self::Bool(true);
    /// `FALSE`.
    pub const FALSE: Self = Self::Bool(false);

    /// The string `text`, interned in `symbols`.
    pub fn string(symbols: &mut Symbols, text: &str) -> Self {
        Self::Str(symbols.intern(text))
    }

    /// The model value `name`, interned in `symbols`.
    pub fn model(symbols: &mut Symbols, name: &str) -> Self {
        Self::Model {
            name: symbols.intern(name),
            typ: model_type(name),
        }
    }

    /// The set of `elements`, normalized.
    ///
    /// # Errors
    ///
    /// [`ValueError::Incomparable`] when two elements cannot be compared,
    /// as TLC cannot build `{1, "a"}`.
    pub fn set(elements: Vec<Self>) -> Result<Self, ValueError> {
        Ok(Self::Set(normalize(elements)?.into()))
    }

    /// The tuple `<<elements>>`.
    #[must_use]
    pub fn tuple(elements: Vec<Self>) -> Self {
        Self::Tuple(elements.into())
    }

    /// The record of `fields`.
    ///
    /// # Errors
    ///
    /// [`ValueError::DuplicateField`] for a field given twice.
    pub fn record(mut fields: Vec<(Symbol, Self)>) -> Result<Self, ValueError> {
        if fields.is_empty() {
            return Ok(Self::tuple(Vec::new()));
        }
        fields.sort_by_key(|(name, _)| *name);
        if fields.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(ValueError::DuplicateField);
        }
        Ok(Self::Record(fields.into()))
    }

    /// The function mapping each `(argument, value)` pair, normalized to a
    /// tuple or record when its domain makes it one.
    ///
    /// # Errors
    ///
    /// [`ValueError::Incomparable`] when two arguments cannot be compared,
    /// and [`ValueError::DuplicateArgument`] for an argument given twice.
    pub fn function(mut pairs: Vec<(Self, Self)>) -> Result<Self, ValueError> {
        let order = try_sort((0..pairs.len()).collect(), |&a, &b| {
            tlc_cmp(&pairs[a].0, &pairs[b].0)
        })?;
        for w in order.windows(2) {
            if tlc_eq(&pairs[w[0]].0, &pairs[w[1]].0)? {
                return Err(ValueError::DuplicateArgument);
            }
        }
        let mut slots: Vec<Option<(Self, Self)>> = pairs.drain(..).map(Some).collect();
        let sorted: Vec<(Self, Self)> = order.into_iter().filter_map(|i| slots[i].take()).collect();

        if sorted.is_empty()
            || sorted
                .iter()
                .enumerate()
                .all(|(i, (k, _))| matches!(k, Self::Int(n) if i64::from(*n) == i as i64 + 1))
        {
            return Ok(Self::tuple(sorted.into_iter().map(|(_, v)| v).collect()));
        }
        if sorted.iter().all(|(k, _)| matches!(k, Self::Str(_))) {
            let fields = sorted
                .into_iter()
                .filter_map(|(k, v)| match k {
                    Self::Str(s) => Some((s, v)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            return Ok(Self::Record(fields.into()));
        }
        let (domain, values): (Vec<_>, Vec<_>) = sorted.into_iter().unzip();
        Ok(Self::Fcn(Arc::new(Fcn {
            domain: domain.into(),
            values: values.into(),
        })))
    }

    /// A lazy set.
    #[must_use]
    pub fn lazy(set: LazySet) -> Self {
        Self::Lazy(Arc::new(set))
    }

    /// `BOOLEAN`.
    #[must_use]
    pub fn boolean() -> Self {
        Self::Set(Arc::from([Self::FALSE, Self::TRUE]))
    }

    /// The kind of value, as TLC's error messages name it.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Bool(_) => "boolean",
            Self::Int(_) => "integer",
            Self::Str(_) => "string",
            Self::Model { .. } => "model value",
            Self::Set(_) | Self::Interval(..) | Self::Lazy(_) => "set",
            Self::Tuple(_) => "tuple",
            Self::Record(_) => "record",
            Self::Fcn(_) => "function",
        }
    }

    /// Whether the value is a set of any representation.
    #[must_use]
    pub fn is_set(&self) -> bool {
        matches!(self, Self::Set(_) | Self::Interval(..) | Self::Lazy(_))
    }

    /// Whether the value is a function of any representation (tuple,
    /// record or other).
    #[must_use]
    pub fn is_function(&self) -> bool {
        matches!(self, Self::Tuple(_) | Self::Record(_) | Self::Fcn(_))
    }

    /// A function's `(argument, value)` pairs in TLC's order of the
    /// arguments; `None` for a value that is not a function.
    #[must_use]
    pub fn function_pairs(&self) -> Option<Vec<(Self, Self)>> {
        match self {
            Self::Tuple(elements) => Some(
                elements
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        (
                            Self::Int(i32::try_from(i + 1).unwrap_or(i32::MAX)),
                            v.clone(),
                        )
                    })
                    .collect(),
            ),
            Self::Record(fields) => Some(
                fields
                    .iter()
                    .map(|(k, v)| (Self::Str(*k), v.clone()))
                    .collect(),
            ),
            Self::Fcn(f) => Some(
                f.domain
                    .iter()
                    .cloned()
                    .zip(f.values.iter().cloned())
                    .collect(),
            ),
            _ => None,
        }
    }
}

/// Sorts `elements` in TLC's order and drops duplicates.
pub(crate) fn normalize(elements: Vec<Value>) -> Result<Vec<Value>, ValueError> {
    let sorted = try_sort(elements, tlc_cmp)?;
    let mut out: Vec<Value> = Vec::with_capacity(sorted.len());
    for v in sorted {
        if let Some(last) = out.last()
            && tlc_eq(last, &v)?
        {
            continue;
        }
        out.push(v);
    }
    Ok(out)
}
