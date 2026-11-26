//! The operators of the standard modules, which TLC implements in Java
//! rather than by their definitions, and so does kripke. A definition of a
//! standard module is recognized by its name and arity wherever it is
//! (SANY copies Naturals' operators into Sequences and FiniteSets).

use kripke_value::{Bump, LazySet, Pairs, Value, Values, cardinality, elements, tlc_eq};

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
    SingletonFn,
    Merge,
    Print,
    PrintT,
    Assert,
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
    TlcSet,
    /// CommunityModules' `AreConnectedIn(m, n, G)`, of `UndirectedGraphs`
    /// when true.
    AreConnectedIn(bool),
    /// CommunityModules' `SimplePath(G)`, of `UndirectedGraphs` when true.
    SimplePath(bool),
    /// CommunityModules' `UndirectedGraphs!ConnectedComponents(G)`.
    ConnectedComponents,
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
            (":>", 2) => Self::SingletonFn,
            ("@@", 2) => Self::Merge,
            ("Print", 2) => Self::Print,
            ("PrintT", 1) => Self::PrintT,
            ("ToString", 1) => Self::ToString,
            ("Assert", 2) => Self::Assert,
            ("Permutations", 1) => Self::Permutations,
            ("SortSeq", 2) => Self::SortSeq,
            ("TLCEval", 1) => Self::TlcEval,
            ("TLCGet", 1) => Self::TlcGet,
            ("TLCSet", 2) => Self::TlcSet,
            ("RandomElement", 1) => Self::RandomElement,
            ("RandomSubset", 2) => Self::RandomSubset,
            _ => Self::Unsupported,
        }
    }
}

fn int(v: &Value<'_>) -> Result<i32, String> {
    match v {
        Value::Int(n) => Ok(*n),
        other => Err(format!("expected an integer, found a {}", other.kind())),
    }
}

fn seq<'v>(v: &Value<'v>) -> Result<&'v [Value<'v>], String> {
    match *v {
        Value::Tuple(items) => Ok(items),
        other => Err(format!("expected a sequence, found a {}", other.kind())),
    }
}

fn overflow<T>(r: Option<T>, what: &str) -> Result<T, String> {
    r.ok_or_else(|| format!("integer overflow in {what} (TLC's integers are 32-bit)"))
}

