//! The set of fingerprints seen (ROADMAP K3c; DESIGN.md, "Fingerprints").
//!
//! While it is small, the set holds whole fingerprints in a `HashSet`, as
//! it always did. Once that reaches a quarter of the table `-fpmem` makes
//! room for, where the two take about the same memory, it moves into the
//! table: open addressing on 2^b slots of 8 bytes, a fingerprint's top b
//! bits its home slot, the next 55 kept with how far past its home it
//! lies (at most 255 slots; a fingerprint that would lie farther goes to
//! a small `HashSet` beside it). At three quarters full, at a batch
//! boundary, the table is written to the run's directory as a sorted run
//! of keys, a fingerprint's top b + 55 bits, and emptied. A run keeps the
//! first key of each block of 1,024 and a Bloom filter in memory, so a
//! lookup of a new fingerprint seldom reads the disk, and of one on disk
//! reads one block. The filter is in blocks of 512 bits, a key's bits all
//! in one ([`Bloom`]): a lookup touches one cache line a run. A run is
//! written on the caller's rayon threads: the table's chunks sorted, the
//! blocks coded and the filter filled in parallel, the file in order.
//!
//! A run is written to last: a checkpoint names the runs and a recovery
//! reopens them, so each run and its sidecar are synced, and their
//! directory, before the search goes on, and the sidecar holds a digest of
//! every block, checked when the run is reopened. A run that a power loss
//! left the right length with blocks missing is then not reopened, and
//! the set is rebuilt from the trace log.
//!
//! Phase 1 of a batch asks [`FpStore::seen`] on the workers, in memory
//! and on disk; phase 2 inserts, in TLC's order, the successors phase 1
//! did not find. Runs are written only between batches, so phase 1's
//! answers about the disk hold for the whole batch.
//!
//! The set is read while it is written ([`FpStore::insert`] takes
//! `&self`; ROADMAP K2c): the whole fingerprints are in shards, each a
//! `HashSet` behind a lock; the table's slots are atomics, and an insert
//! only fills an empty slot, by compare and swap, so a reader finds a
//! slot empty or whole. A lookup racing an insert of the same fingerprint
//! may miss it, which callers allow for. Moving into the table and
//! writing runs take `&mut self`.

// A cast that could lose bits says why it does not.
#![warn(clippy::cast_possible_truncation)]

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{PoisonError, RwLock};

use rayon::prelude::*;
use xxhash_rust::xxh3::{xxh3_64, xxh3_128};

use crate::error::StoreError;
use crate::fingerprint::{Fingerprint, Folded};

/// Bits of a fingerprint kept in a slot past its home slot's.
const REM_BITS: u32 = 55;
const REM: u64 = (1 << REM_BITS) - 1;
/// How far past its home slot an entry may lie.
const DISP_MAX: u64 = 255;
const DISP_SHIFT: u32 = REM_BITS;
const TAKEN: u64 = 1 << 63;

/// Keys a block of a run.
const BLOCK: usize = 1024;
/// Bits a key of a run's Bloom filter, and probes.
const BLOOM_BITS: usize = 10;
const BLOOM_PROBES: u32 = 7;
/// Words of 64 bits in a block of a Bloom filter: 512 bits, a cache line.
const BLOOM_WORDS: usize = 8;
/// Chunks of the table sorted at a time, on as many threads, while a run
/// is written: about 50 MB of keys at 2^16 slots a chunk.
const WINDOW: usize = 64;

/// The fewest bits a table has, so that keys keep 59 or more; a table
/// that small serves tests.
pub(crate) const MIN_BITS: u32 = 4;

/// TLC's default share of physical memory for fingerprints (`-fpmem`).
pub const FPMEM: f64 = 0.25;

/// The bits of a table of 8-byte slots that takes at most `fraction` of
/// `memory` bytes of physical memory, which the caller finds (8 GB when it
/// gives none: 0).
#[must_use]
pub fn table_bits(memory: u64, fraction: f64) -> u32 {
    let total = if memory == 0 { 8u64 << 30 } else { memory };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a share in [0, 1] of a u64, rounded down"
    )]
    let bytes = (total as f64 * fraction.clamp(0.0, 1.0)) as u64;
    (bytes / 8).max(1).ilog2().clamp(MIN_BITS, 40)
}

fn io_error(path: &Path, e: &io::Error) -> StoreError {
    StoreError::io(path, e)
}

/// Where a fingerprint was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Seen {
    No,
    Memory,
    Disk,
}

