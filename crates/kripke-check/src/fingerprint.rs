//! Fingerprints: a 128-bit hash of a state, from a hash of each variable.
//!
//! Kripke's fingerprints are its own (docs/DESIGN.md, "Fingerprints"): a
//! state's fingerprint is XXH3's 128-bit hash, seeded with `-fp`, of its
//! variables' own 128-bit hashes, each of the variable's canonical
//! encoding. A successor that leaves a variable unchanged holds its
//! parent's value itself, so [`Fingerprinter::of_successor`] takes that
//! variable's hash from the parent instead of encoding it again. Under
//! `SYMMETRY` a state's fingerprint is the least fingerprint of its images
//! under the permutations, so that symmetric states count once, as TLC
//! does with its own fingerprints.

use std::hash::{BuildHasherDefault, Hasher};

use kripke_eval::Model;
use kripke_value::{Bump, Symbol, Value, ValueError, encode, permute};
use xxhash_rust::xxh3::xxh3_128_with_seed;

/// A state's fingerprint.
pub type Fingerprint = u128;

/// Computes fingerprints for one model.
#[derive(Debug, Clone)]
pub struct Fingerprinter {
    seed: u64,
    /// The symmetry permutations, as renamings of model values; empty
    /// without `SYMMETRY`.
    perms: Vec<Vec<(Symbol, Value<'static>)>>,
}

impl Fingerprinter {
    /// Fingerprints seeded with `seed`, reduced by `perms`.
    #[must_use]
    pub fn new(seed: u64, perms: Vec<Vec<(Symbol, Value<'static>)>>) -> Self {
        Self { seed, perms }
    }

    /// Whether fingerprints are reduced by symmetry, which rules out
    /// taking variables' hashes from a parent.
    #[must_use]
    pub fn symmetric(&self) -> bool {
        !self.perms.is_empty()
    }

    fn variable<'v>(
        &self,
        model: &Model,
        value: &Value<'v>,
        arena: &'v Bump,
        buf: &mut Vec<u8>,
    ) -> Result<u128, ValueError> {
        buf.clear();
        encode(value, model.symbols(), arena, buf)?;
        Ok(xxh3_128_with_seed(buf, self.seed))
    }

    /// The hash of each variable of `state`; `arena` holds what encoding
    /// lists of a described set.
    ///
    /// # Errors
    ///
    /// The errors of encoding a value.
    pub fn variables<'v>(
        &self,
        model: &Model,
        state: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<Vec<u128>, ValueError> {
        let mut buf = Vec::with_capacity(256);
        state
            .iter()
            .map(|v| self.variable(model, v, arena, &mut buf))
            .collect()
    }

    fn combine(&self, hashes: &[u128]) -> Fingerprint {
        let mut bytes = Vec::with_capacity(hashes.len() * 16);
        for h in hashes {
            bytes.extend_from_slice(&h.to_le_bytes());
        }
        xxh3_128_with_seed(&bytes, self.seed)
    }

    /// The fingerprint of a state under `VIEW`: of the view's `value`
    /// alone, so that states with one view are one state.
    ///
    /// # Errors
    ///
    /// The errors of encoding the value.
    pub fn of_view<'v>(
        &self,
        model: &Model,
        value: &Value<'v>,
        arena: &'v Bump,
    ) -> Result<Fingerprint, ValueError> {
        let mut buf = Vec::with_capacity(256);
        self.variable(model, value, arena, &mut buf)
    }

    /// The fingerprint of `state`; `arena` holds what encoding and
    /// permuting make.
    ///
    /// # Errors
    ///
    /// The errors of encoding or permuting a value.
    pub fn of<'v>(
        &self,
        model: &Model,
        state: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<Fingerprint, ValueError> {
        if self.perms.is_empty() {
            return Ok(self.combine(&self.variables(model, state, arena)?));
        }
        let mut least = None;
        for perm in &self.perms {
            let image: Vec<Value<'v>> = state
                .iter()
                .map(|v| permute(v, perm, arena))
                .collect::<Result<_, _>>()?;
            let fp = self.combine(&self.variables(model, &image, arena)?);
            least = Some(least.map_or(fp, |l: Fingerprint| l.min(fp)));
        }
        Ok(least.unwrap_or_default())
    }

    /// The fingerprint of `state`, a successor of `parent` whose variables'
    /// hashes are `parent_hashes`: a variable `state` holds unchanged
    /// (the same value, [`Value::same`]) keeps its hash. Equal to
    /// [`Fingerprinter::of`]; under symmetry it is that. `hashes` receives
    /// `state`'s variables' hashes, and stays empty under symmetry.
    ///
    /// # Errors
    ///
    /// The errors of encoding or permuting a value.
    pub fn of_successor<'v>(
        &self,
        model: &Model,
        parent: &[Value<'v>],
        parent_hashes: &[u128],
        state: &[Value<'v>],
        hashes: &mut Vec<u128>,
        arena: &'v Bump,
    ) -> Result<Fingerprint, ValueError> {
        hashes.clear();
        if self.symmetric() || parent_hashes.len() != state.len() {
            return self.of(model, state, arena);
        }
        let mut buf = Vec::with_capacity(256);
        for ((v, p), h) in state.iter().zip(parent).zip(parent_hashes) {
            hashes.push(if Value::same(v, p) {
                *h
            } else {
                self.variable(model, v, arena, &mut buf)?
            });
        }
        Ok(self.combine(hashes))
    }

    /// TLC's optimistic estimate that two of `n` distinct states had the
    /// same fingerprint, when the set of seen states keeps `bits` bits of
    /// each: about n² / 2^(bits + 1), n² / 2¹²⁹ for whole fingerprints.
    #[must_use]
    pub fn collision_estimate(n: u64, bits: u32) -> f64 {
        let n = n as f64;
        n * n / 2f64.powi(i32::try_from(bits).unwrap_or(128) + 1)
    }
}

/// Hashes keys that are already uniform, fingerprints and other XXH3
/// hashes, by folding them rather than hashing them again: the standard
/// library's SipHash of each fingerprint was a third of the search's work
/// in TLC's order (BASELINE.md, "Phase 2 in TLC's order").
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct FoldHasher(u64);

impl Hasher for FoldHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(8) ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    fn write_u128(&mut self, x: u128) {
        self.0 ^= x as u64 ^ (x >> 64) as u64;
    }

    fn write_usize(&mut self, x: usize) {
        self.0 = (self.0 ^ x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

/// Hash maps and sets keyed by fingerprints or XXH3 hashes ([`FoldHasher`]).
pub(crate) type Folded = BuildHasherDefault<FoldHasher>;

#[cfg(test)]
#[path = "fingerprint_tests.rs"]
mod fingerprint_tests;
