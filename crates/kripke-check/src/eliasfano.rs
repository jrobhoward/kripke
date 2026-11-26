//! Elias-Fano coding of a block of sorted keys, as the fingerprint store
//! writes its runs (ROADMAP K3c).
//!
//! A block's first key is kept in the run's index; the others are coded
//! as their distances from it, `v_1 < v_2 < ... < v_m`, each split into
//! `l` low bits, written as they are, and the high part `v >> l`, written
//! in unary as the gap from the one before: that many zeros and a one.
//! With `l` the floor of `log2(u / m)`, `u` the largest distance plus one,
//! a key takes about `l + 2` bits, where a fixed width takes all the
//! key's bits. The block is one byte of `l`; then, for every [`SAMPLE`]th
//! distance, two bytes of where its unary code starts among the high
//! bits, so that a lookup scans at most [`SAMPLE`] of them; then the low
//! bits, then the high bits, each from the least significant bit of a
//! byte up.

// A cast that could lose bits says why it does not.
#![warn(clippy::cast_possible_truncation)]

/// Distances between the high bits' samples.
const SAMPLE: usize = 64;

/// Appends to `out` the block of `keys`, sorted and distinct, without its
/// first key, which the caller keeps.
pub(crate) fn encode(keys: &[u128], out: &mut Vec<u8>) {
    let Some((&first, rest)) = keys.split_first() else {
        return;
    };
    let m = rest.len() as u128;
    let largest = rest.last().map_or(0, |&k| k - first);
    let low = low_bits(largest, m);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a block's low bits are fewer than 128, the keys' width"
    )]
    let low_byte = low as u8;
    out.push(low_byte);
    let mut lows = Bits::default();
    for &k in rest {
        lows.push(k - first, low);
    }
    let mut highs = Bits::default();
    let mut samples = Vec::new();
    let mut high_before = 0;
    for (i, &k) in rest.iter().enumerate() {
        if i > 0 && i.is_multiple_of(SAMPLE) {
            samples.push(u16::try_from(highs.len).unwrap_or(u16::MAX));
        }
        let high = (k - first) >> low;
        highs.unary(high - high_before);
        high_before = high;
    }
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    // The high bits from a byte boundary, after the low bits.
    out.extend_from_slice(&lows.bytes);
    out.extend_from_slice(&highs.bytes);
}

/// Whether `key` is in the block coded in `bytes`, whose first key is
/// `first` and which holds `n` keys with it; `None` when `bytes` is not
/// such a block. The high parts are compared first, and a distance's low
/// bits read only where its high part is the key's.
pub(crate) fn contains(bytes: &[u8], first: u128, n: usize, key: u128) -> Option<bool> {
    if key <= first {
        return Some(key == first);
    }
    let m = n.checked_sub(1)?;
    if m == 0 {
        return Some(false);
    }
    let (&low, body) = bytes.split_first()?;
    let low = u32::from(low);
    if low > 127 {
        return None;
    }
    let target = key - first;
    let (want_high, want_low) = (target >> low, target & mask(low));
    let (samples, lows, highs) = split(body, m, low)?;
    // The last sample before which every high part is below the key's:
    // the high part before distance `i` is the zeros so far, the bits
    // before its code less the `i` ones.
    let mut start = (0usize, 0usize);
    for (j, &pos) in samples.iter().enumerate() {
        let i = (j + 1) * SAMPLE;
        let before = (pos as usize).checked_sub(i)?;
        if before as u128 >= want_high {
            break;
        }
        start = (i, pos as usize);
    }
    let mut reader = Unary::new(highs, start.1);
    let mut high = (start.1 - start.0) as u128;
    for i in start.0..m {
        high += reader.next_gap()?;
        if high < want_high {
            continue;
        }
        if high > want_high {
            return Some(false);
        }
        let got = read(lows, i * low as usize, low)?;
        if got >= want_low {
            return Some(got == want_low);
        }
    }
    Some(false)
}

/// A block's samples, low bits and high bits, for `m` distances of `low`
/// low bits.
fn split(body: &[u8], m: usize, low: u32) -> Option<(Vec<u16>, &[u8], &[u8])> {
    let count = (m - 1) / SAMPLE;
    let (head, rest) = body.split_at_checked(count * 2)?;
    let samples = head
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let (lows, highs) = rest.split_at_checked((m * low as usize).div_ceil(8))?;
    Some((samples, lows, highs))
}