/// Shards of the whole fingerprints, by their top bits.
const SHARDS: usize = 64;

/// Open addressing with linear probing on 2^`bits` slots, read and
/// written by any thread.
struct Table {
    slots: Vec<AtomicU64>,
    bits: u32,
    len: AtomicUsize,
}

impl Table {
    fn new(bits: u32) -> Self {
        Self {
            slots: (0..1usize << bits).map(|_| AtomicU64::new(0)).collect(),
            bits,
            len: AtomicUsize::new(0),
        }
    }

    fn len(&self) -> usize {
        self.len.load(Ordering::Relaxed)
    }

    fn mask(&self) -> usize {
        self.slots.len() - 1
    }

    fn home(&self, fp: Fingerprint) -> usize {
        (fp >> (128 - self.bits)) as usize
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the low 64 bits, of which REM keeps the 55 the slot holds"
    )]
    fn rem(&self, fp: Fingerprint) -> u64 {
        (fp >> (128 - self.bits - REM_BITS)) as u64 & REM
    }

    /// Whether `fp` is in the table. An entry is `fp`'s when the whole
    /// slot is: the bits kept and the distance from home, which with the
    /// slot's place give the home. An entry of the same kept bits from
    /// another home is another fingerprint's, so the table tells apart
    /// what a run's keys do, a fingerprint's top b + 55 bits.
    fn contains(&self, fp: Fingerprint) -> bool {
        let (mut i, want) = (self.home(fp), self.rem(fp) | TAKEN);
        for d in 0..=DISP_MAX {
            let slot = self.slots[i].load(Ordering::Acquire);
            if slot == 0 {
                return false;
            }
            if slot == want | (d << DISP_SHIFT) {
                return true;
            }
            i = (i + 1) & self.mask();
        }
        false
    }

    /// Inserts `fp`: `Some(true)` if new, `Some(false)` if there, `None`
    /// if no slot within reach of its home is free.
    fn insert(&self, fp: Fingerprint) -> Option<bool> {
        let (mut i, want) = (self.home(fp), self.rem(fp) | TAKEN);
        for d in 0..=DISP_MAX {
            let entry = want | (d << DISP_SHIFT);
            let mut slot = self.slots[i].load(Ordering::Acquire);
            if slot == 0 {
                match self.slots[i].compare_exchange(0, entry, Ordering::AcqRel, Ordering::Acquire)
                {
                    Ok(_) => {
                        self.len.fetch_add(1, Ordering::Relaxed);
                        return Some(true);
                    }
                    // Filled meanwhile: by this fingerprint, or another.
                    Err(now) => slot = now,
                }
            }
            // The whole slot, as in `contains`: a fingerprint is always
            // looked for and placed from its own home, so its entry is at
            // the same distance each time.
            if slot == entry {
                return Some(false);
            }
            i = (i + 1) & self.mask();
        }
        None
    }

    /// The keys whose home slots are in `start..end`, in order, with those
    /// of `extra` (sorted) whose home is: an entry lies at or past its home
    /// slot, or wrapped past the table's end to before it; slots past the
    /// end are read again as the first ones, for the wrapped entries alone.
    fn chunk_keys(&self, start: usize, end: usize, extra: &[u128]) -> Vec<u128> {
        let slots = self.slots.len();
        #[expect(clippy::cast_possible_truncation, reason = "DISP_MAX is 255")]
        let reach = (end + DISP_MAX as usize).min(slots + (DISP_MAX as usize).min(slots));
        let mut keys = Vec::new();
        for j in start..reach {
            let i = j % slots;
            if let Some(key) = self.key_at(i) {
                let home = (key >> REM_BITS) as usize;
                if (start..end).contains(&home) && (home <= i) == (j < slots) {
                    keys.push(key);
                }
            }
        }
        let from = extra.partition_point(|&k| k < (start as u128) << REM_BITS);
        let to = extra.partition_point(|&k| k < (end as u128) << REM_BITS);
        keys.extend_from_slice(&extra[from..to]);
        keys.sort_unstable();
        keys
    }

    /// The key of the entry in slot `i`, if any: its home slot's bits and
    /// the bits kept.
    fn key_at(&self, i: usize) -> Option<u128> {
        let slot = self.slots[i].load(Ordering::Relaxed);
        if slot == 0 {
            return None;
        }
        let disp = ((slot >> DISP_SHIFT) & DISP_MAX) as usize;
        let home = i.wrapping_sub(disp) & self.mask();
        Some(((home as u128) << REM_BITS) | u128::from(slot & REM))
    }
}

