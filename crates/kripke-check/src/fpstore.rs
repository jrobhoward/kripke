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
//! reads one block.
//!
//! Phase 1 of a batch asks [`FpStore::seen`] on the workers, in memory
//! and on disk; phase 2 inserts, in TLC's order, the successors phase 1
//! did not find. Runs are written only between batches, so phase 1's
//! answers about the disk hold for the whole batch.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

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
const BLOOM_PROBES: u64 = 7;

/// The fewest bits a table has, so that keys keep 59 or more; a table
/// that small serves tests.
pub(crate) const MIN_BITS: u32 = 4;

/// TLC's default share of physical memory for fingerprints (`-fpmem`).
pub const FPMEM: f64 = 0.25;

/// The bits of a table of 8-byte slots that takes at most `fraction` of
/// physical memory (read from `/proc/meminfo`; 8 GB where it cannot be).
#[must_use]
pub fn table_bits(fraction: f64) -> u32 {
    let total = fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|l| l.strip_prefix("MemTotal:"))
                .and_then(|rest| {
                    rest.trim()
                        .trim_end_matches("kB")
                        .trim()
                        .parse::<u64>()
                        .ok()
                })
        })
        .map_or(8u64 << 30, |kb| kb * 1024);
    let bytes = (total as f64 * fraction.clamp(0.0, 1.0)) as u64;
    (bytes / 8).max(1).ilog2().clamp(MIN_BITS, 40)
}

fn io_error(path: &Path, e: &io::Error) -> String {
    format!("{}: {e}", path.display())
}

/// Where a fingerprint was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Seen {
    No,
    Memory,
    Disk,
}

/// Open addressing with linear probing on 2^`bits` slots, written by one
/// thread at a time.
struct Table {
    slots: Vec<u64>,
    bits: u32,
    len: usize,
}

impl Table {
    fn new(bits: u32) -> Self {
        Self {
            slots: vec![0; 1 << bits],
            bits,
            len: 0,
        }
    }

    fn mask(&self) -> usize {
        self.slots.len() - 1
    }

    fn home(&self, fp: Fingerprint) -> usize {
        (fp >> (128 - self.bits)) as usize
    }

    fn rem(&self, fp: Fingerprint) -> u64 {
        (fp >> (128 - self.bits - REM_BITS)) as u64 & REM
    }

    fn contains(&self, fp: Fingerprint) -> bool {
        let (mut i, want) = (self.home(fp), self.rem(fp) | TAKEN);
        for _ in 0..=DISP_MAX {
            let slot = self.slots[i];
            if slot == 0 {
                return false;
            }
            if slot & (TAKEN | REM) == want {
                return true;
            }
            i = (i + 1) & self.mask();
        }
        false
    }

    /// Inserts `fp`: `Some(true)` if new, `Some(false)` if there, `None`
    /// if no slot within reach of its home is free.
    fn insert(&mut self, fp: Fingerprint) -> Option<bool> {
        let (mut i, want) = (self.home(fp), self.rem(fp) | TAKEN);
        for d in 0..=DISP_MAX {
            let slot = self.slots[i];
            if slot == 0 {
                self.slots[i] = want | (d << DISP_SHIFT);
                self.len += 1;
                return Some(true);
            }
            if slot & (TAKEN | REM) == want {
                return Some(false);
            }
            i = (i + 1) & self.mask();
        }
        None
    }

    /// The key of the entry in slot `i`, if any: its home slot's bits and
    /// the bits kept.
    fn key_at(&self, i: usize) -> Option<u128> {
        let slot = self.slots[i];
        if slot == 0 {
            return None;
        }
        let disp = ((slot >> DISP_SHIFT) & DISP_MAX) as usize;
        let home = i.wrapping_sub(disp) & self.mask();
        Some(((home as u128) << REM_BITS) | u128::from(slot & REM))
    }
}