/// Every key of the block coded in `bytes`, its first key `first` among
/// them; `None` when `bytes` is not such a block.
#[cfg(test)]
pub(crate) fn keys(bytes: &[u8], first: u128, n: usize) -> Option<Vec<u128>> {
    let mut out = vec![first];
    decode(bytes, n, |v| {
        out.push(first + v);
        false
    })?;
    Some(out)
}

/// The low bits for `m` distances up to `largest`.
fn low_bits(largest: u128, m: u128) -> u32 {
    if m == 0 {
        return 0;
    }
    let ratio = (largest + 1) / m;
    if ratio == 0 { 0 } else { ratio.ilog2() }
}

/// Calls `each` with the block's distances in order until it returns
/// `true`; `None` when `bytes` ends early or is not a block of `n` keys.
#[cfg(test)]
fn decode(bytes: &[u8], n: usize, mut each: impl FnMut(u128) -> bool) -> Option<()> {
    let m = n.checked_sub(1)?;
    if m == 0 {
        return Some(());
    }
    let (&low, body) = bytes.split_first()?;
    let low = u32::from(low);
    if low > 127 {
        return None;
    }
    let (_, lows, highs) = split(body, m, low)?;
    let mut reader = Unary::new(highs, 0);
    let mut high = 0u128;
    for i in 0..m {
        high += reader.next_gap()?;
        let got = read(lows, i * low as usize, low)?;
        if each((high << low) | got) {
            break;
        }
    }
    Some(())
}

fn mask(len: u32) -> u128 {
    if len >= 128 {
        u128::MAX
    } else {
        (1u128 << len) - 1
    }
}

/// The high part's unary gaps, read a byte at a time.
struct Unary<'b> {
    bytes: &'b [u8],
    at: usize,
}

impl<'b> Unary<'b> {
    fn new(bytes: &'b [u8], at: usize) -> Self {
        Self { bytes, at }
    }

    /// The zeros before the next one, which it passes.
    fn next_gap(&mut self) -> Option<u128> {
        let mut zeros = 0u128;
        loop {
            let byte = *self.bytes.get(self.at / 8)? >> (self.at % 8);
            if byte != 0 {
                let z = byte.trailing_zeros() as usize;
                zeros += z as u128;
                self.at += z + 1;
                return Some(zeros);
            }
            let rest = 8 - self.at % 8;
            zeros += rest as u128;
            self.at += rest;
        }
    }
}

/// `len` bits of `bytes` from bit `at`, the first the least significant,
/// a byte at a time.
fn read(bytes: &[u8], at: usize, len: u32) -> Option<u128> {
    let mut v = 0u128;
    let mut got = 0u32;
    let mut p = at;
    while got < len {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a bit's place in its byte, below 8"
        )]
        let shift = (p % 8) as u32;
        let take = (8 - shift).min(len - got);
        let byte = u128::from(*bytes.get(p / 8)? >> shift) & mask(take);
        v |= byte << got;
        got += take;
        p += take as usize;
    }
    Some(v)
}

/// Bits written from the least significant bit of each byte up.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    len: usize,
}

impl Bits {
    fn bit(&mut self, one: bool) {
        if self.len.is_multiple_of(8) {
            self.bytes.push(0);
        }
        if one && let Some(last) = self.bytes.last_mut() {
            *last |= 1 << (self.len % 8);
        }
        self.len += 1;
    }

    /// The low `len` bits of `v`, the least significant first, a byte at
    /// a time.
    fn push(&mut self, v: u128, len: u32) {
        let mut got = 0;
        while got < len {
            if self.len.is_multiple_of(8) {
                self.bytes.push(0);
            }
            #[expect(
                clippy::cast_possible_truncation,
                reason = "a bit's place in its byte, below 8"
            )]
            let shift = (self.len % 8) as u32;
            let take = (8 - shift).min(len - got);
            #[expect(
                clippy::cast_possible_truncation,
                reason = "at most the eight bits the mask keeps"
            )]
            let part = ((v >> got) & mask(take)) as u8;
            if let Some(last) = self.bytes.last_mut() {
                *last |= part << shift;
            }
            self.len += take as usize;
            got += take;
        }
    }

    /// `zeros` zeros and a one.
    fn unary(&mut self, zeros: u128) {
        for _ in 0..zeros {
            self.bit(false);
        }
        self.bit(true);
    }
}

#[cfg(test)]
#[path = "eliasfano_tests.rs"]
mod eliasfano_tests;