/// A run's file: keys in order, in blocks of [`BLOCK`] coded with
/// Elias-Fano ([`crate::eliasfano`]), each block's first key in the
/// index.
struct Run {
    file: File,
    path: PathBuf,
    len: usize,
    /// The first key of each block.
    index: Vec<u128>,
    /// Where each block starts in the file, and where the last ends.
    offsets: Vec<u64>,
    bloom: Bloom,
}

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Where `key`'s bits are in a Bloom filter of `blocks` blocks: its
/// block's first word, and each probe's word in the block and bit in the
/// word (9 bits a probe, of one hash).
fn bloom_bits(key: u128, blocks: usize) -> (usize, impl Iterator<Item = (usize, u64)>) {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the key's two 64-bit halves; a product's high half, under `blocks`"
    )]
    let (h, block) = {
        let h = mix(key as u64 ^ mix((key >> 64) as u64));
        (h, ((u128::from(h) * blocks as u128) >> 64) as usize)
    };
    let bits = mix(h ^ 0x9e37_79b9_7f4a_7c15);
    let probes = (0..BLOOM_PROBES).map(move |i| {
        let p = (bits >> (9 * i)) & 511;
        ((p >> 6) as usize, 1u64 << (p & 63))
    });
    (block * BLOOM_WORDS, probes)
}

/// How many blocks a filter for `keys` keys has.
fn bloom_blocks(keys: usize) -> usize {
    (keys * BLOOM_BITS).div_ceil(64 * BLOOM_WORDS).max(1)
}

/// A run's Bloom filter, in blocks of [`BLOOM_WORDS`] words: a key's bits
/// are all in the block its hash names, so a lookup, or an insert, reads
/// one cache line where a filter over the whole array reads one a probe
/// (seven a key written, two on average for a key not there). It lets
/// through a few more keys that are not in the run for the same bits:
/// about 1.3% at 10 bits a key against 0.8%, each one block read.
struct Bloom {
    words: Vec<u64>,
}

impl Bloom {
    fn contains(&self, key: u128) -> bool {
        let (at, mut probes) = bloom_bits(key, self.words.len() / BLOOM_WORDS);
        let Some(block) = self.words.get(at..at + BLOOM_WORDS) else {
            return true;
        };
        probes.all(|(word, bit)| block[word] & bit != 0)
    }
}

/// A Bloom filter being filled, by any thread.
struct BloomWriter {
    words: Vec<AtomicU64>,
}

impl BloomWriter {
    fn new(keys: usize) -> Self {
        Self {
            words: (0..bloom_blocks(keys) * BLOOM_WORDS)
                .map(|_| AtomicU64::new(0))
                .collect(),
        }
    }

    fn insert(&self, key: u128) {
        let (at, probes) = bloom_bits(key, self.words.len() / BLOOM_WORDS);
        if let Some(block) = self.words.get(at..at + BLOOM_WORDS) {
            for (word, bit) in probes {
                block[word].fetch_or(bit, Ordering::Relaxed);
            }
        }
    }

    fn finish(self) -> Bloom {
        Bloom {
            words: self.words.into_iter().map(AtomicU64::into_inner).collect(),
        }
    }
}

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.read_exact_at(buf, offset)
}

#[cfg(not(unix))]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    let mut done = 0;
    while done < buf.len() {
        let n = file.seek_read(&mut buf[done..], offset + done as u64)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        done += n;
    }
    Ok(())
}

impl Run {
    /// Block `b`'s bytes and its number of keys.
    fn block(&self, b: usize) -> Result<(Vec<u8>, usize), StoreError> {
        let (Some(&start), Some(&end)) = (self.offsets.get(b), self.offsets.get(b + 1)) else {
            return Err(StoreError::damaged(&self.path, format!("no block {b}")));
        };
        let size = usize::try_from(end.saturating_sub(start)).unwrap_or(0);
        let mut bytes = vec![0u8; size];
        read_at(&self.file, &mut bytes, start).map_err(|e| io_error(&self.path, &e))?;
        Ok((bytes, BLOCK.min(self.len - b * BLOCK)))
    }

    /// Every key of the run, in order.
    #[cfg(test)]
    fn keys(&self) -> Result<Vec<u128>, StoreError> {
        let mut out = Vec::with_capacity(self.len);
        for (b, &first) in self.index.iter().enumerate() {
            let (bytes, n) = self.block(b)?;
            let keys = crate::eliasfano::keys(&bytes, first, n)
                .ok_or_else(|| StoreError::damaged(&self.path, format!("block {b} damaged")))?;
            out.extend(keys);
        }
        Ok(out)
    }