fn length(n: usize) -> Result<Value<'static>, String> {
    i32::try_from(n)
        .map(Value::Int)
        .map_err(|_| "length past TLC's 32-bit integers".to_owned())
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
/// given what `Print` and `PrintT` print; results are made in `arena`.
pub(crate) fn apply<'v>(
    op: StdOp,
    args: &[Value<'v>],
    arena: &'v Bump,
    print: &mut dyn FnMut(&[Value<'v>]),
) -> Result<Value<'v>, String> {
    let a = |i: usize| args.get(i).ok_or_else(|| "missing argument".to_owned());
    let tuple = |items: &[Value<'v>]| Value::Tuple(arena.alloc_slice_copy(items));
    Ok(match op {
        StdOp::Plus => Value::Int(overflow(int(a(0)?)?.checked_add(int(a(1)?)?), "+")?),
        StdOp::Minus => Value::Int(overflow(int(a(0)?)?.checked_sub(int(a(1)?)?), "-")?),
        StdOp::Times => Value::Int(overflow(int(a(0)?)?.checked_mul(int(a(1)?)?), "*")?),
        StdOp::Exp => {
            let (base, exp) = (int(a(0)?)?, int(a(1)?)?);
            // TLC's `Integers.Exp`: an error, not 1.
            if base == 0 && exp == 0 {
                return Err("0^0 is undefined".to_owned());
            }
            let exp = u32::try_from(exp).map_err(|_| format!("negative exponent {exp} in ^"))?;
            Value::Int(overflow(base.checked_pow(exp), "^")?)
        }
        StdOp::Lt => Value::Bool(int(a(0)?)? < int(a(1)?)?),
        StdOp::Gt => Value::Bool(int(a(0)?)? > int(a(1)?)?),
        StdOp::Leq => Value::Bool(int(a(0)?)? <= int(a(1)?)?),
        StdOp::Geq => Value::Bool(int(a(0)?)? >= int(a(1)?)?),
        StdOp::Mod => {
            let (x, y) = (int(a(0)?)?, int(a(1)?)?);
            if y <= 0 {
                return Err(format!(
                    "the second argument of % should be a positive number, but is {y}"
                ));
            }
            Value::Int(x.rem_euclid(y))
        }
        StdOp::Div => {
            let (x, y) = (int(a(0)?)?, int(a(1)?)?);
            if y == 0 {
                return Err("division by zero in \\div".to_owned());
            }
            Value::Int(overflow(floor_div(x, y), "\\div")?)
        }
        StdOp::Range => Value::Interval(int(a(0)?)?, int(a(1)?)?),
        StdOp::Nat => Value::lazy(LazySet::Nat, arena),
        StdOp::Int => Value::lazy(LazySet::Int, arena),
        StdOp::Neg => Value::Int(overflow(int(a(0)?)?.checked_neg(), "-")?),
        StdOp::Seq => Value::lazy(LazySet::Seq(*a(0)?), arena),
        StdOp::Len => length(seq(a(0)?)?.len())?,
        StdOp::Concat => {
            let (x, y) = (seq(a(0)?)?, seq(a(1)?)?);
            let mut items = Values::with_capacity_in(x.len() + y.len(), arena);
            items.extend_from_slice(x);
            items.extend_from_slice(y);
            Value::tuple(items)
        }
        StdOp::Append => {
            let x = seq(a(0)?)?;
            let mut items = Values::with_capacity_in(x.len() + 1, arena);
            items.extend_from_slice(x);
            items.push(*a(1)?);
            Value::tuple(items)
        }
        StdOp::Head => seq(a(0)?)?
            .first()
            .copied()
            .ok_or_else(|| "Head of the empty sequence".to_owned())?,
        StdOp::Tail => {
            let items = seq(a(0)?)?;
            if items.is_empty() {
                return Err("Tail of the empty sequence".to_owned());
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
                if m < 1 || i64::from(n) > len {
                    return Err(format!("SubSeq({m}, {n}) of a sequence of length {len}"));
                }
                let (lo, hi) = (
                    usize::try_from(m - 1).unwrap_or(0),
                    usize::try_from(n).unwrap_or(0),
                );
                tuple(&items[lo..hi])
            }
        }
        StdOp::IsFiniteSet => Value::Bool(cardinality(a(0)?).is_ok_and(|n| n.is_some())),
        StdOp::Cardinality => {
            let n = cardinality(a(0)?)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("Cardinality of a {}", a(0).map_or("value", Value::kind)))?;
            length(usize::try_from(n).unwrap_or(usize::MAX))?
        }
        StdOp::SingletonFn => {
            let mut pairs = Pairs::with_capacity_in(1, arena);
            pairs.push((*a(0)?, *a(1)?));
            Value::function(pairs).map_err(|e| e.to_string())?
        }
        StdOp::Merge => {
            let (f, g) = (a(0)?, a(1)?);
            let (Some(first), Some(more)) = (f.pairs(), g.pairs()) else {
                return Err("@@ of values that are not functions".to_owned());
            };
            let mut pairs = Pairs::from_iter_in(first, arena);
            for (k, v) in more {
                let mut present = false;
                for (existing, _) in pairs.iter() {
                    if tlc_eq(existing, &k, arena).map_err(|e| e.to_string())? {
                        present = true;
                        break;
                    }
                }
                if !present {
                    pairs.push((k, v));
                }
            }
            Value::function(pairs).map_err(|e| e.to_string())?
        }
        StdOp::Print => {
            print(&[*a(0)?, *a(1)?]);
            *a(1)?
        }
        StdOp::PrintT => {
            print(&[*a(0)?]);
            Value::TRUE
        }
        StdOp::TlcEval => *a(0)?,
        StdOp::Permutations => {
            let items = elements(a(0)?, arena).map_err(|e| e.to_string())?;
            let mut perms = Values::new_in(arena);
            permute(items, &mut (0..items.len()).collect(), 0, &mut perms)?;
            Value::set(perms).map_err(|e| e.to_string())?
        }
        StdOp::Assert
        | StdOp::SelectSeq
        | StdOp::SortSeq
        | StdOp::TlcGet
        | StdOp::ToString
        | StdOp::TlcSet
        | StdOp::RandomElement
        | StdOp::RandomSubset
        | StdOp::IoEnv
        | StdOp::AreConnectedIn(_)
        | StdOp::SimplePath(_)
        | StdOp::ConnectedComponents
        | StdOp::Unsupported => {
            return Err("internal: operator needs the evaluator".to_owned());
        }
    })
}

/// Every permutation of `items` as a function, by swapping in turn.
fn permute<'v>(
    items: &[Value<'v>],
    order: &mut Vec<usize>,
    k: usize,
    out: &mut Values<'v>,
) -> Result<(), String> {
    if k == order.len() {
        let mut pairs = Pairs::with_capacity_in(items.len(), out.bump());
        pairs.extend(items.iter().copied().zip(order.iter().map(|&i| items[i])));
        out.push(Value::function(pairs).map_err(|e| e.to_string())?);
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
