//! The operators of the standard modules, which TLC implements in Java
//! rather than by their definitions, and so does kripke. A definition of a
//! standard module is recognized by its name and arity wherever it is
//! (SANY copies Naturals' operators into Sequences and FiniteSets).

use kripke_value::{LazySet, Value, cardinality, elements, tlc_eq};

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
            ("Assert", 2) => Self::Assert,
            ("Permutations", 1) => Self::Permutations,
            ("SortSeq", 2) => Self::SortSeq,
            ("TLCEval", 1) => Self::TlcEval,
            _ => Self::Unsupported,
        }
    }
}

fn int(v: &Value) -> Result<i32, String> {
    match v {
        Value::Int(n) => Ok(*n),
        other => Err(format!("expected an integer, found a {}", other.kind())),
    }
}

fn seq(v: &Value) -> Result<&[Value], String> {
    match v {
        Value::Tuple(items) => Ok(items),
        other => Err(format!("expected a sequence, found a {}", other.kind())),
    }
}

fn overflow<T>(r: Option<T>, what: &str) -> Result<T, String> {
    r.ok_or_else(|| format!("integer overflow in {what} (TLC's integers are 32-bit)"))
}

fn length(n: usize) -> Result<Value, String> {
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
/// given what `Print` and `PrintT` print.
pub(crate) fn apply(
    op: StdOp,
    args: &[Value],
    print: &mut dyn FnMut(&Value),
) -> Result<Value, String> {
    let a = |i: usize| args.get(i).ok_or_else(|| "missing argument".to_owned());
    Ok(match op {
        StdOp::Plus => Value::Int(overflow(int(a(0)?)?.checked_add(int(a(1)?)?), "+")?),
        StdOp::Minus => Value::Int(overflow(int(a(0)?)?.checked_sub(int(a(1)?)?), "-")?),
        StdOp::Times => Value::Int(overflow(int(a(0)?)?.checked_mul(int(a(1)?)?), "*")?),
        StdOp::Exp => {
            let (base, exp) = (int(a(0)?)?, int(a(1)?)?);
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
        StdOp::Nat => Value::lazy(LazySet::Nat),
        StdOp::Int => Value::lazy(LazySet::Int),
        StdOp::Neg => Value::Int(overflow(int(a(0)?)?.checked_neg(), "-")?),
        StdOp::Seq => Value::lazy(LazySet::Seq(a(0)?.clone())),
        StdOp::Len => length(seq(a(0)?)?.len())?,
        StdOp::Concat => Value::tuple(seq(a(0)?)?.iter().chain(seq(a(1)?)?).cloned().collect()),
        StdOp::Append => {
            let mut items = seq(a(0)?)?.to_vec();
            items.push(a(1)?.clone());
            Value::tuple(items)
        }
        StdOp::Head => seq(a(0)?)?
            .first()
            .cloned()
            .ok_or_else(|| "Head of the empty sequence".to_owned())?,
        StdOp::Tail => {
            let items = seq(a(0)?)?;
            if items.is_empty() {
                return Err("Tail of the empty sequence".to_owned());
            }
            Value::tuple(items[1..].to_vec())
        }
        StdOp::SubSeq => {
            let items = seq(a(0)?)?;
            let (m, n) = (int(a(1)?)?, int(a(2)?)?);
            if m > n {
                Value::tuple(Vec::new())
            } else {
                let len = i64::try_from(items.len()).unwrap_or(i64::MAX);
                if m < 1 || i64::from(n) > len {
                    return Err(format!("SubSeq({m}, {n}) of a sequence of length {len}"));
                }
                let (lo, hi) = (
                    usize::try_from(m - 1).unwrap_or(0),
                    usize::try_from(n).unwrap_or(0),
                );
                Value::tuple(items[lo..hi].to_vec())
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
            Value::function(vec![(a(0)?.clone(), a(1)?.clone())]).map_err(|e| e.to_string())?
        }
        StdOp::Merge => {
            let (f, g) = (a(0)?, a(1)?);
            let (Some(mut pairs), Some(more)) = (f.function_pairs(), g.function_pairs()) else {
                return Err("@@ of values that are not functions".to_owned());
            };
            for (k, v) in more {
                let mut present = false;
                for (existing, _) in &pairs {
                    if tlc_eq(existing, &k).map_err(|e| e.to_string())? {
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
            print(a(0)?);
            a(1)?.clone()
        }
        StdOp::PrintT => {
            print(a(0)?);
            Value::TRUE
        }
        StdOp::TlcEval => a(0)?.clone(),
        StdOp::Permutations => {
            let items = elements(a(0)?).map_err(|e| e.to_string())?.into_owned();
            let mut perms = Vec::new();
            permute(&items, &mut (0..items.len()).collect(), 0, &mut perms)?;
            Value::set(perms).map_err(|e| e.to_string())?
        }
        StdOp::Assert | StdOp::SelectSeq | StdOp::SortSeq | StdOp::Unsupported => {
            return Err("internal: operator needs the evaluator".to_owned());
        }
    })
}

/// Every permutation of `items` as a function, by swapping in turn.
fn permute(
    items: &[Value],
    order: &mut Vec<usize>,
    k: usize,
    out: &mut Vec<Value>,
) -> Result<(), String> {
    if k == order.len() {
        let pairs = items
            .iter()
            .cloned()
            .zip(order.iter().map(|&i| items[i].clone()))
            .collect();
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