    fn contains(&self, key: u128) -> Result<bool, StoreError> {
        if !self.bloom.contains(key) {
            return Ok(false);
        }
        let block = self.index.partition_point(|&first| first <= key);
        let Some(block) = block.checked_sub(1) else {
            return Ok(false);
        };
        let (bytes, n) = self.block(block)?;
        crate::eliasfano::contains(&bytes, self.index[block], n, key)
            .ok_or_else(|| StoreError::damaged(&self.path, format!("block {block} damaged")))
    }
}

/// A block of a run, coded: its first key, its bytes' XXH3-64 and its
/// bytes.
type Coded = (u128, u64, Vec<u8>);

/// Writes a run from keys given in increasing order, a slice at a time:
/// whole blocks are coded and the Bloom filter filled on rayon's threads,
/// and written in order.
struct RunWriter {
    out: BufWriter<File>,
    path: PathBuf,
    /// The table's bits, which the keys' width follows.
    bits: u32,
    len: usize,
    /// Keys given and not yet written: less than a block between calls.
    pending: Vec<u128>,
    /// The bytes written so far.
    written: u64,
    index: Vec<u128>,
    offsets: Vec<u64>,
    /// The XXH3-64 of each block's bytes, for the sidecar.
    digests: Vec<u64>,
    bloom: BloomWriter,
}

impl RunWriter {
    /// A writer for a run of `expected` keys, whose Bloom filter is sized
    /// for them.
    fn create(path: PathBuf, bits: u32, expected: usize) -> Result<Self, StoreError> {
        let file = File::create(&path).map_err(|e| io_error(&path, &e))?;
        Ok(Self {
            out: BufWriter::with_capacity(1 << 20, file),
            path,
            bits,
            len: 0,
            pending: Vec::new(),
            written: 0,
            index: Vec::new(),
            offsets: Vec::new(),
            digests: Vec::new(),
            bloom: BloomWriter::new(expected),
        })
    }

    /// Codes `keys`, a block's, and enters them in the filter.
    fn code(bloom: &BloomWriter, keys: &[u128]) -> Option<Coded> {
        let first = *keys.first()?;
        for &key in keys {
            bloom.insert(key);
        }
        let mut bytes = Vec::new();
        crate::eliasfano::encode(keys, &mut bytes);
        Some((first, xxh3_64(&bytes), bytes))
    }

    fn write_block(&mut self, (first, digest, bytes): &Coded) -> Result<(), StoreError> {
        self.out
            .write_all(bytes)
            .map_err(|e| io_error(&self.path, &e))?;
        self.index.push(*first);
        self.digests.push(*digest);
        self.offsets.push(self.written);
        self.written += bytes.len() as u64;
        Ok(())
    }

    /// The keys to write next, after those given so far and in order.
    fn pending(&mut self) -> &mut Vec<u128> {
        &mut self.pending
    }

    /// Writes the whole blocks among the keys given, and keeps the rest.
    fn write_whole_blocks(&mut self) -> Result<(), StoreError> {
        let whole = self.pending.len() / BLOCK * BLOCK;
        let bloom = &self.bloom;
        let coded: Vec<Coded> = self.pending[..whole]
            .par_chunks(BLOCK)
            .filter_map(|keys| Self::code(bloom, keys))
            .collect();
        for block in &coded {
            self.write_block(block)?;
        }
        self.len += whole;
        self.pending.drain(..whole);
        Ok(())
    }

    fn finish(mut self) -> Result<Run, StoreError> {
        self.write_whole_blocks()?;
        if let Some(last) = Self::code(&self.bloom, &self.pending) {
            self.write_block(&last)?;
            self.len += self.pending.len();
        }
        self.offsets.push(self.written);
        let bloom = self.bloom.finish();
        // On disk before a checkpoint can name it: the run, its sidecar,
        // and their names in the directory.
        let file = self
            .out
            .into_inner()
            .map_err(|e| io_error(&self.path, e.error()))?;
        file.sync_all().map_err(|e| io_error(&self.path, &e))?;
        drop(file);
        write_sidecar(
            &self.path,
            self.bits,
            self.len,
            (&self.index, &self.offsets, &self.digests),
            &bloom.words,
        )?;
        if let Some(dir) = self.path.parent() {
            sync_dir(dir).map_err(|e| io_error(dir, &e))?;
        }
        let file = File::open(&self.path).map_err(|e| io_error(&self.path, &e))?;
        Ok(Run {
            file,
            path: self.path,
            len: self.len,
            index: self.index,
            offsets: self.offsets,
            bloom,
        })
    }
}

