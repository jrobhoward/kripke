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
//! does with its own fingerprints. Each image's variables are hashed one
//! by one ([`Fingerprinter::images`]): a variable holding no model value a
//! permutation moves is hashed once for all of them, and a successor takes
//! the hashes of the variables it leaves unchanged from its parent's
//! images, so only its changed variables are permuted and encoded.

use std::hash::{BuildHasherDefault, Hasher};

use kripke_eval::Model;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kripke_value::{Bump, Symbol, Value, ValueError, encode, permute, tlc_cmp};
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
    /// The model values some permutation renames.
    moved: Vec<Symbol>,
    /// Values' images' hashes, kept ([`Images`]).
    kept: Arc<Images>,
}

/// Under symmetry, the hashes of a value's images under each permutation,
/// by the value's own hash: a successor's changed variable is permuted
/// and encoded once a permutation to hash its images, and most such
/// values have been met before, as another successor's or another
/// state's (on `MultiPaxos_MC` that work was three quarters of a run). A
/// cache: a shard that is full is emptied.
#[derive(Debug)]
struct Images {
    shards: Vec<Mutex<ByHash>>,
    /// Entries a shard holds at most.
    cap: usize,
}

/// Each kept value's images' hashes, a permutation each, by its own hash.
type ByHash = HashMap<u128, Box<[u128]>, Folded>;

/// Shards of the images' cache.
const IMAGE_SHARDS: usize = 64;
/// Bytes the cache holds at most, about.
const IMAGE_BYTES: usize = 256 << 20;

impl Images {
    fn new(perms: usize) -> Self {
        // An entry: its key, its images' hashes, and the map's own.
        let entry = 48 + 16 * perms;
        Self {
            shards: (0..IMAGE_SHARDS).map(|_| Mutex::default()).collect(),
            cap: (IMAGE_BYTES / entry / IMAGE_SHARDS).max(1),
        }
    }

    fn shard(&self, key: u128) -> MutexGuard<'_, ByHash> {
        self.shards[(key >> 122) as usize % IMAGE_SHARDS]
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The images' hashes kept for the value hashed `key`, each given to
    /// `each` with its permutation's number; whether there were any.
    fn get(&self, key: u128, mut each: impl FnMut(usize, u128)) -> bool {
        match self.shard(key).get(&key) {
            Some(images) => {
                for (k, h) in images.iter().enumerate() {
                    each(k, *h);
                }
                true
            }
            None => false,
        }
    }

    fn put(&self, key: u128, images: Box<[u128]>) {
        let mut shard = self.shard(key);
        if shard.len() >= self.cap {
            shard.clear();
        }
        shard.insert(key, images);
    }
}

