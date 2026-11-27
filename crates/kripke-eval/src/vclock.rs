// Adapted from CommunityModules' `tlc2.overrides.VectorClocks`
// (`causalOrder`), https://github.com/tlaplus/CommunityModules, MIT license
// (LICENSES/CommunityModules-MIT.txt). Copyright (c) 2023 Microsoft
// Research, Copyright (c) 2023 Oracle and/or its affiliates. TLC's
// fingerprints and polynomials from TLC's `tlc2.util.FP64`,
// https://github.com/tlaplus/tlaplus, MIT license (LICENSES/tlaplus-MIT.txt).
// Copyright (c) 199? HP Corporation, Copyright (c) 2003 Microsoft
// Corporation, Copyright (c) 2023 Linux Foundation.

//! VectorClocks' `CausalOrder(log, clock, node, domain)` as TLC's Java
//! override (`tlc2.overrides.VectorClocks`, CommunityModules, MIT) computes
//! it: each node's lines sorted by the node's own clock, a graph of which
//! line must come before which, then lines taken from the heads of the
//! nodes' lists while they have nothing before them. The TLA+ definition,
//! a `CHOOSE` over every function from the log's indices to its lines,
//! cannot be evaluated on a log of any length.
//!
//! The override visits the nodes in the order of a Java `HashMap` keyed by
//! TLC's values, so which of two unrelated lines comes first follows TLC's
//! hash code of the node identifiers: the 64-bit fingerprint of the value
//! under the run's irreducible polynomial (`-fp`), its halves combined
//! (`tlc2.util.FP64`, `tlc2.value.impl.Value.hashCode`). That is
//! reproduced here for strings, integers and booleans, so the order (and
//! with it the states a trace check generates) is TLC's at the same `-fp`.
//! TLC hashes a model value by its interned token, which kripke does not
//! number as TLC does: such identifiers are refused.

/// TLC's 131 irreducible polynomials of degree 64 (`FP64.Polys`), the one
/// a run uses chosen by `-fp`.
const POLYS: [u64; 131] = [
    0x911498ae0e66bad6,
    0xda8a0ba66dae0181,
    0xc02f176b8f268d9f,
    0xd617bb1220fc7812,
    0xc6fd951ad34f9f74,
    0xdd1897bd991704d4,
    0xf5394c541cbfd343,
    0xb1dded37b5c7b8f7,
    0xb713ff61039dc632,
    0xdfb340cb2fb03d43,
    0xbc3e7e4c5ecb76a3,
    0xdbb4b1349cd7058a,
    0xf53e9dcb9e915cdf,
    0xca5f58e90dd01848,
    0x80e7ff4406891aa1,
    0xab541bf881fa8571,
    0xbf274e07ac5499d5,
    0x939b1ea933040a4e,
    0xb791a595448d75b1,
    0x8bf88d6ef85563a2,
    0xecb33ec339513a53,
    0xfa2d3e722db5208a,
    0xb4e2058aac479d24,
    0xafbd6474e7213b82,
    0x98c1694d14ffaeef,
    0xe188fb5c0a125e24,
    0xfa71cc3865487d80,
    0x891135f7c1c94569,
    0xcf77cdd16d22e3e6,
    0xeb5e3a1d2e2bb4b5,
    0x92f7f5b69cd00c55,
    0xa9fbbe40ca3b9ae9,
    0x84a7b33d85295bde,
    0xebd4680dbb6fdee2,
    0xa31fc46a0583b4d0,
    0xa792c94f15de3e49,
    0xd9d60a9feff4521a,
    0x9227ba31dfdda04b,
    0xfb4c89c607ce162d,
    0xa89b3b2e01479cc0,
    0xb35a0c2a28b89f7d,
    0x91d0b700b99d9ec2,
    0xf0646bbda05020b0,
    0xcb5d5f63ce043056,
    0xd276b6a04f42a1b8,
    0xbc1a7a7dbfeb47a3,
    0xe138acff7a963036,
    0xed860223c1557ee7,
    0x9b2491e980150ab6,
    0xe7e03dd8a5b4e59e,
    0xaaa3f5eac516783c,
    0xfe78cc267a724180,
    0xc22519a21edfac64,
    0xcdb2941933fec60f,
    0xc5f485551ef38aa1,
    0xa19293d250bd3335,
    0xa4d4c215a50b7afe,
    0xc1155176406a5070,
    0xecadaa8200e123ec,
    0xbacfe629d58b2f08,
    0xded991082148cb42,
    0x9a0ccbe5deaa88db,
    0x9a83246f342061bb,
    0xb71482842297ab05,
    0xf2407eeb997592bd,
    0xb7b43d4b5c4c4bcc,
    0xb339a2568221ffe7,
    0xdb4b6b379446ef9e,
    0xe43c205bb5c0b2b6,
    0xe8e1d141f19d6db0,
    0xd19e8710a4ea1c86,
    0x9704cecfa8d6d07b,
    0xb0a35716162c3f26,
    0xa2a68c0cf56390ac,
    0xe4a74bc601c95b46,
    0xe668fff675595e56,
    0xe0ea77ebe06fabbb,
    0xa8bb94f585279523,
    0xbeb667b42b684f21,
    0xd7b65410189e28af,
    0x85722037beffc5b9,
    0xe7e7c5f773426204,
    0xa5fd0cc8e060c6f4,
    0xb8f91ee9065dcf95,
    0xb4047008040f8b50,
    0xecb9ab6291c8cfcc,
    0xe08bb9b70caad6df,
    0xd6e086a301d95d56,
    0xf6a808f5f3fb9da3,
    0xfa74b8a8ef86fbc5,
    0xa0b6b33ba9e6381c,
    0x8c78703427873dbb,
    0xc5516ea423011021,
    0xb075cce8528ae7e2,
    0x92e4a37979e2b13b,
    0xafc9ab000ed81026,
    0xf1873f2a861a518a,
    0xf885d6b35770192c,
    0xd2a82f27f71f5f7e,
    0xd5e7a4dd8beb2d9f,
    0xbab9e7e65dc23e0f,
    0xd5fc877c0bdf5b85,
    0xab428169b9f31c02,
    0xb7b1351f9266d3ea,
    0xfad564914328f635,
    0x9623ecb1000db9bd,
    0x88d371ec6644c892,
    0xd0a71270573e271c,
    0xbd200d763f9d81b4,
    0x8484fd96374bf2ea,
    0xe0d0810749432294,
    0x8ebe9dadc88658ba,
    0xf6268c58993ae542,
    0xd6cc88fed0d359c9,
    0xbcaddb8d40a16690,
    0x92817c6db421cbf6,
    0xac63721120a371b5,
    0xd6cc137fdced0820,
    0xf1c5fbaebb617bd7,
    0xac35d78c765237a5,
    0xbd0a471fa9a23116,
    0x943a7031b946a5ae,
    0xe4e83520cb1aaebb,
    0xe92a4b73246dd124,
    0xafc1e070787c4c86,
    0xdfe84d42cf06286b,
    0x8b29ec962e4b964b,
    0x807eb5de812ede0f,
    0xa3cd71299c8b3bfd,
    0x845b8031ef886f35,
    0x91f5a5fa9c5515a5,
];