/// A set of whole fingerprints readable while written.
type Shard = RwLock<HashSet<Fingerprint, Folded>>;

fn read(shard: &Shard) -> std::sync::RwLockReadGuard<'_, HashSet<Fingerprint, Folded>> {
    shard.read().unwrap_or_else(PoisonError::into_inner)
}

fn write(shard: &Shard) -> std::sync::RwLockWriteGuard<'_, HashSet<Fingerprint, Folded>> {
    shard.write().unwrap_or_else(PoisonError::into_inner)
}

/// The set of fingerprints seen.
pub(crate) struct FpStore {
    /// Whole fingerprints, until the table is made, by their top bits.
    small: Vec<Shard>,
    table: Option<Table>,
    /// Fingerprints the table could not place.
    overflow: Shard,
    /// How many: none nearly always, which a lookup learns without the
    /// lock, one every thread would share.
    overflowed: AtomicUsize,
    runs: Vec<Run>,
    /// The table's bits.
    bits: u32,
    /// The run's directory; `None` keeps every fingerprint in memory.
    dir: Option<PathBuf>,
    len: AtomicU64,
}

impl std::fmt::Debug for FpStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FpStore")
            .field("len", &self.len)
            .field("bits", &self.bits)
            .field("runs", &self.runs.len())
            .finish_non_exhaustive()
    }
}

impl FpStore {
    /// An empty set whose table has 2^`bits` slots, written to `dir` as
    /// runs once full. Run files left in `dir` by an earlier run are
    /// removed when the first is written. Without `dir` the table is never
    /// written: past three quarters full, fingerprints go to the overflow
    /// set behind one lock, which grows until memory ends
    /// ([`crate::Options::metadir`]).
    pub(crate) fn new(bits: u32, dir: Option<PathBuf>) -> Self {
        Self {
            small: (0..SHARDS).map(|_| RwLock::default()).collect(),
            table: None,
            overflow: RwLock::default(),
            overflowed: AtomicUsize::new(0),
            runs: Vec::new(),
            bits: bits.clamp(MIN_BITS, 40),
            dir,
            len: AtomicU64::new(0),
        }
    }

    /// Fingerprints in the set.
    #[cfg(test)]
    pub(crate) fn len(&self) -> u64 {
        self.len.load(Ordering::Relaxed)
    }

    /// Fingerprints the table could not place.
    #[cfg(test)]
    pub(crate) fn overflow_len(&self) -> usize {
        read(&self.overflow).len()
    }

    /// Fingerprints in memory: in the shards, or in the table and beside
    /// it.
    #[cfg(test)]
    pub(crate) fn in_memory_len(&self) -> usize {
        match &self.table {
            None => self.small.iter().map(|s| read(s).len()).sum(),
            Some(t) => t.len() + self.overflow_len(),
        }
    }

    /// Whether the table is made.
    #[cfg(test)]
    pub(crate) fn has_table(&self) -> bool {
        self.table.is_some()
    }

    fn shard(&self, fp: Fingerprint) -> &Shard {
        &self.small[(fp >> 122) as usize % SHARDS]
    }

    /// Runs on disk.
    #[cfg(test)]
    pub(crate) fn runs(&self) -> usize {
        self.runs.len()
    }

    /// Bits of each fingerprint the set keeps: all 128 until the table
    /// is made, a run's keys' after.
    pub(crate) fn bits_kept(&self) -> u32 {
        if self.table.is_none() && self.runs.is_empty() {
            128
        } else {
            self.key_bits()
        }
    }

    /// Bits of a run's keys.
    fn key_bits(&self) -> u32 {
        self.bits + REM_BITS
    }

    fn key(&self, fp: Fingerprint) -> u128 {
        fp >> (128 - self.key_bits())
    }

    fn in_memory(&self, fp: Fingerprint) -> bool {
        match &self.table {
            None => read(self.shard(fp)).contains(&fp),
            Some(t) => {
                t.contains(fp)
                    || (self.overflowed.load(Ordering::Acquire) != 0
                        && read(&self.overflow).contains(&fp))
            }
        }
    }