/// A run's file: keys in order, `width` bytes each, little-endian.
struct Run {
    file: File,
    path: PathBuf,
    len: usize,
    width: usize,
    /// The first key of each block.
    index: Vec<u128>,
    bloom: Vec<u64>,
}

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// The Bloom filter's bit positions of `key`, in a filter of `bits` bits.
fn probes(key: u128, bits: u64) -> impl Iterator<Item = u64> {
    let h1 = mix(key as u64 ^ mix((key >> 64) as u64));
    let h2 = mix(h1) | 1;
    (0..BLOOM_PROBES).map(move |i| h1.wrapping_add(i.wrapping_mul(h2)) % bits)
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
    fn decode(&self, bytes: &[u8]) -> u128 {
        let mut full = [0u8; 16];
        full[..self.width].copy_from_slice(bytes);
        u128::from_le_bytes(full)
    }

    fn contains(&self, key: u128) -> Result<bool, String> {
        let bits = self.bloom.len() as u64 * 64;
        for p in probes(key, bits) {
            if self.bloom[(p / 64) as usize] & (1 << (p % 64)) == 0 {
                return Ok(false);
            }
        }
        let block = self.index.partition_point(|&first| first <= key);
        let Some(block) = block.checked_sub(1) else {
            return Ok(false);
        };
        let start = block * BLOCK;
        let n = BLOCK.min(self.len - start);
        let mut bytes = vec![0u8; n * self.width];
        read_at(&self.file, &mut bytes, (start * self.width) as u64)
            .map_err(|e| io_error(&self.path, &e))?;
        let at = |i: usize| self.decode(&bytes[i * self.width..(i + 1) * self.width]);
        let (mut lo, mut hi) = (0, n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            match at(mid).cmp(&key) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Ok(true),
            }
        }
        Ok(false)
    }
}

/// Writes a run from keys given in increasing order.
struct RunWriter {
    out: BufWriter<File>,
    path: PathBuf,
    width: usize,
    len: usize,
    index: Vec<u128>,
    bloom: Vec<u64>,
}

impl RunWriter {
    /// A writer for a run of `expected` keys, whose Bloom filter is sized
    /// for them.
    fn create(path: PathBuf, width: usize, expected: usize) -> Result<Self, String> {
        let file = File::create(&path).map_err(|e| io_error(&path, &e))?;
        Ok(Self {
            out: BufWriter::with_capacity(1 << 20, file),
            path,
            width,
            len: 0,
            index: Vec::new(),
            bloom: vec![0u64; (expected * BLOOM_BITS).div_ceil(64).max(1)],
        })
    }

    fn push(&mut self, key: u128) -> Result<(), String> {
        if self.len.is_multiple_of(BLOCK) {
            self.index.push(key);
        }
        self.out
            .write_all(&key.to_le_bytes()[..self.width])
            .map_err(|e| io_error(&self.path, &e))?;
        let bits = self.bloom.len() as u64 * 64;
        for p in probes(key, bits) {
            self.bloom[(p / 64) as usize] |= 1 << (p % 64);
        }
        self.len += 1;
        Ok(())
    }

    fn finish(mut self) -> Result<Run, String> {
        self.out.flush().map_err(|e| io_error(&self.path, &e))?;
        let file = File::open(&self.path).map_err(|e| io_error(&self.path, &e))?;
        Ok(Run {
            file,
            path: self.path,
            len: self.len,
            width: self.width,
            index: self.index,
            bloom: self.bloom,
        })
    }
}

/// The set of fingerprints seen.
pub(crate) struct FpStore {
    /// Whole fingerprints, until the table is made.
    small: HashSet<Fingerprint, Folded>,
    table: Option<Table>,
    /// Fingerprints the table could not place.
    overflow: HashSet<Fingerprint, Folded>,
    runs: Vec<Run>,
    /// The table's bits.
    bits: u32,
    /// The run's directory; `None` keeps every fingerprint in memory.
    dir: Option<PathBuf>,
    len: u64,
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
    /// removed when the first is written.
    pub(crate) fn new(bits: u32, dir: Option<PathBuf>) -> Self {
        Self {
            small: HashSet::default(),
            table: None,
            overflow: HashSet::default(),
            runs: Vec::new(),
            bits: bits.clamp(MIN_BITS, 40),
            dir,
            len: 0,
        }
    }

