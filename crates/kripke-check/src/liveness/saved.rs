//! The behavior graph as a checkpoint keeps it (`graph-N.bin`): little
//! endian, counts before lists, `u64::MAX` for none.

use std::io;

use super::{Early, Fingerprint, Graph, HashMap, HashSet, Recorded};
use crate::checkpoint::Hashed;

const NO: u64 = u64::MAX;

fn put(out: &mut Vec<u8>, n: u64) {
    out.extend_from_slice(&n.to_le_bytes());
}

fn put_fp(out: &mut Vec<u8>, fp: Fingerprint) {
    out.extend_from_slice(&fp.to_le_bytes());
}

fn put_bits(out: &mut Vec<u8>, bits: &[u64]) {
    put(out, bits.len() as u64);
    for &w in bits {
        put(out, w);
    }
}

/// The graph, in bytes, into `file` a chunk at a time.
///
/// # Errors
///
/// The system's.
pub(crate) fn write(g: &Graph, file: &mut Hashed) -> io::Result<()> {
    let out = file.buf();
    put(out, g.table.len() as u64);
    for bits in &g.table {
        put_bits(file.buf(), bits);
        file.spill()?;
    }
    put(file.buf(), g.steps.len() as u64);
    for (v, s) in g.steps.iter().enumerate() {
        let out = file.buf();
        match s {
            None => put(out, NO),
            Some(steps) => {
                put(out, steps.len() as u64);
                for (i, r) in steps.iter().enumerate() {
                    match r.to() {
                        None => out.push(0),
                        Some(fp) => {
                            out.push(1);
                            put_fp(out, fp);
                        }
                    }
                    put(out, u64::from(r.bits()));
                    put(out, u64::from(super::graph::target_of(&g.targets, v, i)));
                }
            }
        }
        file.spill()?;
    }
    put(file.buf(), g.initial.len() as u64);
    for (fp, bits) in &g.initial {
        put_fp(file.buf(), *fp);
        put_bits(file.buf(), bits);
        file.spill()?;
    }
    put(file.buf(), g.early.len() as u64);
    for e in &g.early {
        let out = file.buf();
        put(out, e.property as u64);
        put(out, e.disjunct as u64);
        let mut pred: Vec<_> = e.pred.iter().collect();
        pred.sort_unstable();
        put(out, pred.len() as u64);
        for (&(s, t), from) in pred {
            put(out, s as u64);
            put(out, t as u64);
            match from {
                None => put(out, NO),
                Some((v, u)) => {
                    put(out, *v as u64);
                    put(out, *u as u64);
                }
            }
        }
        let mut at: Vec<_> = e.at.iter().collect();
        at.sort_unstable();
        put(out, at.len() as u64);
        for (&s, ts) in at {
            put(out, s as u64);
            put(out, ts.len() as u64);
            for &t in ts {
                put(out, t as u64);
            }
        }
        let mut unchecked: Vec<_> = e.unchecked.iter().collect();
        unchecked.sort_unstable();
        put(out, unchecked.len() as u64);
        for &(s, t) in unchecked {
            put(out, s as u64);
            put(out, t as u64);
        }
        file.spill()?;
    }
    Ok(())
}

struct Input<'a>(&'a [u8]);

impl Input<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Some(head)
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn usize(&mut self) -> Option<usize> {
        usize::try_from(self.u64()?).ok()
    }

    fn fp(&mut self) -> Option<Fingerprint> {
        Some(u128::from_le_bytes(self.take(16)?.try_into().ok()?))
    }

    fn bits(&mut self) -> Option<Box<[u64]>> {
        let n = self.usize()?;
        (0..n).map(|_| self.u64()).collect()
    }
}

/// The graph `write` wrote, for the search to go on with; `None`
/// when the bytes are not one.
pub(crate) fn read(bytes: &[u8]) -> Option<Graph> {
    let mut input = Input(bytes);
    let mut g = Graph::default();
    for _ in 0..input.usize()? {
        let bits = input.bits()?;
        let i = u32::try_from(g.table.len()).ok()?;
        g.ids.insert(bits.clone(), i);
        g.table.push(bits);
    }
    for v in 0..input.usize()? {
        match read_steps(&mut input)? {
            None => g.steps.push(None),
            Some((steps, targets)) => g.put_steps(v, steps, &targets),
        }
    }
    for _ in 0..input.usize()? {
        let fp = input.fp()?;
        g.initial.push((fp, input.bits()?));
    }
    for _ in 0..input.usize()? {
        g.early.push(read_early(&mut input)?);
    }
    input.0.is_empty().then_some(g)
}

/// One state's steps, `None` for a state not expanded.
#[allow(clippy::type_complexity)]
fn read_steps(input: &mut Input<'_>) -> Option<Option<(Box<[Recorded]>, Vec<u32>)>> {
    let n = input.u64()?;
    if n == NO {
        return Some(None);
    }
    // Not trusting `n` for the allocation: each step takes 17 bytes at
    // least (its flag and two numbers).
    let cap = usize::try_from(n).ok()?.min(input.0.len() / 17);
    let (mut steps, mut targets) = (Vec::with_capacity(cap), Vec::with_capacity(cap));
    for _ in 0..n {
        let to = match input.take(1)?[0] {
            0 => None,
            _ => Some(input.fp()?),
        };
        let bits = u32::try_from(input.u64()?).ok()?;
        targets.push(u32::try_from(input.u64()?).ok()?);
        steps.push(Recorded::new(to, bits));
    }
    Some(Some((steps.into_boxed_slice(), targets)))
}

/// One early check's product so far.
fn read_early(input: &mut Input<'_>) -> Option<Early> {
    let property = input.usize()?;
    let disjunct = input.usize()?;
    let mut pred = HashMap::new();
    for _ in 0..input.usize()? {
        let key = (input.usize()?, input.usize()?);
        let v = input.u64()?;
        let from = if v == NO {
            None
        } else {
            Some((usize::try_from(v).ok()?, input.usize()?))
        };
        pred.insert(key, from);
    }
    let mut at = HashMap::new();
    for _ in 0..input.usize()? {
        let s = input.usize()?;
        let ts: Option<Vec<usize>> = (0..input.usize()?).map(|_| input.usize()).collect();
        at.insert(s, ts?);
    }
    let mut unchecked = HashSet::new();
    for _ in 0..input.usize()? {
        unchecked.insert((input.usize()?, input.usize()?));
    }
    Some(Early {
        property,
        disjunct,
        pred,
        at,
        unchecked,
    })
}

#[cfg(test)]
#[path = "saved_tests.rs"]
mod saved_tests;