    /// Whether `fp` is in the set, and where.
    ///
    /// # Errors
    ///
    /// A message naming a run that could not be read.
    pub(crate) fn seen(&self, fp: Fingerprint) -> Result<Seen, StoreError> {
        if self.in_memory(fp) {
            return Ok(Seen::Memory);
        }
        let key = self.key(fp);
        for run in &self.runs {
            if run.contains(key)? {
                return Ok(Seen::Disk);
            }
        }
        Ok(Seen::No)
    }

    /// Runs on disk, for [`FpStore::on_disk_since`].
    pub(crate) fn runs_len(&self) -> usize {
        self.runs.len()
    }

    /// Whether `fp` is in a run written since there were `runs`: one a
    /// lookup made before then did not read.
    ///
    /// # Errors
    ///
    /// A message naming a run that could not be read.
    pub(crate) fn on_disk_since(&self, fp: Fingerprint, runs: usize) -> Result<bool, StoreError> {
        let later = self.runs.get(runs..).unwrap_or(&[]);
        if later.is_empty() {
            return Ok(false);
        }
        let key = self.key(fp);
        for run in later {
            if run.contains(key)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Adds `fp`, which is not on disk; whether it was new.
    pub(crate) fn insert(&self, fp: Fingerprint) -> bool {
        let new = match &self.table {
            None => write(self.shard(fp)).insert(fp),
            Some(t) => match t.insert(fp) {
                Some(new) => new,
                None => {
                    let mut overflow = write(&self.overflow);
                    let new = overflow.insert(fp);
                    self.overflowed.store(overflow.len(), Ordering::Release);
                    new
                }
            },
        };
        if new {
            self.len.fetch_add(1, Ordering::Relaxed);
        }
        new
    }

    /// At a batch boundary: the whole fingerprints moved into the table
    /// once a quarter of its slots, and the table written as a run once
    /// three quarters full or once a fingerprint did not fit.
    ///
    /// # Errors
    ///
    /// A message naming a run that could not be written.
    pub(crate) fn between_batches(&mut self) -> Result<(), StoreError> {
        let slots = 1usize << self.bits;
        let small: usize = self.small.iter_mut().map(|s| write(s).len()).sum();
        if self.table.is_none() && small >= slots / 4 {
            // The shards emptied one at a time into a vector, 16 bytes a
            // fingerprint where a shard takes about 34, before the table is
            // made: the table (8 bytes a slot, written whole when made) is
            // never held beside the shards, which take as much again.
            let mut all: Vec<Fingerprint> = Vec::with_capacity(small);
            for shard in &mut self.small {
                all.extend(std::mem::take(
                    shard.get_mut().unwrap_or_else(PoisonError::into_inner),
                ));
            }
            let table = Table::new(self.bits);
            let overflow = self
                .overflow
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner);
            for fp in all {
                if table.insert(fp).is_none() {
                    overflow.insert(fp);
                }
            }
            *self.overflowed.get_mut() = overflow.len();
            self.table = Some(table);
        }
        let overflowed = *self.overflowed.get_mut() != 0;
        let full = self
            .table
            .as_ref()
            .is_some_and(|t| t.len() >= slots / 4 * 3 || overflowed);
        if full && self.dir.is_some() {
            self.spill()?;
        }
        Ok(())
    }

    /// The runs written so far, by file name, with their keys: what a
    /// checkpoint records, so that a recovery reopens them rather than
    /// writing them again.
    pub(crate) fn runs_record(&self) -> Vec<(String, u64)> {
        self.runs
            .iter()
            .map(|r| {
                let name = r
                    .path
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                (name, r.len as u64)
            })
            .collect()
    }

    /// Reopens the runs a checkpoint recorded, into an empty set, and
    /// removes the run files written after them: how many fingerprints
    /// they hold, or `None` (the set left empty) when one cannot be
    /// reopened as it was written (a sidecar missing, damaged or of an
    /// older format, a file of another length, a block whose bytes are not
    /// those its digest was taken of, a table of other bits), so that the
    /// caller rebuilds the set from the log instead. Each run is read
    /// through once to check its blocks.
    pub(crate) fn restore_runs(&mut self, record: &[(String, u64)]) -> Option<u64> {
        let dir = self.dir.clone()?;
        if record.is_empty() || !self.runs.is_empty() {
            return None;
        }
        let mut runs = Vec::new();
        for (name, len) in record {
            let Some(run) = read_sidecar(&dir.join(name), self.bits, usize::try_from(*len).ok()?)
            else {
                // Said, since the rebuild reads the whole log and may take
                // long: a run damaged, or written by another format or
                // `-fpmem`.
                kripke_eval::output::note(&format!(
                    "kripke: {name} is not the run the checkpoint recorded; the set of seen \
                     states is rebuilt from the log."
                ));
                return None;
            };
            runs.push(run);
        }
        let held: u64 = record.iter().map(|(_, n)| n).sum();
        remove_runs_from(&dir, runs.len());
        self.runs = runs;
        self.len.store(held, Ordering::Relaxed);
        Some(held)
    }

    /// Writes the table and the fingerprints beside it as a run, and
    /// empties them.
    fn spill(&mut self) -> Result<(), StoreError> {
        let Some(dir) = self.dir.clone() else {
            return Ok(());
        };
        let Some(table) = self.table.as_mut() else {
            return Ok(());
        };
        let overflow = self
            .overflow
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        fs::create_dir_all(&dir).map_err(|e| io_error(&dir, &e))?;
        if self.runs.is_empty() {
            remove_runs(&dir);
        }
        let path = dir.join(format!("fp-{}.bin", self.runs.len()));
        let mut writer = RunWriter::create(path, self.bits, table.len() + overflow.len())?;
        let shift = 128 - (self.bits + REM_BITS);
        let mut extra: Vec<u128> = overflow.iter().map(|fp| fp >> shift).collect();
        extra.sort_unstable();
        // Slots in order give keys in order of home slot, each at most
        // DISP_MAX past its home (wrapping past the end): keys are sorted
        // a chunk of homes at a time, a window of chunks on as many
        // threads.
        let slots = table.slots.len();
        let chunk = (1usize << 16).min(slots);
        let starts: Vec<usize> = (0..slots).step_by(chunk).collect();
        let (table, extra): (&Table, &[u128]) = (table, &extra);
        for window in starts.chunks(WINDOW) {
            let sorted: Vec<Vec<u128>> = window
                .par_iter()
                .map(|&start| table.chunk_keys(start, start + chunk, extra))
                .collect();
            for keys in sorted {
                writer.pending().extend(keys);
            }
            writer.write_whole_blocks()?;
        }
        self.runs.push(writer.finish()?);
        if let Some(table) = self.table.as_mut() {
            table.slots.par_chunks_mut(1 << 16).for_each(|slots| {
                for slot in slots {
                    *slot.get_mut() = 0;
                }
            });
            *table.len.get_mut() = 0;
        }
        self.overflow
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        *self.overflowed.get_mut() = 0;
        Ok(())
    }
}

/// Removes the run files `fp-N.bin` and their sidecars `fp-N.idx` an
/// earlier run left in `dir`, those numbered `from` or more.
fn remove_runs_from(dir: &Path, from: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if let Some(n) = name
            .strip_prefix("fp-")
            .and_then(|r| r.strip_suffix(".bin").or_else(|| r.strip_suffix(".idx")))
            && n.chars().all(|c| c.is_ascii_digit())
            && n.parse::<usize>().is_ok_and(|n| n >= from)
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Removes every run file an earlier run left in `dir`.
fn remove_runs(dir: &Path) {
    remove_runs_from(dir, 0);
}

/// The sidecar's first bytes, its format's: a sidecar of another
/// (`KRIPKEFI`, runs of fixed-width keys; `KRIPKEF2`, without the blocks'
/// digests; `KRIPKEF3`, a Bloom filter not in blocks) is not reopened, and
/// the set is rebuilt from the log.
const SIDECAR_MAGIC: &[u8; 8] = b"KRIPKEF4";

/// Makes the names in `dir` durable: a file synced, or renamed, in a
/// directory that is not may be gone, or under its old name, after a power
/// loss. Unix only: Windows does not open a directory as a file (the
/// attempt is an error, which would fail every checkpoint there), and
/// keeps a directory's entries with the files' own metadata.
pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

/// The sidecar of run `path`: `fp-N.idx` beside `fp-N.bin`.
fn sidecar_path(path: &Path) -> PathBuf {
    path.with_extension("idx")
}

/// Writes a run's block index, its blocks' offsets and digests and its
/// Bloom filter beside it, synced, so that a recovery reopens the run
/// without decoding it: the magic, the table's bits, the keys' count, the
/// index, the offsets, each block's XXH3-64, the filter, and the XXH3-128
/// of all that.
fn write_sidecar(
    path: &Path,
    bits: u32,
    len: usize,
    (index, offsets, digests): (&[u128], &[u64], &[u64]),
    bloom: &[u64],
) -> Result<(), StoreError> {
    let side = sidecar_path(path);
    let mut body = Vec::with_capacity(
        48 + index.len() * 16 + (offsets.len() + digests.len() + bloom.len()) * 8,
    );
    body.extend_from_slice(SIDECAR_MAGIC);
    body.extend_from_slice(&bits.to_le_bytes());
    body.extend_from_slice(&(len as u64).to_le_bytes());
    body.extend_from_slice(&(index.len() as u64).to_le_bytes());
    for k in index {
        body.extend_from_slice(&k.to_le_bytes());
    }
    body.extend_from_slice(&(offsets.len() as u64).to_le_bytes());
    for o in offsets {
        body.extend_from_slice(&o.to_le_bytes());
    }
    body.extend_from_slice(&(digests.len() as u64).to_le_bytes());
    for d in digests {
        body.extend_from_slice(&d.to_le_bytes());
    }
    body.extend_from_slice(&(bloom.len() as u64).to_le_bytes());
    for w in bloom {
        body.extend_from_slice(&w.to_le_bytes());
    }
    let digest = xxh3_128(&body);
    body.extend_from_slice(&digest.to_le_bytes());
    let written = (|| -> io::Result<()> {
        let mut file = File::create(&side)?;
        file.write_all(&body)?;
        file.sync_all()
    })();
    written.map_err(|e| io_error(&side, &e))
}

/// Whether the run in `file` has the blocks its sidecar describes: each
/// block's bytes, read through once in order, with the digest written
/// with it. A run cut short, or the right length with a block of other
/// bytes (a power loss before the run was synced, a damaged disk), has
/// not.
fn blocks_whole(file: &File, offsets: &[u64], digests: &[u64]) -> bool {
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let mut block = Vec::new();
    for (ends, digest) in offsets.windows(2).zip(digests) {
        let Some(size) = ends[1]
            .checked_sub(ends[0])
            .and_then(|n| usize::try_from(n).ok())
        else {
            return false;
        };
        block.resize(size, 0);
        if reader.read_exact(&mut block).is_err() || xxh3_64(&block) != *digest {
            return false;
        }
    }
    true
}

/// A sidecar's fields, read in turn: little-endian numbers, and lists
/// with their length before them.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }

    fn u128(&mut self) -> Option<u128> {
        self.take().map(u128::from_le_bytes)
    }

    /// A list of numbers read by `each`, room made for at most `most`
    /// before they are read (a damaged length must not ask for more).
    fn list<T>(&mut self, most: usize, each: fn(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let n = usize::try_from(self.u64()?).ok()?;
        let mut out = Vec::with_capacity(n.min(most));
        for _ in 0..n {
            out.push(each(self)?);
        }
        Some(out)
    }
}

/// A run reopened from its sidecar, when the sidecar is whole, of a table
/// of `bits` bits, and for a run of `len` keys whose file has their blocks
/// as they were written ([`blocks_whole`]: the run is read through once).
fn read_sidecar(path: &Path, bits: u32, len: usize) -> Option<Run> {
    let data = fs::read(sidecar_path(path)).ok()?;
    let (body, trailer) = data.split_last_chunk::<16>()?;
    if xxh3_128(body) != u128::from_le_bytes(*trailer) {
        return None;
    }
    let mut fields = Fields(body.strip_prefix(SIDECAR_MAGIC.as_slice())?);
    if fields.u32()? != bits || fields.u64()? != len as u64 {
        return None;
    }
    let index = fields.list(1 << 24, Fields::u128)?;
    let offsets = fields.list(1 << 24, Fields::u64)?;
    let digests = fields.list(1 << 24, Fields::u64)?;
    let bloom = fields.list(1 << 28, Fields::u64)?;
    if offsets.len() != index.len() + 1
        || bloom.is_empty()
        || bloom.len() % BLOOM_WORDS != 0
        || index.len() != len.div_ceil(BLOCK)
        || digests.len() != index.len()
        || offsets.first() != Some(&0)
    {
        return None;
    }
    let file = File::open(path).ok()?;
    if Some(&file.metadata().ok()?.len()) != offsets.last()
        || !blocks_whole(&file, &offsets, &digests)
    {
        return None;
    }
    Some(Run {
        file,
        path: path.to_owned(),
        len,
        index,
        offsets,
        bloom: Bloom { words: bloom },
    })
}

#[cfg(test)]
#[path = "fpstore_tests.rs"]
mod fpstore_tests;
