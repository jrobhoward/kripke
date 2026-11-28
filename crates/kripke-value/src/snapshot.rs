//! Values written out and read back exactly, for checkpoints.
//!
//! Unlike [`crate::encode`], which gives equal values equal bytes whatever
//! their representation, a snapshot keeps the representation: a set's
//! elements in their stored order, an interval as its bounds, a lazy set
//! as its description, strings and model values by their symbol's index.
//! A value read back is the value written, built without sorting or
//! interning again. Symbols' indices mean something only with the table
//! they were written with, so a snapshot is read only by a run whose
//! table is the same (a checkpoint records digests of the inputs that
//! decide it). Lengths and indices are LEB128; integers are 4 bytes.

use std::cmp::Ordering;

use bumpalo::Bump;

use crate::arena::Arena;
use crate::error::ValueError;
use crate::order::tlc_cmp;
use crate::symbol::{Symbol, Symbols};
use crate::value::{Fcn, LazySet, Value};

const FALSE: u8 = 0;
const TRUE: u8 = 1;
const INT: u8 = 2;
const STR: u8 = 3;
const MODEL: u8 = 4;
const SET: u8 = 5;
const INTERVAL: u8 = 6;
const TUPLE: u8 = 7;
const RECORD: u8 = 8;
const FCN: u8 = 9;
const NAT: u8 = 10;
const INTS: u8 = 11;
const STRINGS: u8 = 12;
const SEQ: u8 = 13;
const SUBSET: u8 = 14;
const FUNCTIONS: u8 = 15;
const RECORDS: u8 = 16;
const PRODUCT: u8 = 17;
const CUP: u8 = 18;
const CAP: u8 = 19;
const DIFF: u8 = 20;
const UNION: u8 = 21;
const UNKEPT: u8 = 22;
const TEXT: u8 = 23;
const KSUBSET: u8 = 24;

