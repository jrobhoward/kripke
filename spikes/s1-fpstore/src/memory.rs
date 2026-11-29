//! In-memory sets: a quotient table against sharded `HashSet`s.
//!
//! The stream: for j in 0..n, insert fp(j), and for odd j also fp(j / 2),
//! an earlier fingerprint again: n distinct of 1.5 n inserts, about the
//! ratio of TLC's generated to distinct states on kripke's first models.
//! Threads take blocks of the stream in turn, as workers take states.

use std::collections::HashSet;
use std::hash::{BuildHasher, BuildHasherDefault, Hasher};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use crate::fp;

pub trait Set: Sync {
    /// Inserts `fp`; whether it was new.
    fn insert(&self, fp: u128) -> bool;
    fn bytes(&self) -> usize;
}

/// `HashSet`s in 256 shards by the top byte, each behind a mutex.
pub struct Sharded<S> {
    shards: Vec<Mutex<HashSet<u128, S>>>,
}

impl<S: BuildHasher + Default + Send> Sharded<S> {
    pub fn new(n: u64) -> Self {
        let per = (n as usize / 256) * 11 / 10;
        Self {
            shards: (0..256)
                .map(|_| Mutex::new(HashSet::with_capacity_and_hasher(per, S::default())))
                .collect(),
        }
    }
}

impl<S: BuildHasher + Send> Set for Sharded<S> {
    fn insert(&self, fp: u128) -> bool {
        self.shards[(fp >> 120) as usize].lock().unwrap().insert(fp)
    }
    fn bytes(&self) -> usize {
        // hashbrown: 16 bytes a bucket and one control byte.
        self.shards.iter().map(|s| s.lock().unwrap().capacity() * 8 / 7 * 17).sum()
    }
}

/// A hasher that takes a fingerprint's own bits: they are random already.
#[derive(Default)]
pub struct Identity(u64);

impl Hasher for Identity {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(b);
        }
    }
    fn write_u128(&mut self, x: u128) {
        self.0 = (x as u64) ^ ((x >> 64) as u64);
    }
}

/// Open addressing on 2^bits slots of 8 bytes: a fingerprint's top `bits`
/// bits are its home slot, the next 62 are kept, bit 62 marks a slot
/// taken. Linear probing; an insert is one compare-and-swap.
pub struct Quotient {
    slots: Box<[AtomicU64]>,
    bits: u32,
}

const TAKEN: u64 = 1 << 62;
const REM: u64 = TAKEN - 1;

impl Quotient {
    pub fn new(bits: u32) -> Self {
        let slots = (0..1usize << bits).map(|_| AtomicU64::new(0)).collect();
        Self { slots, bits }
    }

    /// The expected number of taken slots a lookup of a fingerprint not
    /// in the table compares: from a uniform home slot to the next empty.
    pub fn mean_probe(&self) -> f64 {
        let n = self.slots.len();
        let taken = |i: usize| self.slots[i % n].load(Ordering::Relaxed) != 0;
        let start = (0..n).find(|&i| !taken(i)).unwrap();
        // Each run of r taken slots is the start of r lookups comparing
        // r, r - 1, ..., 1 slots; the other slots compare none.
        let (mut total, mut run) = (0u128, 0u128);
        for k in 1..=n {
            if taken(start + k) {
                run += 1;
            } else {
                total += run * (run + 1) / 2;
                run = 0;
            }
        }
        total as f64 / n as f64
    }

    pub fn taken(&self) -> u64 {
        self.slots.iter().filter(|s| s.load(Ordering::Relaxed) != 0).count() as u64
    }
}

impl Set for Quotient {
    fn insert(&self, fp: u128) -> bool {
        let mask = self.slots.len() - 1;
        let mut i = (fp >> (128 - self.bits)) as usize;
        let want = ((fp >> (128 - self.bits - 62)) as u64 & REM) | TAKEN;
        loop {
            let mut cur = self.slots[i].load(Ordering::Acquire);
            if cur == 0 {
                match self.slots[i].compare_exchange(0, want, Ordering::AcqRel, Ordering::Acquire) {
                    Ok(_) => return true,
                    Err(actual) => cur = actual,
                }
            }
            if cur == want {
                return false;
            }
            i = (i + 1) & mask;
        }
    }
    fn bytes(&self) -> usize {
        self.slots.len() * 8
    }
}

/// Runs the stream through `set` on `threads` threads: seconds, and how
/// many inserts said new.
pub fn drive(set: &dyn Set, n: u64, threads: usize) -> (f64, u64) {
    const BLOCK: usize = 1 << 16;
    let next = AtomicUsize::new(0);
    let new = AtomicU64::new(0);
    let start = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut mine = 0;
                loop {
                    let from = next.fetch_add(BLOCK, Ordering::Relaxed) as u64;
                    if from >= n {
                        break;
                    }
                    for j in from..(from + BLOCK as u64).min(n) {
                        mine += u64::from(set.insert(fp(j)));
                        if j % 2 == 1 {
                            mine += u64::from(set.insert(fp(j / 2)));
                        }
                    }
                }
                new.fetch_add(mine, Ordering::Relaxed);
            });
        }
    });
    (start.elapsed().as_secs_f64(), new.load(Ordering::Relaxed))
}

fn report(name: &str, n: u64, threads: usize, secs: f64, new: u64, bytes: usize) {
    let inserts = n as f64 * 1.5;
    println!(
        "| {name} | {threads} | {:.1} | {:.1} | {} | {:.1} |",
        inserts / secs / 1e6,
        secs,
        n as i64 - new as i64,
        bytes as f64 / n as f64
    );
}

fn header(n: u64) {
    println!("\n{n} distinct, {} inserts\n", n * 3 / 2);
    println!("| Set | Threads | Million inserts/s | Seconds | Wrong answers | Bytes an entry |");
    println!("| --- | --- | --- | --- | --- | --- |");
}

pub fn all(n: u64, threads: &[usize]) {
    let bits = (n as f64 / 0.75).log2().ceil() as u32;
    header(n);
    for &t in threads {
        let q = Quotient::new(bits);
        let (secs, new) = drive(&q, n, t);
        report(&format!("quotient, 2^{bits} slots"), n, t, secs, new, q.bytes());
    }
    for &t in threads {
        let s = Sharded::<BuildHasherDefault<Identity>>::new(n);
        let (secs, new) = drive(&s, n, t);
        report("HashSet x256, identity hash", n, t, secs, new, s.bytes());
    }
    for &t in threads {
        let s = Sharded::<std::hash::RandomState>::new(n);
        let (secs, new) = drive(&s, n, t);
        report("HashSet x256, SipHash", n, t, secs, new, s.bytes());
    }
}

pub fn quotient_only(n: u64, bits: u32, threads: &[usize]) {
    header(n);
    let mut last = None;
    for &t in threads {
        let q = Quotient::new(bits);
        let (secs, new) = drive(&q, n, t);
        report(&format!("quotient, 2^{bits} slots"), n, t, secs, new, q.bytes());
        last = Some(q);
    }
    if let Some(q) = last {
        let load = q.taken() as f64 / (1u64 << bits) as f64;
        let probe = q.mean_probe();
        // A lookup of a new fingerprint compares `probe` slots, each equal
        // with probability 2^-62; a b-bit set of n entries would be wrong
        // with probability n 2^-b, so b = 62 + log2(n / probe).
        let bits_eff = 62.0 + (n as f64 / probe).log2();
        println!("\nload {load:.3}, mean slots a new lookup compares {probe:.2}, so about {bits_eff:.1} bits an entry");
    }
}
