//! The value type and its constructors.
//!
//! A value is `Copy`: scalars inline, and sets, tuples, records, functions
//! and described sets as references into an arena (DESIGN.md, "Values in
//! arenas"). Nothing is counted or dropped; an arena frees its values
//! together.
//!
//! Constructors normalize, so that equal values have one representation:
//! a set is sorted in TLC's order without duplicates; a function whose
//! domain is empty or `1..n` is a tuple; a function whose domain is all
//! strings is a record with fields in symbol order. Equality and order
//! (`crate::order`) and the encoding fingerprints hash (`crate::encode`)
//! rely on it.

use std::fmt;

use bumpalo::Bump;
use bumpalo::collections::Vec as BumpVec;

use crate::arena::Arena;
use crate::error::ValueError;
use crate::order::{tlc_cmp, tlc_eq, try_sort};
use crate::symbol::{Symbol, Symbols, model_type};

/// Values being gathered in an arena, for a constructor.
pub type Values<'v> = BumpVec<'v, Value<'v>>;

/// A record's fields being gathered in an arena.
pub type Fields<'v> = BumpVec<'v, (Symbol, Value<'v>)>;

/// A function's `(argument, value)` pairs being gathered in an arena.
pub type Pairs<'v> = BumpVec<'v, (Value<'v>, Value<'v>)>;

/// A function that is neither a tuple nor a record: its domain sorted in
/// TLC's order without duplicates, and the value at each.
#[derive(Debug, Clone, Copy)]
pub struct Fcn<'v> {
    /// The domain, normalized.
    pub domain: &'v [Value<'v>],
    /// The value at each element of the domain, in the same order.
    pub values: &'v [Value<'v>],
}

/// A set kept as a description rather than its elements: infinite, or
/// finite but too large to list until something asks for its elements.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum LazySet<'v> {
    /// `Nat`.
    Nat,
    /// `Int`.
    Int,
    /// `STRING`.
    Strings,
    /// `Seq(S)`: the finite sequences of elements of `S`.
    Seq(Value<'v>),
    /// `SUBSET S`.
    Subset(Value<'v>),
    /// `[S -> T]`.
    Functions {
        /// The domain `S`.
        domain: Value<'v>,
        /// The range `T`.
        range: Value<'v>,
    },
    /// `[f1 : S1, f2 : S2]`, fields in symbol order.
    Records(&'v [(Symbol, Value<'v>)]),
    /// `S1 \X S2 \X ...`.
    Product(&'v [Value<'v>]),
    /// `S \cup T`, kept as a description when either is infinite.
    Cup(Value<'v>, Value<'v>),
    /// `S \cap T`, kept as a description when either is infinite.
    Cap(Value<'v>, Value<'v>),
    /// `S \ T`, kept as a description when either is infinite.
    Diff(Value<'v>, Value<'v>),
    /// `UNION S`, kept as a description when a set of `S` is infinite.
    Union(Value<'v>),
    /// `kSubset(k, S)` of the CommunityModules' `FiniteSetsExt`: the
    /// subsets of `S` with `k` elements. TLC's Java override lists them
    /// in an order of its own, which its quantifiers and `CHOOSE` follow
    /// ([`crate::elements_in_tlc_order`]), and refuses a `k` outside `0..|S|` only when
    /// they are listed or counted.
    KSubset {
        /// The number of elements of each subset.
        k: i32,
        /// The set `S`.
        base: Value<'v>,
    },
    /// `{x \in S : P}` over a set `S` that is a description itself, as
    /// TLC's `SetPredValue`: membership is `S`'s and `P`'s, the elements
    /// listed only when something asks for them.
    Filter {
        /// The set filtered.
        domain: Value<'v>,
        /// The predicate, which only the evaluator can test.
        test: &'v (dyn FilterTest + 'v),
    },
    /// A filter over an infinite set copied out of the evaluation that
    /// made it ([`Value::copied`]): every use of it is an error.
    Unkept,
}

/// A set filter's predicate, which the evaluator makes and tests.
pub trait FilterTest: fmt::Debug + Send + Sync {
    /// Whether `element` satisfies the predicate, what evaluating it makes
    /// made in `arena`, which lives no longer than the predicate.
    ///
    /// # Errors
    ///
    /// [`ValueError::Filter`] with the evaluator's message.
    fn holds<'x>(&self, element: &Value<'x>, arena: &'x Bump) -> Result<bool, ValueError>
    where
        Self: 'x;
}

