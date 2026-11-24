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

use kripke_eval::Model;
use kripke_value::{Symbol, Value, ValueError, encode, permute};
use xxhash_rust::xxh3::xxh3_128_with_seed;

/// A state's fingerprint.
pub type Fingerprint = u128;

/// Computes fingerprints for one model.
#[derive(Debug, Clone)]
pub struct Fingerprinter {
    seed: u64,
    /// The symmetry permutations, as renamings of model values; empty
    /// without `SYMMETRY`.
    perms: Vec<Vec<(Symbol, Value)>>,
}

impl Fingerprinter {
    /// Fingerprints seeded with `seed`, reduced by `perms`.
    #[must_use]
    pub fn new(seed: u64, perms: Vec<Vec<(Symbol, Value)>>) -> Self {
        Self { seed, perms }
    }

    /// Whether fingerprints are reduced by symmetry, which rules out
    /// taking variables' hashes from a parent.
    #[must_use]
    pub fn symmetric(&self) -> bool {
        !self.perms.is_empty()
    }

    fn variable(
        &self,
        model: &Model,
        value: &Value,
        buf: &mut Vec<u8>,
    ) -> Result<u128, ValueError> {
        buf.clear();
        encode(value, model.symbols(), buf)?;
        Ok(xxh3_128_with_seed(buf, self.seed))
    }

    /// The hash of each variable of `state`.
    ///
    /// # Errors
    ///
    /// The errors of encoding a value.
    pub fn variables(&self, model: &Model, state: &[Value]) -> Result<Vec<u128>, ValueError> {
        let mut buf = Vec::with_capacity(256);
        state
            .iter()
            .map(|v| self.variable(model, v, &mut buf))
            .collect()
    }

    fn combine(&self, hashes: &[u128]) -> Fingerprint {
        let mut bytes = Vec::with_capacity(hashes.len() * 16);
        for h in hashes {
            bytes.extend_from_slice(&h.to_le_bytes());
        }
        xxh3_128_with_seed(&bytes, self.seed)
    }

    /// The fingerprint of `state`.
    ///
    /// # Errors
    ///
    /// The errors of encoding or permuting a value.
    pub fn of(&self, model: &Model, state: &[Value]) -> Result<Fingerprint, ValueError> {
        if self.perms.is_empty() {
            return Ok(self.combine(&self.variables(model, state)?));
        }
        let mut least = None;
        for perm in &self.perms {
            let image: Vec<Value> = state
                .iter()
                .map(|v| permute(v, perm))
                .collect::<Result<_, _>>()?;
            let fp = self.combine(&self.variables(model, &image)?);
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
    pub fn of_successor(
        &self,
        model: &Model,
        parent: &[Value],
        parent_hashes: &[u128],
        state: &[Value],
        hashes: &mut Vec<u128>,
    ) -> Result<Fingerprint, ValueError> {
        hashes.clear();
        if self.symmetric() || parent_hashes.len() != state.len() {
            return self.of(model, state);
        }
        let mut buf = Vec::with_capacity(256);
        for ((v, p), h) in state.iter().zip(parent).zip(parent_hashes) {
            hashes.push(if Value::same(v, p) {
                *h
            } else {
                self.variable(model, v, &mut buf)?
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

#[cfg(test)]
#[path = "fingerprint_tests.rs"]
mod fingerprint_tests;
