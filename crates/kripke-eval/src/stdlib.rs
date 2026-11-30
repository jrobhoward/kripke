//! The operators of the standard modules, which TLC implements in Java
//! rather than by their definitions, and so does kripke. A definition of a
//! standard module is recognized by its name and arity wherever it is
//! (SANY copies Naturals' operators into Sequences and FiniteSets).

use kripke_value::{
    Bump, LazySet, Pairs, Value, ValueError, Values, cardinality, elements, tlc_eq,
};

use crate::community::Cm;
use crate::error::StdError;

/// A standard-module operator kripke evaluates natively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StdOp {
    Plus,
    Minus,
    Times,
    Exp,
    Lt,
    Gt,
    Leq,
    Geq,
    Mod,
    Div,
    Range,
    Nat,
    Int,
    Neg,
    Seq,
    Len,
    Concat,
    Append,
    Head,
    Tail,
    SubSeq,
    SelectSeq,
    IsFiniteSet,
    Cardinality,
    /// Bags' `IsABag(B)`, as TLC's Java override decides it.
    IsABag,
    SingletonFn,
    Merge,
    Print,
    PrintT,
    Assert,
    /// TLCExt's `AssertError(err, exp)`: whether evaluating `exp` fails
    /// with the message `err` (TLC's override).
    AssertError,
    /// TLCExt's `TLCModelValue(str)`: the model value of that name.
    ModelValue,
    Permutations,
    SortSeq,
    TlcEval,
    TlcGet,
    ToString,
    /// `RandomElement(S)`.
    RandomElement,
    /// `RandomSubset(k, S)` of module Randomization.
    RandomSubset,
    /// `IOEnv` of the CommunityModules' IOUtils: the process's environment.
    IoEnv,
    /// `JsonDeserialize(file)` of module Json, or `ndJsonDeserialize` when
    /// true: a file's JSON as a value (TLC's Java override).
    JsonDeserialize(bool),
    /// SequencesExt's `ReplaceAllSubSeqs(r, s, t)`, or `ReplaceFirstSubSeq`
    /// when false: of three strings as TLC's override computes it, of
    /// anything else by the definition.
    ReplaceSubSeq(bool),
    TlcSet,
    /// CommunityModules' `AreConnectedIn(m, n, G)`, of `UndirectedGraphs`
    /// when true.
    AreConnectedIn(bool),
    /// CommunityModules' `SimplePath(G)`, of `UndirectedGraphs` when true.
    SimplePath(bool),
    /// CommunityModules' `UndirectedGraphs!ConnectedComponents(G)`.
    ConnectedComponents,
    /// VectorClocks' `CausalOrder(log, clock, node, domain)`.
    CausalOrder,
    /// A CommunityModules operator TLC overrides in Java.
    Community(Cm),
    /// A standard-module operator kripke does not evaluate (yet).
    Unsupported,
}

impl StdOp {
    pub(crate) fn from_name(name: &str, arity: usize) -> Self {
        match (name, arity) {
            ("+", 2) => Self::Plus,
            ("-", 2) => Self::Minus,
            ("*", 2) => Self::Times,
            ("^", 2) => Self::Exp,
            ("<", 2) => Self::Lt,
            (">", 2) => Self::Gt,
            ("\\leq", 2) => Self::Leq,
            ("\\geq", 2) => Self::Geq,
            ("%", 2) => Self::Mod,
            ("\\div", 2) => Self::Div,
            ("..", 2) => Self::Range,
            ("Nat", 0) => Self::Nat,
            ("Int", 0) => Self::Int,
            ("-.", 1) => Self::Neg,
            ("Seq", 1) => Self::Seq,
            ("Len", 1) => Self::Len,
            ("\\o", 2) => Self::Concat,
            ("Append", 2) => Self::Append,
            ("Head", 1) => Self::Head,
            ("Tail", 1) => Self::Tail,
            ("SubSeq", 3) => Self::SubSeq,
            ("SelectSeq", 2) => Self::SelectSeq,
            ("IsFiniteSet", 1) => Self::IsFiniteSet,
            ("Cardinality", 1) => Self::Cardinality,
            ("IsABag", 1) => Self::IsABag,
            (":>", 2) => Self::SingletonFn,
            ("@@", 2) => Self::Merge,
            ("Print", 2) => Self::Print,
            ("PrintT", 1) => Self::PrintT,
            ("ToString", 1) => Self::ToString,
            ("Assert", 2) => Self::Assert,
            ("AssertError", 2) => Self::AssertError,
            ("TLCModelValue", 1) => Self::ModelValue,
            ("Permutations", 1) => Self::Permutations,
            ("SortSeq", 2) => Self::SortSeq,
            // TLCExt's `TLCNoOp(val)` and `TLCCache(expression, closure)`
            // are their first argument, as `TLCEval(v)` is `v`: TLC's
            // overrides differ only in what they keep.
            ("TLCEval" | "TLCNoOp", 1) | ("TLCCache", 2) => Self::TlcEval,
            ("TLCGet", 1) => Self::TlcGet,
            ("TLCSet", 2) => Self::TlcSet,
            ("RandomElement", 1) => Self::RandomElement,
            ("RandomSubset", 2) => Self::RandomSubset,
            _ => Self::Unsupported,
        }
    }
}