/// A TLA+ value as TLC computes it, its parts in an arena that lives for
/// `'v`.
#[derive(Debug, Clone, Copy)]
pub enum Value<'v> {
    /// `TRUE` or `FALSE`.
    Bool(bool),
    /// An integer; TLC's integers are 32-bit.
    Int(i32),
    /// A string.
    Str(Symbol),
    /// A string made during the search (`ToString`, `\\o`) whose text the
    /// specification never writes: after every [`Value::Str`] in TLC's
    /// order, by its text among its kind. One whose text is a symbol's is
    /// that [`Value::Str`] ([`Value::text`]).
    Text(&'v str),
    /// A model value, with its type if it is typed ([`model_type`]).
    Model {
        /// Its name.
        name: Symbol,
        /// Its type, for a typed model value.
        typ: Option<u8>,
    },
    /// A finite set, normalized.
    Set(&'v [Value<'v>]),
    /// `lo..hi`, empty when `hi < lo`.
    Interval(i32, i32),
    /// A tuple or sequence: a function with domain `1..n`, or the empty
    /// function.
    Tuple(&'v [Value<'v>]),
    /// A record: a function on a set of strings, fields in symbol order.
    /// Empty only as TLC's Java operators make it ([`Value::EMPTY_RECORD`]).
    Record(&'v [(Symbol, Value<'v>)]),
    /// Any other function.
    Fcn(&'v Fcn<'v>),
    /// A set kept as a description.
    Lazy(&'v LazySet<'v>),
    /// A function over a set that cannot be listed (`[n \in Nat |-> e]`),
    /// kept as its body, as TLC's `FcnLambdaValue`.
    Lambda(&'v Lambda<'v>),
}

/// A function over a set that cannot be listed, as TLC's
/// `FcnLambdaValue`: applied by evaluating its body at the argument, with
/// the points `EXCEPT` gave it first. Equality and ordering need its
/// elements and are errors, as in TLC; it is never cached beyond the
/// evaluation that made it ([`Value::holds_filter`]), and copied out of
/// it, every application is an error.
#[derive(Debug, Clone, Copy)]
pub struct Lambda<'v> {
    /// Its domain, a set that cannot be listed.
    pub domain: Value<'v>,
    /// The points `EXCEPT` gave it, the latest first.
    pub excepts: &'v [(Value<'v>, Value<'v>)],
    /// How TLC prints it: `[n \in Nat |-> <expression ...>]`.
    pub shown: &'v str,
    /// The body, which only the evaluator can apply.
    pub body: &'v (dyn LambdaBody + 'v),
}

/// A [`Lambda`]'s body, which the evaluator makes and applies.
pub trait LambdaBody: fmt::Debug + Send + Sync {
    /// The function's value at `arg`, an element of its domain, made in
    /// `arena`, which lives no longer than the body.
    ///
    /// # Errors
    ///
    /// [`ValueError::Filter`] with the evaluator's message, or
    /// [`ValueError::UnkeptFunction`] for a function copied out of the
    /// evaluation that made it.
    fn apply<'x>(&self, arg: &Value<'x>, arena: &'x Bump) -> Result<Value<'x>, ValueError>
    where
        Self: 'x;
}

/// The body of a [`Lambda`] copied out of the evaluation that made it.
#[derive(Debug)]
struct UnkeptBody;

impl LambdaBody for UnkeptBody {
    fn apply<'x>(&self, _: &Value<'x>, _: &'x Bump) -> Result<Value<'x>, ValueError>
    where
        Self: 'x,
    {
        Err(ValueError::UnkeptFunction)
    }
}

static UNKEPT_BODY: UnkeptBody = UnkeptBody;

/// `BOOLEAN`.
pub const BOOLEAN: Value<'static> = Value::Set(&[Value::Bool(false), Value::Bool(true)]);