    /// Fingerprints in the set.
    #[cfg(test)]
    pub(crate) fn len(&self) -> u64 {
        self.len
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
            None => self.small.contains(&fp),
            Some(t) => t.contains(fp) || self.overflow.contains(&fp),
        }
    }

    /// Whether `fp` is in the set, and where.
    ///
    /// # Errors
    ///
    /// A message naming a run that could not be read.
    pub(crate) fn seen(&self, fp: Fingerprint) -> Result<Seen, String> {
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

    /// Adds `fp`, which is not on disk; whether it was new.
    pub(crate) fn insert(&mut self, fp: Fingerprint) -> bool {
        let new = match &mut self.table {
            None => self.small.insert(fp),
            Some(t) => match t.insert(fp) {
                Some(new) => new,
                None => self.overflow.insert(fp),
            },
        };
        if new {
            self.len += 1;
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
    pub(crate) fn between_batches(&mut self) -> Result<(), String> {
        let slots = 1usize << self.bits;
        if self.table.is_none() && self.small.len() >= slots / 4 {
            let mut table = Table::new(self.bits);
            for &fp in &self.small {
                if table.insert(fp).is_none() {
                    self.overflow.insert(fp);
                }
            }
            self.small = HashSet::default();
            self.table = Some(table);
        }
        let full = self
            .table
            .as_ref()
            .is_some_and(|t| t.len >= slots / 4 * 3 || !self.overflow.is_empty());
        if full && self.dir.is_some() {
            self.spill()?;
        }
        Ok(())
    }

    /// Writes the table and the fingerprints beside it as a run, and
    /// empties them.
    fn spill(&mut self) -> Result<(), String> {
        let Some(dir) = self.dir.clone() else {
            return Ok(());
        };
        let Some(table) = self.table.as_mut() else {
            return Ok(());
        };
        fs::create_dir_all(&dir).map_err(|e| io_error(&dir, &e))?;
        if self.runs.is_empty() {
            remove_runs(&dir);
        }
        let path = dir.join(format!("fp-{}.bin", self.runs.len()));
        let width = (self.bits + REM_BITS).div_ceil(8) as usize;
        let mut writer = RunWriter::create(path, width, table.len + self.overflow.len())?;
        let shift = 128 - (self.bits + REM_BITS);
        let mut extra: Vec<u128> = self.overflow.iter().map(|fp| fp >> shift).collect();
        extra.sort_unstable();
        // Slots in order give keys in order of home slot, each at most
        // DISP_MAX past its home (wrapping past the end): keys are sorted
        // a chunk of homes at a time.
        let slots = table.slots.len();
        let chunk = (1usize << 16).min(slots);
        let mut buf: Vec<u128> = Vec::new();
        let mut extra_at = 0;
        for start in (0..slots).step_by(chunk) {
            let end = start + chunk;
            buf.clear();
            // An entry lies at or past its home slot, or wrapped past the
            // end to before it; slots past the end are read again as the
            // first ones, for the wrapped entries alone.
            let reach = (end + DISP_MAX as usize).min(slots + (DISP_MAX as usize).min(slots));
            for j in start..reach {
                let i = j % slots;
                if let Some(key) = table.key_at(i) {
                    let home = (key >> REM_BITS) as usize;
                    if (start..end).contains(&home) && (home <= i) == (j < slots) {
                        buf.push(key);
                    }
                }
            }
            let last = (end as u128) << REM_BITS;
            while extra_at < extra.len() && extra[extra_at] < last {
                buf.push(extra[extra_at]);
                extra_at += 1;
            }
            buf.sort_unstable();
            for &key in &buf {
                writer.push(key)?;
            }
        }
        self.runs.push(writer.finish()?);
        table.slots.fill(0);
        table.len = 0;
        self.overflow = HashSet::default();
        Ok(())
    }
}

/// Removes the run files `fp-N.bin` an earlier run left in `dir`.
fn remove_runs(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if let Some(n) = name
            .strip_prefix("fp-")
            .and_then(|r| r.strip_suffix(".bin"))
            && n.chars().all(|c| c.is_ascii_digit())
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
#[path = "fpstore_tests.rs"]
mod fpstore_tests;