fn int(v: &Value<'_>) -> Result<i32, StdError> {
    match v {
        Value::Int(n) => Ok(*n),
        other => Err(StdError::NotInteger(other.kind())),
    }
}

fn seq<'v>(v: &Value<'v>) -> Result<&'v [Value<'v>], StdError> {
    v.as_seq().ok_or_else(|| StdError::NotSequence(v.kind()))
}

fn overflow<T>(r: Option<T>, what: &'static str) -> Result<T, StdError> {
    r.ok_or(StdError::Overflow(what))
}

fn length(n: usize) -> Result<Value<'static>, StdError> {
    i32::try_from(n)
        .map(Value::Int)
        .map_err(|_| StdError::LengthOverflow)
}

/// Floor division, as TLC's `\div`.
fn floor_div(a: i32, b: i32) -> Option<i32> {
    let q = a.checked_div(b)?;
    if (a % b != 0) && ((a < 0) != (b < 0)) {
        q.checked_sub(1)
    } else {
        Some(q)
    }
}

/// Applies a standard operator whose arguments are all values (every one
/// but `SelectSeq` and `SortSeq`, which take an operator). `print` is
/// given what `Print` and `PrintT` print, and `show` gives a value as TLC
/// prints it, for errors; results are made in `arena`.
pub(crate) fn apply<'v>(
    op: StdOp,
    args: &[Value<'v>],
    arena: &'v Bump,
    print: &mut dyn FnMut(&[Value<'v>]),
    show: &dyn Fn(&Value<'v>) -> String,
) -> Result<Value<'v>, StdError> {
    let a = |i: usize| args.get(i).ok_or(StdError::MissingArgument);
    // The argument of `op` as a sequence, else TLC's error naming it.
    let argument = |v: &Value<'v>, op: &'static str| {
        v.as_seq()
            .ok_or_else(|| StdError::ArgumentNotSequence { op, shown: show(v) })
    };
    let form = |v: &Value<'v>, form: &'static str| {
        v.as_seq().ok_or_else(|| StdError::FormNotSequence {
            form,
            shown: show(v),
        })
    };
    // An operand of a comparison as an integer, else TLC's error naming it.
    let compared = |v: &Value<'v>, which: &'static str, op: &'static str| match *v {
        Value::Int(n) => Ok(n),
        _ => Err(StdError::ComparedNotInteger {
            which,
            op,
            shown: show(v),
        }),
    };
    // `x op y` past 32 bits, as TLC words it.
    let past = |r: Option<i32>, x: i32, op: &str, y: i32| {
        r.ok_or_else(|| StdError::OverflowOf(format!("{x}{op}{y}")))
    };
    let tuple = |items: &[Value<'v>]| Value::Tuple(arena.alloc_slice_copy(items));
    Ok(match op {
        StdOp::Plus => {
            let (x, y) = (int(a(0)?)?, int(a(1)?)?);
            Value::Int(past(x.checked_add(y), x, "+", y)?)
        }
        StdOp::Minus => {
            let (x, y) = (int(a(0)?)?, int(a(1)?)?);
            Value::Int(past(x.checked_sub(y), x, "-", y)?)
        }
        StdOp::Times => {
            let (x, y) = (int(a(0)?)?, int(a(1)?)?);
            Value::Int(past(x.checked_mul(y), x, "*", y)?)
        }
        StdOp::Exp => {
            let (base, exp) = (int(a(0)?)?, int(a(1)?)?);
            // TLC's `Integers.Exp`: an error, not 1.
            if base == 0 && exp == 0 {
                return Err(StdError::ZeroToZero);
            }
            let power = u32::try_from(exp).map_err(|_| StdError::NegativeExponent(exp))?;
            Value::Int(past(base.checked_pow(power), base, "^", exp)?)
        }
        StdOp::Lt => Value::Bool(compared(a(0)?, "first", "<")? < compared(a(1)?, "second", "<")?),
        StdOp::Gt => Value::Bool(compared(a(0)?, "first", ">")? > compared(a(1)?, "second", ">")?),
        StdOp::Leq => {
            Value::Bool(compared(a(0)?, "first", "<=")? <= compared(a(1)?, "second", "<=")?)
        }
        StdOp::Geq => {
            Value::Bool(compared(a(0)?, "first", ">=")? >= compared(a(1)?, "second", ">=")?)
        }
        StdOp::Mod => {
            let (x, y) = (int(a(0)?)?, int(a(1)?)?);
            if y <= 0 {
                return Err(StdError::ModNotPositive(y));
            }
            Value::Int(x.rem_euclid(y))
        }
        StdOp::Div => {
            let (x, y) = (int(a(0)?)?, int(a(1)?)?);
            if y == 0 {
                return Err(StdError::DivisionByZero);
            }
            Value::Int(overflow(floor_div(x, y), "\\div")?)
        }
        StdOp::Range => Value::Interval(int(a(0)?)?, int(a(1)?)?),
        StdOp::Nat => Value::lazy(LazySet::Nat, arena),
        StdOp::Int => Value::lazy(LazySet::Int, arena),
        StdOp::Neg => Value::Int(overflow(int(a(0)?)?.checked_neg(), "-")?),
        StdOp::Seq => Value::lazy(LazySet::Seq(*a(0)?), arena),
        StdOp::Len => length(argument(a(0)?, "Len")?.len())?,
        StdOp::Concat => {
            let (x, y) = (form(a(0)?, "s \\o t")?, form(a(1)?, "t \\o s")?);
            let mut items = Values::with_capacity_in(x.len() + y.len(), arena);
            items.extend_from_slice(x);
            items.extend_from_slice(y);
            Value::tuple(items)
        }
        StdOp::Append => {
            let x = form(a(0)?, "Append(s, v)")?;
            let mut items = Values::with_capacity_in(x.len() + 1, arena);
            items.extend_from_slice(x);
            items.push(*a(1)?);
            Value::tuple(items)
        }
        StdOp::Head => argument(a(0)?, "Head")?
            .first()
            .copied()
            .ok_or(StdError::HeadOfEmpty)?,
        StdOp::Tail => {
            let items = argument(a(0)?, "Tail")?;
            if items.is_empty() {
                return Err(StdError::TailOfEmpty);
            }
            tuple(&items[1..])
        }
        StdOp::SubSeq => {
            let items = seq(a(0)?)?;
            let (m, n) = (int(a(1)?)?, int(a(2)?)?);
            if m > n {
                Value::EMPTY_TUPLE
            } else {
                let len = i64::try_from(items.len()).unwrap_or(i64::MAX);
                let outside = |which, index| StdError::SubSeq {
                    which,
                    shown: a(0).map_or_else(|_| String::new(), show),
                    index,
                };
                if m < 1 || i64::from(m) > len {
                    return Err(outside("second", m));
                }
                if n < 1 || i64::from(n) > len {
                    return Err(outside("third", n));
                }
                let (lo, hi) = (
                    usize::try_from(m - 1).unwrap_or(0),
                    usize::try_from(n).unwrap_or(0),
                );
                tuple(&items[lo..hi])
            }
        }
        // TLC's override: FALSE for a set it cannot count, an error for a
        // value that is no set (an invariant `IsFiniteSet(3)` fails rather
        // than being violated).
        StdOp::IsFiniteSet => {
            let v = a(0)?;
            if !v.is_set() {
                return Err(StdError::IsFiniteSetOf(v.kind(), show(v)));
            }
            Value::Bool(cardinality(v).is_ok_and(|n| n.is_some()))
        }
        // TLC's override (probed on 2026.02.28 and 2026.11.28): a function
        // whose values are all positive integers, and FALSE for anything
        // else, where the module's definition (`B \in [DOMAIN B -> ...]`)
        // fails on a value that is no function or holds no numbers.
        StdOp::IsABag => Value::Bool(a(0)?.pairs().is_some_and(|mut pairs| {
            pairs.all(|(_, count)| matches!(count, Value::Int(n) if n > 0))
        })),
        StdOp::Cardinality => {
            // Of a value that is no set, or a set that cannot be counted:
            // TLC's one message.
            let v = a(0)?;
            let n = match cardinality(v) {
                Ok(Some(n)) => n,
                // A set whose counting fails on its parts: TLC's override
                // fails inside, which it reports as a Java exception.
                Err(e) if v.is_set() && !matches!(e, ValueError::Infinite(_)) => {
                    return Err(StdError::CardinalityFailed(show(v)));
                }
                _ => return Err(StdError::Cardinality(show(v))),
            };
            length(usize::try_from(n).unwrap_or(usize::MAX))?
        }
        StdOp::SingletonFn => {
            let mut pairs = Pairs::with_capacity_in(1, arena);
            pairs.push((*a(0)?, *a(1)?));
            Value::function(pairs)?
        }
        StdOp::Merge => {
            let (f, g) = (a(0)?, a(1)?);
            let (Some(first), Some(more)) = (f.pairs(), g.pairs()) else {
                return Err(StdError::MergeNotFunctions);
            };
            let mut pairs = Pairs::from_iter_in(first, arena);
            for (k, v) in more {
                let mut present = false;
                for (existing, _) in pairs.iter() {
                    if tlc_eq(existing, &k, arena)? {
                        present = true;
                        break;
                    }
                }
                if !present {
                    pairs.push((k, v));
                }
            }
            Value::function(pairs)?
        }
        // Each value checked first, where TLC's printing fails.
        StdOp::Print => {
            let (out, val) = (*a(0)?, *a(1)?);
            out.printable()?;
            val.printable()?;
            print(&[out, val]);
            val
        }
        StdOp::PrintT => {
            let out = *a(0)?;
            out.printable()?;
            print(&[out]);
            Value::TRUE
        }
        StdOp::TlcEval => *a(0)?,
        StdOp::Permutations => {
            let items = elements(a(0)?, arena)?;
            let mut perms = Values::new_in(arena);
            permute(items, &mut (0..items.len()).collect(), 0, &mut perms)?;
            Value::set(perms)?
        }
        StdOp::Assert
        | StdOp::AssertError
        | StdOp::ModelValue
        | StdOp::SelectSeq
        | StdOp::SortSeq
        | StdOp::TlcGet
        | StdOp::ToString
        | StdOp::TlcSet
        | StdOp::RandomElement
        | StdOp::RandomSubset
        | StdOp::IoEnv
        | StdOp::JsonDeserialize(_)
        | StdOp::ReplaceSubSeq(_)
        | StdOp::AreConnectedIn(_)
        | StdOp::SimplePath(_)
        | StdOp::ConnectedComponents
        | StdOp::CausalOrder
        | StdOp::Community(_)
        | StdOp::Unsupported => {
            return Err(StdError::NeedsEvaluator);
        }
    })
}

/// Every permutation of `items` as a function, by swapping in turn.
fn permute<'v>(
    items: &[Value<'v>],
    order: &mut Vec<usize>,
    k: usize,
    out: &mut Values<'v>,
) -> Result<(), StdError> {
    if k == order.len() {
        let mut pairs = Pairs::with_capacity_in(items.len(), out.bump());
        pairs.extend(items.iter().copied().zip(order.iter().map(|&i| items[i])));
        out.push(Value::function(pairs)?);
        return Ok(());
    }
    for i in k..order.len() {
        order.swap(k, i);
        permute(items, order, k + 1, out)?;
        order.swap(k, i);
    }
    Ok(())
}

#[cfg(test)]
#[path = "stdlib_tests.rs"]
mod stdlib_tests;