impl<'v> Value<'v> {
    /// `TRUE`.
    pub const TRUE: Self = Self::Bool(true);
    /// `FALSE`.
    pub const FALSE: Self = Self::Bool(false);
    /// The empty set.
    pub const EMPTY_SET: Self = Self::Set(&[]);
    /// The empty tuple.
    pub const EMPTY_TUPLE: Self = Self::Tuple(&[]);
    /// The empty record, which TLC prints `[]`: what its Java operators give
    /// for a record of no fields (Json's `{}`, the actions of
    /// `TLCGet("stats")`), where every other way to the empty function gives
    /// `<<>>`. It is the empty tuple in all but its printing: equal to it,
    /// in the same place in TLC's order, with the same fingerprint (all
    /// three treat functions alike, whatever their form), and a sequence to
    /// the sequence operators ([`Value::as_seq`]).
    pub const EMPTY_RECORD: Self = Self::Record(&[]);

    /// The string `text`, interned in `symbols`.
    pub fn string(symbols: &mut Symbols, text: &str) -> Self {
        Self::Str(symbols.intern(text))
    }

    /// The string `text` made during the search: its symbol's
    /// [`Value::Str`] when `symbols` has it, else a [`Value::Text`] in
    /// `arena`, so that one string is one value.
    #[must_use]
    pub fn text(text: &str, symbols: &Symbols, arena: &'v Bump) -> Self {
        symbols
            .get(text)
            .map_or_else(|| Self::Text(arena.alloc_str(text)), Self::Str)
    }

