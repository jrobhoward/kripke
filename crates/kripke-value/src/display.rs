//! Values printed as TLC prints them in states and traces: sets
//! `{a, b}`, intervals `1..3`, tuples `<<a, b>>`, records
//! `[a |-> 1, b |-> 2]`, other functions `(1 :> a @@ 2 :> b)`, strings in
//! quotes, model values bare.

use std::fmt::{self, Display, Formatter};

use bumpalo::Bump;

use crate::error::ValueError;
use crate::set::{cardinality, elements, elements_in_tlc_order, enumerate};
use crate::symbol::Symbols;
use crate::value::{LazySet, Value};

/// A value to print, with the symbols its strings come from.
#[derive(Debug, Clone, Copy)]
pub struct Shown<'a> {
    value: Value<'a>,
    symbols: &'a Symbols,
}

impl<'v> Value<'v> {
    /// The value as TLC prints it.
    #[must_use]
    pub fn show<'a>(&self, symbols: &'a Symbols) -> Shown<'a>
    where
        'v: 'a,
    {
        Shown {
            value: *self,
            symbols,
        }
    }

    /// Whether TLC prints the value (`Print`, `PrintT`, `ToString`)
    /// rather than failing: it lists a union, intersection, difference,
    /// `UNION` or filter, and counts a `SUBSET`, `kSubset`, set of
    /// functions, records or tuples to decide whether to list it, at any
    /// depth of the value.
    ///
    /// # Errors
    ///
    /// The error listing or counting meets, in kripke's words:
    /// [`ValueError::Infinite`] for a set over an infinite one (where TLC
    /// says it is not enumerable, or cannot count the elements of `Nat`),
    /// [`ValueError::TooLarge`] for one listed past kripke's limit, which
    /// TLC goes through however long that takes.
    pub fn printable(&self) -> Result<(), ValueError> {
        printable(self, &Bump::new())
    }
}

/// [`Value::printable`] in `arena`.
fn printable<'v>(value: &Value<'v>, arena: &'v Bump) -> Result<(), ValueError> {
    let all = |items: &[Value<'v>]| items.iter().try_for_each(|v| printable(v, arena));
    match value {
        Value::Set(items) | Value::Tuple(items) => all(items),
        Value::Record(fields) => fields.iter().try_for_each(|(_, v)| printable(v, arena)),
        Value::Fcn(fcn) => {
            all(fcn.domain)?;
            all(fcn.values)
        }
        Value::Lazy(lazy) => match listed(value, lazy, arena)? {
            Some(items) => all(items),
            // Printed as written: its parts are printed.
            None => match lazy {
                LazySet::Seq(set) | LazySet::Subset(set) | LazySet::KSubset { base: set, .. } => {
                    printable(set, arena)
                }
                LazySet::Functions { domain, range } => {
                    printable(domain, arena)?;
                    printable(range, arena)
                }
                LazySet::Records(fields) => {
                    fields.iter().try_for_each(|(_, set)| printable(set, arena))
                }
                LazySet::Product(sets) => all(sets),
                _ => Ok(()),
            },
        },
        _ => Ok(()),
    }
}

fn list<'a>(
    f: &mut Formatter<'_>,
    symbols: &Symbols,
    items: impl IntoIterator<Item = &'a Value<'a>>,
    sep: &str,
) -> fmt::Result {
    for (i, v) in items.into_iter().enumerate() {
        if i > 0 {
            f.write_str(sep)?;
        }
        write!(f, "{}", v.show(symbols))?;
    }
    Ok(())
}

/// A string as TLC prints it: quoted, with TLA+'s escapes.
fn string(f: &mut Formatter<'_>, text: &str) -> fmt::Result {
    f.write_str("\"")?;
    for c in text.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            '\t' => f.write_str("\\t")?,
            '\r' => f.write_str("\\r")?,
            '\u{c}' => f.write_str("\\f")?,
            c => write!(f, "{c}")?,
        }
    }
    f.write_str("\"")
}

/// TLC's `enumBound`: a set of functions, records or tuples is printed by
/// its elements only below this many.
const ENUM_BOUND: u64 = 2000;

