//! Fingerprints: a 128-bit hash of a state's canonical encoding.
//!
//! Kripke's fingerprints are its own (docs/DESIGN.md, "Fingerprints"):
//! XXH3's 128-bit hash, seeded with `-fp`, of the encoding of each
//! variable in turn. Under `SYMMETRY` a state's fingerprint is the least
//! fingerprint of its images under the permutations, so that symmetric
//! states count once, as TLC does with its own fingerprints.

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

    fn plain(
        &self,
        model: &Model,
        state: &[Value],
        buf: &mut Vec<u8>,
    ) -> Result<Fingerprint, ValueError> {
        buf.clear();
        for v in state {
            encode(v, model.symbols(), buf)?;
        }
        Ok(xxh3_128_with_seed(buf, self.seed))
    }

    /// The fingerprint of `state`.
    ///
    /// # Errors
    ///
    /// The errors of encoding or permuting a value.
    pub fn of(&self, model: &Model, state: &[Value]) -> Result<Fingerprint, ValueError> {
        let mut buf = Vec::with_capacity(256);
        if self.perms.is_empty() {
            return self.plain(model, state, &mut buf);
        }
        let mut least = None;
        for perm in &self.perms {
            let image: Vec<Value> = state
                .iter()
                .map(|v| permute(v, perm))
                .collect::<Result<_, _>>()?;
            let fp = self.plain(model, &image, &mut buf)?;
            least = Some(least.map_or(fp, |l: Fingerprint| l.min(fp)));
        }
        Ok(least.unwrap_or_default())
    }

    /// TLC's optimistic estimate that two of `n` distinct states had the
    /// same fingerprint: about n² / 2¹²⁹ for 128 bits.
    #[must_use]
    pub fn collision_estimate(n: u64) -> f64 {
        let n = n as f64;
        n * n / 2f64.powi(129)
    }
}

#[cfg(test)]
#[path = "fingerprint_tests.rs"]
mod fingerprint_tests;
