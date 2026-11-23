//! One run on disk: n sorted 96-bit fingerprints in blocks of `BLOCK`,
//! each Elias-Fano coded on its own (its first key whole, the others as
//! offsets from it), with one index entry a block kept in memory, so a
//! lookup reads one block. A Bloom filter beside it, in memory.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::os::unix::fs::FileExt;
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use rayon::prelude::*;

use crate::fp;

const BLOCK: usize = 1024;

fn key(i: u64) -> u128 {
    fp(i) >> 32
}

/// Bits appended to a byte vector, low first.
struct Bits {
    words: Vec<u64>,
}

impl Bits {
    fn new(len: usize) -> Self {
        Self { words: vec![0; len.div_ceil(64)] }
    }
    fn set(&mut self, i: usize) {
        self.words[i / 64] |= 1 << (i % 64);
    }
    fn put(&mut self, at: usize, width: u32, value: u128) {
        for b in 0..width as usize {
            if (value >> b) & 1 == 1 {
                self.set(at + b);
            }
        }
    }
}

fn get_bits(bytes: &[u8], at: usize, width: u32) -> u128 {
    let mut v = 0u128;
    for b in 0..width as usize {
        let i = at + b;
        if (bytes[i / 8] >> (i % 8)) & 1 == 1 {
            v |= 1 << b;
        }
    }
    v
}

/// A block: first key (16 bytes), count (2), low width (1), low bits,
/// then the high parts in unary.
fn encode(keys: &[u128]) -> Vec<u8> {
    let first = keys[0];
    let range = keys[keys.len() - 1] - first;
    let n = keys.len();
    let l = if range as f64 / n as f64 >= 1.0 { (range as f64 / n as f64).log2().floor() as u32 } else { 0 };
    let mut lows = Bits::new(n * l as usize);
    let highs_len = (range >> l) as usize + n + 1;
    let mut highs = Bits::new(highs_len);
    for (i, &k) in keys.iter().enumerate() {
        let d = k - first;
        lows.put(i * l as usize, l, d & ((1u128 << l) - 1));
        highs.set((d >> l) as usize + i);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&first.to_le_bytes());
    out.extend_from_slice(&(n as u16).to_le_bytes());
    out.push(l as u8);
    let lows_bytes = (n * l as usize).div_ceil(8);
    out.extend(lows.words.iter().flat_map(|w| w.to_le_bytes()).take(lows_bytes));
    out.extend(highs.words.iter().flat_map(|w| w.to_le_bytes()).take(highs_len.div_ceil(8)));
    out
}

/// Whether the block `b` holds `k`.
fn contains(b: &[u8], k: u128) -> bool {
    let first = u128::from_le_bytes(b[..16].try_into().unwrap());
    if k < first {
        return false;
    }
    let n = u16::from_le_bytes(b[16..18].try_into().unwrap()) as usize;
    let l = u32::from(b[18]);
    let lows = &b[19..];
    let highs_at = 19 + (n * l as usize).div_ceil(8);
    let highs = &b[highs_at..];
    let d = k - first;
    let (want_high, want_low) = (d >> l, d & ((1u128 << l) - 1));
    let mut i = 0usize;
    for (byte_i, &byte) in highs.iter().enumerate() {
        let mut bits = byte;
        while bits != 0 {
            let pos = byte_i * 8 + bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let high = (pos - i) as u128;
            if high > want_high {
                return false;
            }
            if high == want_high && get_bits(lows, i * l as usize, l) == want_low {
                return true;
            }
            i += 1;
            if i == n {
                return false;
            }
        }
    }
    false
}

struct Bloom {
    words: Vec<AtomicU64>,
    bits: u64,
    k: u32,
}

impl Bloom {
    fn new(n: u64, bits_per_key: u64, k: u32) -> Self {
        let bits = n * bits_per_key;
        Self { words: (0..bits.div_ceil(64)).map(|_| AtomicU64::new(0)).collect(), bits, k }
    }
    fn probes(&self, key: u128) -> impl Iterator<Item = u64> + '_ {
        let (h1, h2) = (key as u64, (key >> 64) as u64 | 1);
        (0..u64::from(self.k)).map(move |j| h1.wrapping_add(j.wrapping_mul(h2)) % self.bits)
    }
    fn add(&self, key: u128) {
        for p in self.probes(key) {
            self.words[(p / 64) as usize].fetch_or(1 << (p % 64), Ordering::Relaxed);
        }
    }
    fn may_contain(&self, key: u128) -> bool {
        self.probes(key).all(|p| self.words[(p / 64) as usize].load(Ordering::Relaxed) & (1 << (p % 64)) != 0)
    }
}

fn evict(file: &File) {
    // SAFETY: a valid descriptor; advice only.
    let r = unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
    assert_eq!(r, 0, "posix_fadvise");
}