/// A `SUBSET` or `kSubset` is printed by its elements only when its base
/// has fewer elements than this (probed against TLC 2026.02.28: `SUBSET
/// (1..6)` listed, `SUBSET (1..7)` and `kSubset(2, 1..7)` printed as
/// `SUBSET (1..7)`).
const SUBSET_BOUND: u64 = 7;

/// A lazy set's elements, as TLC prints the set (its `expand`, the
/// default, read from TLC's `toString` of each kind): a union,
/// intersection, difference, `UNION` or filter always; a set of
/// functions, records or tuples when it has fewer than [`ENUM_BOUND`]
/// elements; a `SUBSET` or `kSubset` when its base has fewer than
/// [`SUBSET_BOUND`]; `Ok(None)` to print it as written. An error where
/// TLC's printing fails ([`Value::printable`]).
fn listed<'v>(
    set: &Value<'v>,
    lazy: &LazySet<'v>,
    arena: &'v Bump,
) -> Result<Option<&'v [Value<'v>]>, ValueError> {
    // Whether a count is below `bound`; a set past kripke's limit is
    // printed as written, as TLC prints it, and an infinite one fails.
    let below = |count: Result<Option<u64>, ValueError>, bound: u64| match count {
        Ok(Some(n)) => Ok(n < bound),
        Ok(None) | Err(ValueError::TooLarge(_)) => Ok(false),
        Err(e) => Err(e),
    };
    match lazy {
        // `SUBSET <<>>`: TLC lists the empty tuple as the empty set.
        LazySet::Subset(Value::Tuple([])) => Ok(Some(arena.alloc_slice_copy(&[Value::EMPTY_SET]))),
        // Of another value that is no set: TLC's printing fails listing it
        // (`SUBSET <<1>>`), as listing it fails here.
        LazySet::Subset(base) | LazySet::KSubset { base, .. } if !base.is_set() => {
            elements(base, arena).map(|_| None)
        }
        LazySet::Subset(base) if below(cardinality(base), SUBSET_BOUND)? => {
            elements(set, arena).map(Some)
        }
        // In the order TLC's override lists them.
        LazySet::KSubset { base, .. } if below(cardinality(base), SUBSET_BOUND)? => {
            elements_in_tlc_order(set, arena).map(Some)
        }
        LazySet::Functions { .. } | LazySet::Records(_) | LazySet::Product(_)
            if below(cardinality(set), ENUM_BOUND)? =>
        {
            elements(set, arena).map(Some)
        }
        LazySet::Cup(..)
        | LazySet::Cap(..)
        | LazySet::Diff(..)
        | LazySet::Union(_)
        | LazySet::Filter { .. } => enumerate(lazy, arena).map(Some),
        LazySet::Unkept => Err(ValueError::Unkept),
        _ => Ok(None),
    }
}

/// Whether `text` is a TLA+ name, which TLC prints a record field as:
/// letters, digits and `_`, with a letter among them.
fn is_name(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && text.chars().any(|c| c.is_ascii_alphabetic())
}