    /// A string's text, of either kind.
    #[must_use]
    pub fn as_text<'s>(&self, symbols: &'s Symbols) -> Option<&'s str>
    where
        'v: 's,
    {
        match self {
            Self::Str(s) => Some(symbols.text(*s)),
            Self::Text(t) => Some(t),
            _ => None,
        }
    }

    /// The model value `name`, interned in `symbols`.
    pub fn model(symbols: &mut Symbols, name: &str) -> Self {
        Self::Model {
            name: symbols.intern(name),
            typ: model_type(name),
        }
    }

    /// The set of `elements`, normalized in place.
    ///
    /// # Errors
    ///
    /// [`ValueError::Incomparable`] when two elements cannot be compared,
    /// as TLC cannot build `{1, "a"}`.
    pub fn set(mut elements: Values<'v>) -> Result<Self, ValueError> {
        let arena = elements.bump();
        let n = normalize(&mut elements, arena)?;
        elements.truncate(n);
        Ok(Self::Set(elements.into_bump_slice()))
    }

    /// The tuple `<<elements>>`.
    #[must_use]
    pub fn tuple(elements: Values<'v>) -> Self {
        Self::Tuple(elements.into_bump_slice())
    }

    /// The record of `fields`.
    ///
    /// # Errors
    ///
    /// [`ValueError::DuplicateField`] for a field given twice.
    pub fn record(mut fields: Fields<'v>) -> Result<Self, ValueError> {
        if fields.is_empty() {
            return Ok(Self::EMPTY_RECORD);
        }
        try_sort(&mut fields, |a, b| Ok::<_, ValueError>(a.0.cmp(&b.0)))?;
        if fields.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(ValueError::DuplicateField);
        }
        Ok(Self::Record(fields.into_bump_slice()))
    }

    /// The function mapping each `(argument, value)` pair, normalized to a
    /// tuple or record when its domain makes it one.
    ///
    /// # Errors
    ///
    /// [`ValueError::Incomparable`] when two arguments cannot be compared,
    /// and [`ValueError::DuplicateArgument`] for an argument given twice.
    pub fn function(mut pairs: Pairs<'v>) -> Result<Self, ValueError> {
        let arena = pairs.bump();
        try_sort(&mut pairs, |a, b| tlc_cmp(&a.0, &b.0, arena))?;
        for w in pairs.windows(2) {
            if tlc_eq(&w[0].0, &w[1].0, arena)? {
                return Err(ValueError::DuplicateArgument);
            }
        }
        Ok(Self::function_sorted(&pairs, arena))
    }

    /// The function of `(argument, value)` pairs whose arguments are
    /// already in TLC's order and distinct, as [`Value::function`] gives
    /// it without sorting: a function built from a quantifier's bindings
    /// over normalized sets. Pairs out of order give a value that compares
    /// wrongly; [`Value::function`] is the constructor for any others.
    #[must_use]
    pub fn function_sorted(sorted: &[(Self, Self)], arena: &'v Bump) -> Self {
        if sorted
            .iter()
            .enumerate()
            .all(|(i, (k, _))| matches!(k, Self::Int(n) if i64::from(*n) == i as i64 + 1))
        {
            return Self::Tuple(arena.alloc_slice_fill_iter(sorted.iter().map(|&(_, v)| v)));
        }
        if sorted.iter().all(|(k, _)| matches!(k, Self::Str(_))) {
            let mut fields = Fields::with_capacity_in(sorted.len(), arena);
            for &(k, v) in sorted {
                if let Self::Str(name) = k {
                    fields.push((name, v));
                }
            }
            return Self::Record(fields.into_bump_slice());
        }
        Self::Fcn(arena.alloc(Fcn {
            domain: arena.alloc_slice_fill_iter(sorted.iter().map(|&(k, _)| k)),
            values: arena.alloc_slice_fill_iter(sorted.iter().map(|&(_, v)| v)),
        }))
    }

    /// A lazy set.
    #[must_use]
    pub fn lazy(set: LazySet<'v>, arena: &'v Bump) -> Self {
        Self::Lazy(arena.alloc(set))
    }

    /// The kind of value, as TLC's error messages name it.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Bool(_) => "boolean",
            Self::Int(_) => "integer",
            Self::Str(_) | Self::Text(_) => "string",
            Self::Model { .. } => "model value",
            Self::Set(_) | Self::Interval(..) | Self::Lazy(_) => "set",
            Self::Tuple(_) => "tuple",
            Self::Record(_) => "record",
            Self::Fcn(_) | Self::Lambda(_) => "function",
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
        matches!(
            self,
            Self::Tuple(_) | Self::Record(_) | Self::Fcn(_) | Self::Lambda(_)
        )
    }

    /// A function's `(argument, value)` pairs in TLC's order of the
    /// arguments, read in place: a tuple's and a record's arguments are
    /// made on the fly. `None` for a value that is not a function.
    #[must_use]
    pub fn pairs(&self) -> Option<PairsIter<'v>> {
        Some(PairsIter(match *self {
            Self::Tuple(items) => PairsInner::Tuple(items.iter().enumerate()),
            Self::Record(fields) => PairsInner::Record(fields.iter()),
            Self::Fcn(f) => PairsInner::Fcn(f.domain.iter().zip(f.values.iter())),
            _ => return None,
        }))
    }

    /// Whether two values are the same value by identity: equal scalars,
    /// or the same set, function, record or tuple in an arena. Cheap, and
    /// never true of values that differ; `false` does not mean they
    /// differ. A successor that leaves a variable unchanged holds its
    /// parent's value itself, which this tells without comparing.
    #[must_use]
    pub fn same(a: &Value<'_>, b: &Value<'_>) -> bool {
        fn at<T, U>(x: &[T], y: &[U]) -> bool {
            x.len() == y.len() && x.as_ptr().cast::<u8>() == y.as_ptr().cast::<u8>()
        }
        fn one<T, U>(x: &T, y: &U) -> bool {
            std::ptr::from_ref(x).cast::<u8>() == std::ptr::from_ref(y).cast::<u8>()
        }
        match (a, b) {
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Int(x), Value::Int(y)) => x == y,
            (Value::Str(x), Value::Str(y)) => x == y,
            (Value::Text(x), Value::Text(y)) => x == y,
            (Value::Model { name: x, .. }, Value::Model { name: y, .. }) => x == y,
            (Value::Interval(a1, b1), Value::Interval(a2, b2)) => a1 == a2 && b1 == b2,
            (Value::Set(x), Value::Set(y)) | (Value::Tuple(x), Value::Tuple(y)) => at(x, y),
            (Value::Record(x), Value::Record(y)) => at(x, y),
            (Value::Fcn(x), Value::Fcn(y)) => one(*x, *y),
            (Value::Lazy(x), Value::Lazy(y)) => one(*x, *y),
            _ => false,
        }
    }

    /// A sequence's elements: a tuple's, or none for the empty record.
    /// `None` for a value that is not a sequence in this form.
    #[must_use]
    pub fn as_seq(&self) -> Option<&'v [Value<'v>]> {
        match *self {
            Self::Tuple(items) => Some(items),
            Self::Record([]) => Some(&[]),
            _ => None,
        }
    }

    /// The number of arguments of a function; `None` for a value that is
    /// not one.
    #[must_use]
    pub fn function_len(&self) -> Option<usize> {
        match self {
            Self::Tuple(items) => Some(items.len()),
            Self::Record(fields) => Some(fields.len()),
            Self::Fcn(f) => Some(f.domain.len()),
            _ => None,
        }
    }

    /// Whether a set filter's predicate ([`LazySet::Filter`]) or a
    /// function's body ([`Value::Lambda`]) is in it, which only the
    /// evaluation that made it can test or apply.
    #[must_use]
    pub fn holds_filter(&self) -> bool {
        match self {
            Self::Lambda(_) => true,
            Self::Set(items) | Self::Tuple(items) => items.iter().any(Self::holds_filter),
            Self::Record(fields) => fields.iter().any(|(_, v)| v.holds_filter()),
            Self::Fcn(f) => f
                .domain
                .iter()
                .chain(f.values.iter())
                .any(Self::holds_filter),
            Self::Lazy(lazy) => match lazy {
                LazySet::Filter { .. } => true,
                LazySet::Seq(s)
                | LazySet::Subset(s)
                | LazySet::Union(s)
                | LazySet::KSubset { base: s, .. } => s.holds_filter(),
                LazySet::Functions { domain, range } => {
                    domain.holds_filter() || range.holds_filter()
                }
                LazySet::Records(fields) => fields.iter().any(|(_, v)| v.holds_filter()),
                LazySet::Product(sets) => sets.iter().any(Self::holds_filter),
                LazySet::Cup(a, b) | LazySet::Cap(a, b) | LazySet::Diff(a, b) => {
                    a.holds_filter() || b.holds_filter()
                }
                LazySet::Nat | LazySet::Int | LazySet::Strings | LazySet::Unkept => false,
            },
            _ => false,
        }
    }

    /// The value with its parts copied into `to`, for a value that must
    /// outlive the arena it was made in. Parts that are the very parts of
    /// `like` ([`Value::same`]), a value already in `to`, are taken from
    /// it rather than copied: a successor's variable shares most of its
    /// parent's value, which then shares it in `to` too.
    #[must_use]
    pub fn copied<'t, A: Arena<'t>>(&self, to: &A, like: Option<Value<'t>>) -> Value<'t> {
        if let Some(l) = like
            && Self::same(self, &l)
        {
            return l;
        }
        match *self {
            Self::Bool(b) => Value::Bool(b),
            Self::Int(n) => Value::Int(n),
            Self::Str(s) => Value::Str(s),
            Self::Text(t) => Value::Text(to.text(t)),
            Self::Model { name, typ } => Value::Model { name, typ },
            Self::Interval(lo, hi) => Value::Interval(lo, hi),
            Self::Set(items) => {
                let like = match like {
                    Some(Value::Set(l)) => l,
                    _ => &[],
                };
                Value::Set(copied_items(items, like, to))
            }
            Self::Tuple(items) => {
                let like = match like {
                    Some(Value::Tuple(l)) => l,
                    _ => &[],
                };
                Value::Tuple(copied_items(items, like, to))
            }
            Self::Record(fields) => {
                let like = match like {
                    Some(Value::Record(l)) => l,
                    _ => &[],
                };
                let out: Vec<(Symbol, Value<'t>)> = fields
                    .iter()
                    .enumerate()
                    .map(|(i, (n, v))| {
                        let hint = like.get(i).filter(|(m, _)| m == n).map(|&(_, l)| l);
                        (*n, v.copied(to, hint))
                    })
                    .collect();
                Value::Record(to.fields(&out))
            }
            Self::Fcn(f) => {
                let (ld, lv) = match like {
                    Some(Value::Fcn(l)) => (l.domain, l.values),
                    _ => (&[][..], &[][..]),
                };
                Value::Fcn(to.fcn(Fcn {
                    domain: copied_items(f.domain, ld, to),
                    values: copied_items(f.values, lv, to),
                }))
            }
            Self::Lazy(lazy) => Value::Lazy(to.lazy(match *lazy {
                LazySet::Nat => LazySet::Nat,
                LazySet::Int => LazySet::Int,
                LazySet::Strings => LazySet::Strings,
                LazySet::Seq(s) => LazySet::Seq(s.copied(to, None)),
                LazySet::Subset(s) => LazySet::Subset(s.copied(to, None)),
                LazySet::Functions { domain, range } => LazySet::Functions {
                    domain: domain.copied(to, None),
                    range: range.copied(to, None),
                },
                LazySet::Records(fields) => {
                    let out: Vec<(Symbol, Value<'t>)> = fields
                        .iter()
                        .map(|(n, s)| (*n, s.copied(to, None)))
                        .collect();
                    LazySet::Records(to.fields(&out))
                }
                LazySet::Product(sets) => LazySet::Product(copied_items(sets, &[], to)),
                LazySet::Cup(a, b) => LazySet::Cup(a.copied(to, None), b.copied(to, None)),
                LazySet::Cap(a, b) => LazySet::Cap(a.copied(to, None), b.copied(to, None)),
                LazySet::Diff(a, b) => LazySet::Diff(a.copied(to, None), b.copied(to, None)),
                LazySet::Union(s) => LazySet::Union(s.copied(to, None)),
                LazySet::KSubset { k, base } => LazySet::KSubset {
                    k,
                    base: base.copied(to, None),
                },
                // The predicate lives in the arena it was made in: the
                // elements are kept instead, when they can be listed.
                LazySet::Filter { .. } => {
                    let scratch = Bump::new();
                    return match crate::set::enumerate(lazy, &scratch) {
                        Ok(items) => Value::Set(copied_items(items, &[], to)),
                        Err(_) => Value::Lazy(to.lazy(LazySet::Unkept)),
                    };
                }
                LazySet::Unkept => LazySet::Unkept,
            })),
            // The body lives in the arena it was made in.
            Self::Lambda(l) => {
                let excepts: Vec<(Value<'t>, Value<'t>)> = l
                    .excepts
                    .iter()
                    .map(|(k, v)| (k.copied(to, None), v.copied(to, None)))
                    .collect();
                Value::Lambda(to.lambda(Lambda {
                    domain: l.domain.copied(to, None),
                    excepts: to.pairs(&excepts),
                    shown: to.text(l.shown),
                    body: &UNKEPT_BODY,
                }))
            }
        }
    }
}

/// `items` copied into `to`, each taken from `like` where it is the very
/// value there: at the same place, or one place off (an element inserted
/// into or removed from a set before it). An element that is not, but has
/// a counterpart of the same kind at the same place, is copied with that
/// as its own hint.
fn copied_items<'t, A: Arena<'t>>(
    items: &[Value<'_>],
    like: &'t [Value<'t>],
    to: &A,
) -> &'t [Value<'t>] {
    if items.len() == like.len() && items.iter().zip(like).all(|(v, l)| Value::same(v, l)) {
        return like;
    }
    let mut out = Vec::with_capacity(items.len());
    let mut j = 0;
    for v in items {
        let found = (j..like.len().min(j + 2)).find(|&k| Value::same(v, &like[k]));
        match found {
            Some(k) => {
                out.push(like[k]);
                j = k + 1;
            }
            None => {
                out.push(v.copied(to, like.get(j).copied()));
                j += 1;
            }
        }
    }
    to.values(&out)
}

/// A function's pairs, read in place ([`Value::pairs`]).
#[derive(Debug, Clone)]
pub struct PairsIter<'v>(PairsInner<'v>);