impl Fingerprinter {
    /// Fingerprints seeded with `seed`, reduced by `perms`.
    #[must_use]
    pub fn new(seed: u64, perms: Vec<Vec<(Symbol, Value<'static>)>>) -> Self {
        let mut moved: Vec<Symbol> = perms
            .iter()
            .flatten()
            .filter(|(from, to)| !matches!(to, Value::Model { name, .. } if name == from))
            .map(|(from, _)| *from)
            .collect();
        moved.sort_unstable_by_key(|s| s.index());
        moved.dedup();
        let kept = Arc::new(Images::new(perms.len()));
        Self {
            seed,
            perms,
            moved,
            kept,
        }
    }

    /// Whether some permutation can change `value`: it holds a model value
    /// one renames, or is a described set (not looked into).
    fn touched(&self, value: &Value<'_>) -> bool {
        match *value {
            Value::Model { name, .. } => self.moved.contains(&name),
            Value::Bool(_)
            | Value::Int(_)
            | Value::Str(_)
            | Value::Text(_)
            | Value::Interval(..) => false,
            Value::Set(items) | Value::Tuple(items) => items.iter().any(|v| self.touched(v)),
            Value::Record(fields) => fields.iter().any(|(_, v)| self.touched(v)),
            Value::Fcn(f) => f.domain.iter().chain(f.values).any(|v| self.touched(v)),
            Value::Lazy(_) | Value::Lambda(_) => true,
        }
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

    /// The state that stands for `state`'s images under `SYMMETRY` when
    /// a `VIEW` is fingerprinted, as TLC chooses it: the least image,
    /// variables compared in order by TLC's value ordering, `state`
    /// itself unless an image is strictly less (TLC's
    /// `TLCStateMut.fingerPrint`). A variable no permutation changes is
    /// not permuted. Without `SYMMETRY`, `state` itself.
    ///
    /// # Errors
    ///
    /// The errors of permuting or comparing a value (TLC's comparison of
    /// values of different kinds is an error too).
    pub fn least_state<'v>(
        &self,
        state: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<Vec<Value<'v>>, ValueError> {
        let mut least = state.to_vec();
        for perm in &self.perms {
            let mut image = Vec::with_capacity(state.len());
            for v in state {
                image.push(if self.touched(v) {
                    permute(v, perm, arena)?
                } else {
                    *v
                });
            }
            let mut cmp = Ordering::Equal;
            for (a, b) in image.iter().zip(&least) {
                cmp = tlc_cmp(a, b, arena)?;
                if cmp != Ordering::Equal {
                    break;
                }
            }
            if cmp == Ordering::Less {
                least = image;
            }
        }
        Ok(least)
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
        let images = self.images(model, state, None, arena)?;
        Ok(self.least(&images, state.len()))
    }

    /// Under symmetry, the hash of each variable of each of `state`'s
    /// images, one row of `state.len()` a permutation, in the
    /// permutations' order. A variable no permutation changes is hashed
    /// once; with `parent` (its state and its images), a variable `state`
    /// holds unchanged keeps the parent's hashes.
    ///
    /// # Errors
    ///
    /// The errors of encoding or permuting a value.
    pub fn images<'v>(
        &self,
        model: &Model,
        state: &[Value<'v>],
        parent: Option<(&[Value<'v>], &[u128])>,
        arena: &'v Bump,
    ) -> Result<Vec<u128>, ValueError> {
        let n = state.len();
        let rows = self.perms.len();
        let parent = parent.filter(|(p, h)| p.len() == n && h.len() == rows * n);
        let mut out = vec![0; rows * n];
        let mut buf = Vec::with_capacity(256);
        for (i, v) in state.iter().enumerate() {
            if let Some((p, h)) = parent
                && Value::same(v, &p[i])
            {
                for k in 0..rows {
                    out[k * n + i] = h[k * n + i];
                }
            } else if self.touched(v) {
                // Its images' hashes as kept, by its own hash, or made and
                // kept.
                let key = self.variable(model, v, arena, &mut buf)?;
                if !self.kept.get(key, |k, h| out[k * n + i] = h) {
                    let mut images = Vec::with_capacity(rows);
                    for perm in &self.perms {
                        let image = permute(v, perm, arena)?;
                        images.push(self.variable(model, &image, arena, &mut buf)?);
                    }
                    for (k, h) in images.iter().enumerate() {
                        out[k * n + i] = *h;
                    }
                    self.kept.put(key, images.into_boxed_slice());
                }
            } else {
                let h = self.variable(model, v, arena, &mut buf)?;
                for k in 0..rows {
                    out[k * n + i] = h;
                }
            }
        }
        Ok(out)
    }

    /// The least of the images' fingerprints, rows of `n` hashes.
    fn least(&self, images: &[u128], n: usize) -> Fingerprint {
        if n == 0 {
            return self.combine(&[]);
        }
        images
            .chunks(n)
            .map(|row| self.combine(row))
            .min()
            .unwrap_or_default()
    }

    /// The fingerprint of `state`, a successor of `parent` whose variables'
    /// hashes are `parent_hashes`: a variable `state` holds unchanged
    /// (the same value, [`Value::same`]) keeps its hash. Equal to
    /// [`Fingerprinter::of`]. Under symmetry `parent_hashes` are the
    /// parent's [`Fingerprinter::images`] (or empty, and each variable is
    /// hashed again). `hashes` receives `state`'s variables' hashes, and
    /// under symmetry its images, for the queue's tables.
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
        if self.symmetric() {
            let images = self.images(model, state, Some((parent, parent_hashes)), arena)?;
            let fp = self.least(&images, state.len());
            *hashes = images;
            return Ok(fp);
        }
        if parent_hashes.len() != state.len() {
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