impl Display for Shown<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let s = self.symbols;
        match &self.value {
            Value::Bool(true) => f.write_str("TRUE"),
            Value::Bool(false) => f.write_str("FALSE"),
            Value::Int(n) => write!(f, "{n}"),
            Value::Str(sym) => string(f, s.text(*sym)),
            Value::Text(t) => string(f, t),
            Value::Model { name, .. } => f.write_str(s.text(*name)),
            // As TLC prints a `FcnLambdaValue`: its bounds and where its
            // body is written.
            Value::Lambda(l) => f.write_str(l.shown),
            Value::Set(elements) => {
                f.write_str("{")?;
                list(f, s, elements.iter(), ", ")?;
                f.write_str("}")
            }
            // Empty, the empty set, as TLC prints it.
            Value::Interval(lo, hi) if hi < lo => f.write_str("{}"),
            Value::Interval(lo, hi) => write!(f, "{lo}..{hi}"),
            Value::Tuple(elements) => {
                f.write_str("<<")?;
                list(f, s, elements.iter(), ", ")?;
                f.write_str(">>")
            }
            // A function over strings one of which is not a name (`"a b"`,
            // `"12"`): TLC prints it as a function.
            Value::Record(fields) if !fields.iter().all(|(name, _)| is_name(s.text(*name))) => {
                f.write_str("(")?;
                for (i, (name, v)) in fields.iter().enumerate() {
                    if i > 0 {
                        f.write_str(" @@ ")?;
                    }
                    write!(f, "{} :> {}", Value::Str(*name).show(s), v.show(s))?;
                }
                f.write_str(")")
            }
            Value::Record(fields) => {
                f.write_str("[")?;
                for (i, (name, v)) in fields.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{} |-> {}", s.text(*name), v.show(s))?;
                }
                f.write_str("]")
            }
            // A function over strings some made during the search, each a
            // name: a record, as TLC prints it.
            Value::Fcn(fcn)
                if !fcn.domain.is_empty()
                    && fcn.domain.iter().all(|k| {
                        matches!(k, Value::Str(_) | Value::Text(_))
                            && k.as_text(s).is_some_and(is_name)
                    }) =>
            {
                f.write_str("[")?;
                for (i, (k, v)) in fcn.domain.iter().zip(fcn.values.iter()).enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{} |-> {}", k.as_text(s).unwrap_or_default(), v.show(s))?;
                }
                f.write_str("]")
            }
            Value::Fcn(fcn) => {
                f.write_str("(")?;
                for (i, (k, v)) in fcn.domain.iter().zip(fcn.values.iter()).enumerate() {
                    if i > 0 {
                        f.write_str(" @@ ")?;
                    }
                    write!(f, "{} :> {}", k.show(s), v.show(s))?;
                }
                f.write_str(")")
            }
            Value::Lazy(lazy) => {
                let scratch = Bump::new();
                // A value [`Value::printable`] refuses is printed as
                // written where nothing checked it first.
                match listed(&self.value, lazy, &scratch) {
                    Ok(Some(items)) => Value::Set(items).show(s).fmt(f),
                    Ok(None) | Err(_) => self.written(f, lazy),
                }
            }
        }
    }
}

impl Shown<'_> {
    /// A lazy set as written, when TLC does not list it.
    fn written(&self, f: &mut Formatter<'_>, lazy: &LazySet<'_>) -> fmt::Result {
        let s = self.symbols;
        match lazy {
            LazySet::Nat => f.write_str("Nat"),
            LazySet::Int => f.write_str("Int"),
            LazySet::Strings => f.write_str("STRING"),
            LazySet::Seq(set) => write!(f, "Seq({})", set.show(s)),
            // TLC prints a `kSubset` as the `SUBSET` of its base, and an
            // interval there in parentheses.
            LazySet::Subset(set) | LazySet::KSubset { base: set, .. } => match set {
                Value::Interval(lo, hi) if lo <= hi => write!(f, "SUBSET ({lo}..{hi})"),
                _ => write!(f, "SUBSET {}", set.show(s)),
            },
            LazySet::Functions { domain, range } => {
                write!(f, "[{} -> {}]", domain.show(s), range.show(s))
            }
            LazySet::Records(fields) => {
                f.write_str("[")?;
                for (i, (name, set)) in fields.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{}: {}", s.text(*name), set.show(s))?;
                }
                f.write_str("]")
            }
            LazySet::Product(sets) => {
                f.write_str("(")?;
                list(f, s, sets.iter(), " \\X ")?;
                f.write_str(")")
            }
            LazySet::Cup(a, b) => write!(f, "({} \\cup {})", a.show(s), b.show(s)),
            LazySet::Cap(a, b) => write!(f, "({} \\cap {})", a.show(s), b.show(s)),
            LazySet::Diff(a, b) => write!(f, "({} \\ {})", a.show(s), b.show(s)),
            LazySet::Union(set) => write!(f, "UNION {}", set.show(s)),
            LazySet::Filter { domain, .. } => {
                write!(f, "{{x \\in {} : ...}}", domain.show(s))
            }
            LazySet::Unkept => f.write_str("{x \\in ... : ...}"),
        }
    }
}

#[cfg(test)]
#[path = "display_tests.rs"]
mod display_tests;