/// TLC's 64-bit fingerprints under one polynomial (`tlc2.util.FP64`).
pub(crate) struct Fp64 {
    poly: u64,
    table: [u64; 256],
}

impl Fp64 {
    /// Under polynomial `index` of TLC's table (`-fp`), taken modulo its
    /// length.
    pub(crate) fn new(index: u64) -> Self {
        let i = usize::try_from(index % POLYS.len() as u64).unwrap_or(0);
        let poly = POLYS[i];
        let mut powers = [0u64; 72];
        let mut t = 1u64 << 63;
        for p in &mut powers {
            *p = t;
            t = (t >> 1) ^ if t & 1 == 0 { 0 } else { poly };
        }
        let mut table = [0u64; 256];
        for (i, slot) in table.iter_mut().enumerate() {
            *slot = (0..8)
                .filter(|j| i & (1 << j) != 0)
                .fold(0, |v, j| v ^ powers[71 - j]);
        }
        Self { poly, table }
    }

    fn byte(&self, fp: u64, b: u32) -> u64 {
        // Only the low byte of `b ^ fp` indexes the table.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "Java's l2i: the low 32 bits"
        )]
        let low = fp as u32;
        (fp >> 8) ^ self.table[((b ^ low) & 0xff) as usize]
    }

    fn int(&self, mut fp: u64, x: i32) -> u64 {
        let mut x = x.cast_unsigned();
        for _ in 0..4 {
            fp = self.byte(fp, x & 0xff);
            x >>= 8;
        }
        fp
    }

    /// TLC's `Value.hashCode()` of a string, an integer or a boolean:
    /// `fingerPrint(FP64.New())`, its two halves combined.
    pub(crate) fn hash_code(&self, v: Key<'_>) -> i32 {
        let fp = match v {
            // BOOLVALUE, then 't' or 'f'.
            Key::Bool(b) => self.byte(self.byte(self.poly, 0), if b { 't' } else { 'f' } as u32),
            // INTVALUE, then its four bytes.
            Key::Int(n) => self.int(self.byte(self.poly, 1), n),
            // STRINGVALUE, its length in UTF-16 units, then each unit.
            Key::Str(s) => {
                let len = s.encode_utf16().count();
                let fp = self.byte(self.poly, 3);
                let fp = self.int(fp, i32::try_from(len).unwrap_or(i32::MAX));
                s.encode_utf16()
                    .fold(fp, |fp, c| self.byte(fp, u32::from(c)))
            }
        };
        #[expect(clippy::cast_possible_truncation, reason = "Java's l2i of each half")]
        let (hi, lo) = ((fp >> 32) as u32, fp as u32);
        (hi ^ lo).cast_signed()
    }
}