pub fn run(n: u64, dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let t = Instant::now();
    let mut keys: Vec<u128> = (0..n).into_par_iter().map(key).collect();
    keys.par_sort_unstable();
    keys.dedup();
    println!("{} keys generated and sorted in {:.1} s", keys.len(), t.elapsed().as_secs_f64());

    let t = Instant::now();
    let blocks: Vec<Vec<u8>> = keys.par_chunks(BLOCK).map(encode).collect();
    let encode_s = t.elapsed().as_secs_f64();
    let path = dir.join("run.ef");
    let t = Instant::now();
    let mut index: Vec<(u128, u64)> = Vec::with_capacity(blocks.len());
    {
        let mut w = BufWriter::with_capacity(1 << 22, File::create(&path).unwrap());
        let mut at = 0u64;
        for (b, chunk) in blocks.iter().zip(keys.chunks(BLOCK)) {
            index.push((chunk[0], at));
            w.write_all(b).unwrap();
            at += b.len() as u64;
        }
        let f = w.into_inner().unwrap();
        f.sync_all().unwrap();
    }
    let write_s = t.elapsed().as_secs_f64();
    let size = std::fs::metadata(&path).unwrap().len();
    index.push((u128::MAX, size));
    drop(blocks);
    println!(
        "run: {:.2} GB, {:.3} bytes a key; encoded in {encode_s:.1} s ({:.0} M keys/s, 16 threads), written and synced in {write_s:.1} s ({:.2} GB/s)",
        size as f64 / 1e9,
        size as f64 / keys.len() as f64,
        keys.len() as f64 / encode_s / 1e6,
        size as f64 / write_s / 1e9
    );
    println!(
        "index in memory: {:.4} bytes a key (one 24-byte entry a block of {BLOCK})",
        (index.len() * 24) as f64 / keys.len() as f64
    );

    let t = Instant::now();
    let bloom = Bloom::new(keys.len() as u64, 10, 7);
    keys.par_iter().for_each(|&k| bloom.add(k));
    println!(
        "Bloom filter: 10 bits a key, 7 probes: {:.2} bytes a key in memory, built in {:.1} s",
        10.0 / 8.0,
        t.elapsed().as_secs_f64()
    );

    let file = File::open(&path).unwrap();
    let lookup = |k: u128| -> bool {
        let b = index.partition_point(|(first, _)| *first <= k);
        if b == 0 {
            return false;
        }
        let (from, to) = (index[b - 1].1, index[b].1);
        let mut buf = vec![0u8; (to - from) as usize];
        file.read_exact_at(&mut buf, from).unwrap();
        contains(&buf, k)
    };
    let present: Vec<u128> = (0..200_000u64).map(|i| keys[(fp(i) as usize) % keys.len()]).collect();
    let absent: Vec<u128> = (0..200_000u64).map(|i| key(n + 1 + i)).collect();

    println!("\n| Lookups | Cache | Threads | Thousand lookups/s | Found |");
    println!("| --- | --- | --- | --- | --- |");
    for (name, set) in [("present", &present), ("absent", &absent)] {
        for (cache, cold) in [("page cache", false), ("evicted", true)] {
            for threads in [1usize, 16] {
                let sample = if cold && threads == 1 { &set[..20_000] } else { &set[..] };
                if cold {
                    evict(&file);
                } else {
                    // The whole run into the page cache.
                    let mut buf = vec![0u8; 1 << 24];
                    let mut at = 0;
                    while at < size {
                        let n = buf.len().min((size - at) as usize);
                        file.read_exact_at(&mut buf[..n], at).unwrap();
                        at += n as u64;
                    }
                }
                let found = AtomicU64::new(0);
                let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
                let t = Instant::now();
                pool.install(|| {
                    sample.par_iter().for_each(|&k| {
                        if lookup(k) {
                            found.fetch_add(1, Ordering::Relaxed);
                        }
                    });
                });
                let secs = t.elapsed().as_secs_f64();
                println!(
                    "| {name} | {cache} | {threads} | {:.0} | {} of {} |",
                    sample.len() as f64 / secs / 1e3,
                    found.load(Ordering::Relaxed),
                    sample.len()
                );
            }
        }
    }

    let t = Instant::now();
    let false_pos = absent.par_iter().filter(|&&k| bloom.may_contain(k)).count();
    let secs = t.elapsed().as_secs_f64();
    let all_present = present.par_iter().all(|&k| bloom.may_contain(k));
    println!(
        "\nBloom filter on {} absent keys: {false_pos} false positives ({:.2}%), {:.1} M checks/s on 16 threads; every present key passes: {all_present}",
        absent.len(),
        100.0 * false_pos as f64 / absent.len() as f64,
        absent.len() as f64 / secs / 1e6
    );
    drop(file);
    std::fs::remove_file(&path).unwrap();
}