#[derive(Debug, Clone)]
enum PairsInner<'v> {
    Tuple(std::iter::Enumerate<std::slice::Iter<'v, Value<'v>>>),
    Record(std::slice::Iter<'v, (Symbol, Value<'v>)>),
    Fcn(std::iter::Zip<std::slice::Iter<'v, Value<'v>>, std::slice::Iter<'v, Value<'v>>>),
}

impl<'v> Iterator for PairsIter<'v> {
    type Item = (Value<'v>, Value<'v>);

    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.0 {
            PairsInner::Tuple(it) => it
                .next()
                .map(|(i, v)| (Value::Int(i32::try_from(i + 1).unwrap_or(i32::MAX)), *v)),
            PairsInner::Record(it) => it.next().map(|(n, v)| (Value::Str(*n), *v)),
            PairsInner::Fcn(it) => it.next().map(|(k, v)| (*k, *v)),
        }
    }
}

/// Sorts `elements` in TLC's order and moves the distinct ones to the
/// front; how many there are.
pub(crate) fn normalize<'v>(
    elements: &mut [Value<'v>],
    arena: &'v Bump,
) -> Result<usize, ValueError> {
    try_sort(elements, |a, b| tlc_cmp(a, b, arena))?;
    let mut n = 0;
    for i in 0..elements.len() {
        if n > 0 && tlc_eq(&elements[n - 1], &elements[i], arena)? {
            continue;
        }
        elements[n] = elements[i];
        n += 1;
    }
    Ok(n)
}