/// A node identifier TLC's hash code is reproduced for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key<'s> {
    Bool(bool),
    Int(i32),
    Str(&'s str),
}

/// The order in which a Java `HashMap` (default capacity and load factor)
/// iterates keys with these hash codes, added in this order by
/// `computeIfAbsent`, as the override adds the nodes: by bucket, and within
/// a bucket the last added first (`computeIfAbsent` puts a new key at the
/// head of its bucket, where `put` appends it), the table grown before a
/// key is added once it holds more than three quarters of its capacity.
/// `None` when a bucket would turn into a tree (a ninth key in one bucket
/// of a table of 64 or more), whose order this does not follow.
pub(crate) fn hash_map_order(hashes: &[i32]) -> Option<Vec<usize>> {
    let spread = |h: i32| {
        let h = h.cast_unsigned();
        (h ^ (h >> 16)) as usize
    };
    // A resize splits each bucket keeping its keys' relative order.
    let rehash = |bins: &[Vec<usize>], cap: usize| {
        let mut grown = vec![Vec::new(); cap];
        for &k in bins.iter().flatten() {
            grown[spread(hashes[k]) & (cap - 1)].push(k);
        }
        grown
    };
    let mut cap = 16usize;
    let mut bins: Vec<Vec<usize>> = vec![Vec::new(); cap];
    for (k, &h) in hashes.iter().enumerate() {
        if k > cap / 4 * 3 {
            cap *= 2;
            bins = rehash(&bins, cap);
        }
        let bin = &mut bins[spread(h) & (cap - 1)];
        let before = bin.len();
        bin.insert(0, k);
        // `computeIfAbsent`: a bucket that held eight keys becomes a tree,
        // or grows a table under 64 instead.
        if before >= 7 {
            if cap < 64 {
                cap *= 2;
                bins = rehash(&bins, cap);
            } else {
                return None;
            }
        }
    }
    Some(bins.into_iter().flatten().collect())
}

/// One line of the log, its parts evaluated: which node it is of (an index
/// into the nodes), its node's own clock, and the clock's value at each
/// node of its domain (`None` for a node with no line in the log).
pub(crate) struct Line {
    pub node: usize,
    pub time: i32,
    pub clock: Vec<(Option<usize>, i32)>,
}

/// Why a log cannot be ordered: where TLC's override fails with a Java
/// exception.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OrderError {
    /// Line `line`'s clock names a node with no line in the log.
    UnknownNode { line: usize },
    /// Line `line`'s clock says node `node` reached `time`, which it has
    /// no line for.
    MissingEvent { line: usize, node: usize, time: i32 },
}

/// The lines' indices in TLC's causal order. `order` is the nodes in the
/// order the override visits them ([`hash_map_order`]). As the override,
/// it stops after as many rounds as lines, so a log whose clocks do not
/// form an order gives fewer lines (TLC's assertion is off unless Java
/// runs with `-ea`).
pub(crate) fn causal_order(
    lines: &[Line],
    nodes: usize,
    order: &[usize],
) -> Result<Vec<usize>, OrderError> {
    // A1, A2: each node's lines, sorted by its own clock (a stable sort).
    let mut lists: Vec<Vec<usize>> = vec![Vec::new(); nodes];
    for (i, l) in lines.iter().enumerate() {
        lists[l.node].push(i);
    }
    for list in &mut lists {
        list.sort_by_key(|&i| lines[i].time);
    }
    // B: a line's parents are the lines of other nodes its clock has
    // seen first.
    let mut parents = vec![0usize; lines.len()];
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); lines.len()];
    for (host, list) in lists.iter().enumerate() {
        let mut global = vec![0i32; nodes];
        for &i in list {
            global[host] = lines[i].time;
            for &(other, time) in &lines[i].clock {
                let other = other.ok_or(OrderError::UnknownNode { line: i })?;
                if global[other] < time {
                    global[other] = time;
                    let parent = usize::try_from(i64::from(time) - 1)
                        .ok()
                        .and_then(|t| lists[other].get(t))
                        .copied()
                        .ok_or(OrderError::MissingEvent {
                            line: i,
                            node: other,
                            time,
                        })?;
                    if !children[parent].contains(&i) {
                        children[parent].push(i);
                        parents[i] += 1;
                    }
                }
            }
        }
    }
    // C: as many rounds as lines, each taking every node's head that has
    // nothing left before it, in the nodes' order.
    let mut heads = vec![0usize; nodes];
    let mut sorted = Vec::with_capacity(lines.len());
    for _ in 0..lines.len() {
        for &n in order {
            let Some(&head) = lists[n].get(heads[n]) else {
                continue;
            };
            if parents[head] == 0 {
                heads[n] += 1;
                sorted.push(head);
                for &c in &children[head] {
                    parents[c] -= 1;
                }
            }
        }
    }
    Ok(sorted)
}

#[cfg(test)]
#[path = "vclock_tests.rs"]
mod vclock_tests;