/// Appends `n` as LEB128.
pub fn write_len(n: usize, out: &mut Vec<u8>) {
    let mut n = n as u64;
    while n >= 0x80 {
        out.push((n as u8) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

/// Reads a LEB128 length from the front of `input`.
///
/// # Errors
///
/// [`ValueError::Snapshot`] at the end of the input or past 64 bits.
pub fn read_len(input: &mut &[u8]) -> Result<usize, ValueError> {
    let mut n: u64 = 0;
    for shift in (0..64).step_by(7) {
        let b = byte(input)?;
        n |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return usize::try_from(n).map_err(|_| ValueError::Snapshot("a length past usize"));
        }
    }
    Err(ValueError::Snapshot("a length past 64 bits"))
}

fn byte(input: &mut &[u8]) -> Result<u8, ValueError> {
    let (&b, rest) = input
        .split_first()
        .ok_or(ValueError::Snapshot("cut short"))?;
    *input = rest;
    Ok(b)
}

fn int(input: &mut &[u8]) -> Result<i32, ValueError> {
    let (bytes, rest) = input
        .split_first_chunk::<4>()
        .ok_or(ValueError::Snapshot("cut short"))?;
    *input = rest;
    Ok(i32::from_le_bytes(*bytes))
}

fn symbol(input: &mut &[u8], symbols: &Symbols) -> Result<Symbol, ValueError> {
    symbols
        .at(read_len(input)?)
        .ok_or(ValueError::Snapshot("a symbol past the table"))
}

/// Appends `value` to `out`.
pub fn write(value: &Value<'_>, out: &mut Vec<u8>) {
    match value {
        Value::Bool(b) => out.push(if *b { TRUE } else { FALSE }),
        Value::Int(n) => {
            out.push(INT);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::Str(s) => {
            out.push(STR);
            write_len(s.index(), out);
        }
        Value::Text(t) => {
            out.push(TEXT);
            write_len(t.len(), out);
            out.extend_from_slice(t.as_bytes());
        }
        Value::Model { name, typ } => {
            out.push(MODEL);
            write_len(name.index(), out);
            match typ {
                None => out.push(0),
                Some(t) => out.extend_from_slice(&[1, *t]),
            }
        }
        Value::Set(items) => list(SET, items, out),
        Value::Interval(lo, hi) => {
            out.push(INTERVAL);
            out.extend_from_slice(&lo.to_le_bytes());
            out.extend_from_slice(&hi.to_le_bytes());
        }
        Value::Tuple(items) => list(TUPLE, items, out),
        Value::Record(fields) => {
            out.push(RECORD);
            fields_out(fields, out);
        }
        Value::Fcn(f) => {
            out.push(FCN);
            write_len(f.domain.len(), out);
            for (k, v) in f.domain.iter().zip(f.values.iter()) {
                write(k, out);
                write(v, out);
            }
        }
        Value::Lazy(lazy) => match lazy {
            LazySet::Nat => out.push(NAT),
            LazySet::Int => out.push(INTS),
            LazySet::Strings => out.push(STRINGS),
            LazySet::Seq(base) => {
                out.push(SEQ);
                write(base, out);
            }
            LazySet::Subset(base) => {
                out.push(SUBSET);
                write(base, out);
            }
            LazySet::Functions { domain, range } => {
                out.push(FUNCTIONS);
                write(domain, out);
                write(range, out);
            }
            LazySet::Records(fields) => {
                out.push(RECORDS);
                fields_out(fields, out);
            }
            LazySet::Product(items) => list(PRODUCT, items, out),
            LazySet::Cup(a, b) | LazySet::Cap(a, b) | LazySet::Diff(a, b) => {
                out.push(match lazy {
                    LazySet::Cup(..) => CUP,
                    LazySet::Cap(..) => CAP,
                    _ => DIFF,
                });
                write(a, out);
                write(b, out);
            }
            LazySet::Union(set) => {
                out.push(UNION);
                write(set, out);
            }
            LazySet::KSubset { k, base } => {
                out.push(KSUBSET);
                write(&Value::Int(*k), out);
                write(base, out);
            }
            // Written as its elements, which is what it is kept as.
            LazySet::Filter { .. } => {
                let scratch = bumpalo::Bump::new();
                match crate::set::enumerate(lazy, &scratch) {
                    Ok(items) => write(&Value::Set(items), out),
                    Err(_) => out.push(UNKEPT),
                }
            }
            LazySet::Unkept => out.push(UNKEPT),
        },
        // Its body cannot be written: unkept, as a filter that cannot be
        // listed is. A state never holds one, since `encode` refuses it
        // first.
        Value::Lambda(_) => out.push(UNKEPT),
    }
}

fn list(tag: u8, items: &[Value<'_>], out: &mut Vec<u8>) {
    out.push(tag);
    write_len(items.len(), out);
    for v in items {
        write(v, out);
    }
}

fn fields_out(fields: &[(Symbol, Value<'_>)], out: &mut Vec<u8>) {
    write_len(fields.len(), out);
    for (name, v) in fields {
        write_len(name.index(), out);
        write(v, out);
    }
}

/// Reads a value written by [`write()`] from the front of `input`, with the
/// symbol table it was written with, into `to`.
///
/// # Errors
///
/// [`ValueError::Snapshot`] for bytes [`write()`] does not produce: an
/// unknown tag, a symbol past the table, input cut short.
pub fn read<'t, A: Arena<'t>>(
    input: &mut &[u8],
    symbols: &Symbols,
    to: &A,
) -> Result<Value<'t>, ValueError> {
    let lazy = |set: LazySet<'t>| Value::Lazy(to.lazy(set));
    Ok(match byte(input)? {
        FALSE => Value::FALSE,
        TRUE => Value::TRUE,
        INT => Value::Int(int(input)?),
        STR => Value::Str(symbol(input, symbols)?),
        TEXT => {
            let n = read_len(input)?;
            if input.len() < n {
                return Err(ValueError::Snapshot("cut short"));
            }
            let (bytes, rest) = input.split_at(n);
            *input = rest;
            let text = std::str::from_utf8(bytes)
                .map_err(|_| ValueError::Snapshot("a string not UTF-8"))?;
            symbols
                .get(text)
                .map_or_else(|| Value::Text(to.text(text)), Value::Str)
        }
        MODEL => {
            let name = symbol(input, symbols)?;
            let typ = match byte(input)? {
                0 => None,
                1 => Some(byte(input)?),
                _ => return Err(ValueError::Snapshot("a model value's type")),
            };
            Value::Model { name, typ }
        }
        SET => {
            let items = items(input, symbols, to)?;
            in_order(&items)?;
            Value::Set(to.values(&items))
        }
        INTERVAL => Value::Interval(int(input)?, int(input)?),
        TUPLE => Value::Tuple(to.values(&items(input, symbols, to)?)),
        RECORD => {
            let fields = fields_in(input, symbols, to)?;
            fields_in_order(&fields)?;
            Value::Record(to.fields(&fields))
        }
        FCN => {
            let n = read_len(input)?;
            let (mut domain, mut values) = (Vec::new(), Vec::new());
            for _ in 0..n {
                domain.push(read(input, symbols, to)?);
                values.push(read(input, symbols, to)?);
            }
            in_order(&domain)?;
            let tuple = domain
                .iter()
                .enumerate()
                .all(|(i, k)| matches!(k, Value::Int(n) if i64::from(*n) == i as i64 + 1));
            if tuple || domain.iter().all(|k| matches!(k, Value::Str(_))) {
                return Err(ValueError::Snapshot(
                    "a function in a tuple's or a record's form",
                ));
            }
            Value::Fcn(to.fcn(Fcn {
                domain: to.values(&domain),
                values: to.values(&values),
            }))
        }
        NAT => lazy(LazySet::Nat),
        INTS => lazy(LazySet::Int),
        STRINGS => lazy(LazySet::Strings),
        SEQ => lazy(LazySet::Seq(read(input, symbols, to)?)),
        SUBSET => lazy(LazySet::Subset(read(input, symbols, to)?)),
        FUNCTIONS => {
            let domain = read(input, symbols, to)?;
            let range = read(input, symbols, to)?;
            lazy(LazySet::Functions { domain, range })
        }
        RECORDS => {
            let fields = fields_in(input, symbols, to)?;
            fields_in_order(&fields)?;
            lazy(LazySet::Records(to.fields(&fields)))
        }
        PRODUCT => lazy(LazySet::Product(to.values(&items(input, symbols, to)?))),
        UNION => lazy(LazySet::Union(read(input, symbols, to)?)),
        KSUBSET => {
            let Value::Int(k) = read(input, symbols, to)? else {
                return Err(ValueError::Snapshot("kSubset's size not an integer"));
            };
            lazy(LazySet::KSubset {
                k,
                base: read(input, symbols, to)?,
            })
        }
        UNKEPT => lazy(LazySet::Unkept),
        tag @ (CUP | CAP | DIFF) => {
            let a = read(input, symbols, to)?;
            let b = read(input, symbols, to)?;
            lazy(match tag {
                CUP => LazySet::Cup(a, b),
                CAP => LazySet::Cap(a, b),
                _ => LazySet::Diff(a, b),
            })
        }
        _ => return Err(ValueError::Snapshot("an unknown tag")),
    })
}

/// Checks that `items` are in TLC's order without repeats, as a set's
/// elements and a function's domain are written: values read from damaged
/// bytes out of order would compare and be looked up wrongly. Neighbors
/// that hold a described set or a long interval are not compared, since
/// comparing them lists them (`Nat` beside `1..2^30`); for those the
/// file's digest is the check.
fn in_order(items: &[Value<'_>]) -> Result<(), ValueError> {
    if items.len() < 2 {
        return Ok(());
    }
    let scratch = Bump::new();
    for w in items.windows(2) {
        if heavy(&w[0]) || heavy(&w[1]) {
            continue;
        }
        if tlc_cmp(&w[0], &w[1], &scratch).ok() != Some(Ordering::Less) {
            return Err(ValueError::Snapshot("a set or a domain not in TLC's order"));
        }
    }
    Ok(())
}

/// Whether comparing `value` could list a large set: it holds a described
/// set, or an interval of more than 65,536 numbers.
fn heavy(value: &Value<'_>) -> bool {
    match value {
        Value::Lazy(_) | Value::Lambda(_) => true,
        Value::Interval(lo, hi) => i64::from(*hi) - i64::from(*lo) >= 1 << 16,
        Value::Set(items) | Value::Tuple(items) => items.iter().any(heavy),
        Value::Record(fields) => fields.iter().any(|(_, v)| heavy(v)),
        Value::Fcn(f) => f.domain.iter().chain(f.values).any(heavy),
        Value::Bool(_) | Value::Int(_) | Value::Str(_) | Value::Text(_) | Value::Model { .. } => {
            false
        }
    }
}

/// Checks that a record's fields are in their order (by symbol), each once.
fn fields_in_order(fields: &[(Symbol, Value<'_>)]) -> Result<(), ValueError> {
    if fields.windows(2).all(|w| w[0].0 < w[1].0) {
        Ok(())
    } else {
        Err(ValueError::Snapshot("a record's fields out of order"))
    }
}

fn items<'t, A: Arena<'t>>(
    input: &mut &[u8],
    symbols: &Symbols,
    to: &A,
) -> Result<Vec<Value<'t>>, ValueError> {
    let n = read_len(input)?;
    // Not trusting `n` for the allocation: each element is a byte at least.
    let mut out = Vec::with_capacity(n.min(input.len()));
    for _ in 0..n {
        out.push(read(input, symbols, to)?);
    }
    Ok(out)
}

fn fields_in<'t, A: Arena<'t>>(
    input: &mut &[u8],
    symbols: &Symbols,
    to: &A,
) -> Result<Vec<(Symbol, Value<'t>)>, ValueError> {
    let n = read_len(input)?;
    let mut out = Vec::with_capacity(n.min(input.len()));
    for _ in 0..n {
        let name = symbol(input, symbols)?;
        out.push((name, read(input, symbols, to)?));
    }
    Ok(out)
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod snapshot_tests;
