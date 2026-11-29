//! The queue of states to expand, collapse-compressed (DESIGN.md, "States
//! in the queue are small").
//!
//! Each variable has a table of the distinct values it has taken; a state
//! waits in the queue as a row, each variable's index in its table
//! (LEB128), with its parent's place in the trace log. Spike S2 measured
//! 40 bytes a state on `DrFailover.tla`, against about 2.5 KB for the
//! states themselves.
//!
//! A table is keyed by the XXH3-128 hash of the value's snapshot bytes
//! ([`kripke_value::snapshot`]), so a value comes back in the
//! representation it went in with. Indices are given in the order workers
//! insert values, which depends on timing; nothing else does, since a row
//! always decodes to the values it was made from. A successor's unchanged
//! variable takes its parent's index without a lookup; any other is looked
//! up without a lock ([`Ids`]), and only a value new to its table takes
//! one.
//!
//! The tables' values live in the search's arena (DESIGN.md, "Values in
//! arenas"), copied there from a worker's arena when new to their table,
//! sharing what they have in common with the parent's value; every worker
//! reads them in place. Each value is kept with its fingerprint hash (the
//! [`crate::Fingerprinter`]'s hash of one variable), given when it is
//! first stored, so a state taken off the queue comes with its variables'
//! hashes and its successors' fingerprints need not encode it again.
//!
//! A specification of one variable has no tables: every state would be a
//! value of its own, kept whole for the rest of the run, so a row holds
//! the value's snapshot instead, with its hash ([`Tables::whole_states`]).
//! So does any variable whose table grows with the states found, once it
//! is seen to (most of its values new to the table, [`INLINE_AFTER`]): its
//! new values go in the rows, which leave memory with the queue, rather
//! than in a table kept for the rest of the run. A row's entry for a
//! variable is its index plus one, or 0 and then its hash and snapshot.

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use kripke_value::{Bump, Herd, Symbols, Value, snapshot};
use xxhash_rust::xxh3::{xxh3_64, xxh3_128};

use crate::error::StoreError;
use crate::fpstore::read_at;
use crate::tracelog::Place;

/// A variable's values go in the rows ([`Table::inline`]) once at least
/// this many of its encodings have looked it up and half or more of them
/// added a value to its table.
const INLINE_AFTER: u64 = 1 << 16;

/// Segments of a table's values: segment k holds 2^k values, so 32 hold
/// every `u32` index.
const SEGMENTS: usize = 32;

/// Values in the order they were added, read without a lock.
#[derive(Debug)]
struct Store<T> {
    segments: [OnceLock<Box<[OnceLock<T>]>>; SEGMENTS],
}

impl<T> Store<T> {
    fn new() -> Self {
        Self {
            segments: std::array::from_fn(|_| OnceLock::new()),
        }
    }

    fn place(id: u32) -> (usize, usize) {
        let n = u64::from(id) + 1;
        let segment = n.ilog2() as usize;
        (segment, (n - (1 << segment)) as usize)
    }

    fn get(&self, id: u32) -> Option<&T> {
        let (segment, offset) = Self::place(id);
        self.segments.get(segment)?.get()?.get(offset)?.get()
    }

    fn set(&self, id: u32, value: T) {
        let (segment, offset) = Self::place(id);
        if let Some(cells) = self.segments.get(segment) {
            let cells =
                cells.get_or_init(|| (0..1usize << segment).map(|_| OnceLock::new()).collect());
            if let Some(cell) = cells.get(offset) {
                let _ = cell.set(value);
            }
        }
    }
}

/// Slots of an [`Ids`]' first table, as a power of two.
const IDS_FIRST: u32 = 10;

/// A table's indices by key, read without a lock: every worker looks up
/// each successor's changed variables here, and a lock, even one only
/// read, is a cache line all of them write.
///
/// Open addressing in an array of atomics: a slot holds 32 bits of the
/// key and the index plus one, and a lookup that finds the key's bits
/// asks `key_of` for that index's whole key (kept with the value). An
/// entry is written once, by a thread holding `len`'s lock, after its
/// value is in place, so a reader finds a slot empty or whole. When the
/// array is seven tenths full the writer fills one of twice the size and
/// names it `current`; arrays are never freed or changed again, so a
/// reader still in an older one misses only entries added since, and a
/// miss is asked again under the lock before a value is added.
#[derive(Debug)]
struct Ids {
    arrays: [OnceLock<Box<[AtomicU64]>>; SEGMENTS],
    current: AtomicUsize,
    /// Entries in the current array; its lock is the writers'.
    len: Mutex<usize>,
}

impl Ids {
    fn new() -> Self {
        Self {
            arrays: std::array::from_fn(|_| OnceLock::new()),
            current: AtomicUsize::new(0),
            len: Mutex::new(0),
        }
    }

    fn array(&self, k: usize) -> Option<&[AtomicU64]> {
        Some(self.arrays.get(k)?.get_or_init(|| {
            (0..1usize << (IDS_FIRST + k as u32))
                .map(|_| AtomicU64::new(0))
                .collect()
        }))
    }

    /// A key's slot before probing, and the bits kept of it: from
    /// different ends of the key.
    fn place(key: u128, slots: usize) -> (usize, u64) {
        ((key as usize) & (slots - 1), (key >> 96) as u64)
    }

    fn find(array: &[AtomicU64], key: u128, key_of: &dyn Fn(u32) -> Option<u128>) -> Option<u32> {
        let (mut i, tag) = Self::place(key, array.len());
        for _ in 0..array.len() {
            let slot = array[i].load(Ordering::Acquire);
            if slot == 0 {
                return None;
            }
            if slot >> 32 == tag {
                let id = (slot as u32).wrapping_sub(1);
                if key_of(id) == Some(key) {
                    return Some(id);
                }
            }
            i = (i + 1) & (array.len() - 1);
        }
        None
    }

    /// The index of `key`, if it has one. One added meanwhile may be
    /// missed.
    fn get(&self, key: u128, key_of: &dyn Fn(u32) -> Option<u128>) -> Option<u32> {
        let array = self.array(self.current.load(Ordering::Acquire))?;
        Self::find(array, key, key_of)
    }

    fn put(array: &[AtomicU64], key: u128, id: u32) {
        let (mut i, tag) = Self::place(key, array.len());
        for _ in 0..array.len() {
            if array[i].load(Ordering::Relaxed) == 0 {
                array[i].store((tag << 32) | (u64::from(id) + 1), Ordering::Release);
                return;
            }
            i = (i + 1) & (array.len() - 1);
        }
    }

    /// The index of `key`: its own if it has one, else the one `make`
    /// gives, which puts the value and its key in place first.
    fn get_or_insert(
        &self,
        key: u128,
        key_of: &dyn Fn(u32) -> Option<u128>,
        make: impl FnOnce() -> u32,
    ) -> u32 {
        let mut len = self.len.lock().unwrap_or_else(PoisonError::into_inner);
        let mut k = self.current.load(Ordering::Acquire);
        let Some(mut array) = self.array(k) else {
            return make();
        };
        if let Some(id) = Self::find(array, key, key_of) {
            return id;
        }
        if (*len + 1) * 10 > array.len() * 7
            && let Some(larger) = self.array(k + 1)
        {
            for slot in array {
                let slot = slot.load(Ordering::Relaxed);
                let id = (slot as u32).wrapping_sub(1);
                if slot != 0
                    && let Some(key) = key_of(id)
                {
                    Self::put(larger, key, id);
                }
            }
            k += 1;
            array = larger;
            self.current.store(k, Ordering::Release);
        }
        let id = make();
        Self::put(array, key, id);
        *len += 1;
        id
    }
}

/// One variable's distinct values, and how many: ids are given in turn
/// from that count, not from the keys', since one value may be held under
/// two keys ([`Tables::index`]).
#[derive(Debug)]
struct Table<'h> {
    ids: Ids,
    /// How many values the table holds: the next index.
    count: AtomicU32,
    /// Each value with its fingerprint hash and its key.
    values: Store<(Value<'h>, u128, u128)>,
    /// Under symmetry, each value's hash under each permutation, given
    /// when the value is first stored ([`Tables::encode_with_images`]); not
    /// for values a checkpoint brought back.
    images: Store<Box<[u128]>>,
    /// Lookups of a value the parent does not hold, and how many of them
    /// added a value: what tells a variable whose table grows with the
    /// states found.
    looked: AtomicU64,
    added: AtomicU64,
    /// Whether new values go in the rows rather than the table: set once,
    /// when `added` is half of `looked` or more after [`INLINE_AFTER`]
    /// lookups, never under symmetry (whose images the table keeps).
    inline: AtomicBool,
}

impl Table<'_> {
    fn key_of(&self, id: u32) -> Option<u128> {
        self.values.get(id).map(|(_, _, key)| *key)
    }
}

/// Each variable's table, shared by the workers, its values in `'h`.
#[derive(Debug)]
pub(crate) struct Tables<'h> {
    /// The search's arena, which holds the tables' values.
    herd: &'h Herd,
    vars: Vec<Table<'h>>,
    /// For a specification of one variable ([`Tables::whole_states`]): the
    /// strings its rows' values are read back with.
    whole: Option<&'h Symbols>,
    /// The strings values in rows are read back with
    /// ([`Tables::whole_states`]); without them no variable's values go in
    /// the rows.
    symbols: Option<&'h Symbols>,
    /// The first variable whose table had no index left for a value, plus
    /// one; 0 while every value has had one ([`Tables::full`]).
    full: AtomicUsize,
}

/// The most values a variable's table numbers: an index plus one is kept
/// in 32 bits, in a row and in the table's own slots.
pub(crate) const TABLE_LIMIT: u32 = u32::MAX - 1;

thread_local! {
    /// A thread's buffer for a value's snapshot bytes.
    static BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// A row that does not decode: an index past its table, or bytes cut
/// short. Rows are made by [`Tables::encode`] or read from a checkpoint
/// whose digest matched, so this is a bug, not bad input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BadRow;

impl<'h> Tables<'h> {
    pub(crate) fn new(vars: usize, herd: &'h Herd) -> Self {
        Self {
            herd,
            vars: (0..vars)
                .map(|_| Table {
                    ids: Ids::new(),
                    count: AtomicU32::new(0),
                    values: Store::new(),
                    images: Store::new(),
                    looked: AtomicU64::new(0),
                    added: AtomicU64::new(0),
                    inline: AtomicBool::new(false),
                })
                .collect(),
            whole: None,
            symbols: None,
            full: AtomicUsize::new(0),
        }
    }

    /// The variable, by its place among the model's, whose table had no
    /// index left for a new value ([`TABLE_LIMIT`]), if one has. Rows
    /// written since hold another value's index in its place, so the
    /// search asks at each batch's end and stops there.
    pub(crate) fn full(&self) -> Option<usize> {
        self.full.load(Ordering::Acquire).checked_sub(1)
    }

    /// For a specification of one variable, rows that hold the variable's
    /// value itself, with its fingerprint hash, rather than an index: its
    /// table would hold every state found, whole, for the rest of the run
    /// (`HanoiSeq` at 16 disks: 25 GB), where a row is freed once its
    /// state is expanded. `symbols` are the model's. Other specifications'
    /// tables are left as they are.
    #[must_use]
    pub(crate) fn whole_states(mut self, symbols: &'h Symbols) -> Self {
        if self.vars.len() == 1 {
            self.whole = Some(symbols);
        }
        self.symbols = Some(symbols);
        self
    }

    /// The variables whose new values go in the rows.
    #[cfg(test)]
    pub(crate) fn inline(&self) -> Vec<bool> {
        self.vars
            .iter()
            .map(|t| t.inline.load(Ordering::Relaxed))
            .collect()
    }

    /// Each variable's distinct values so far.
    pub(crate) fn sizes(&self) -> Vec<usize> {
        self.vars
            .iter()
            .map(|t| t.count.load(Ordering::Acquire) as usize)
            .collect()
    }

    /// Variable `var`'s value at `id`.
    fn value(&self, var: usize, id: u32) -> Option<(Value<'h>, u128)> {
        self.vars
            .get(var)?
            .values
            .get(id)
            .map(|(value, hash, _)| (*value, *hash))
    }

    /// The index of `value` in variable `var`'s table, added if new with
    /// its fingerprint hash `hash`, copied into the search's arena sharing
    /// what it can of `like`.
    fn index(
        &self,
        buf: &mut Vec<u8>,
        var: usize,
        value: &Value<'_>,
        hash: u128,
        like: Option<Value<'h>>,
        images: Option<&dyn Fn() -> Box<[u128]>>,
    ) -> u32 {
        // Keyed by its snapshot, which tells apart forms of one value
        // (`1..3` and `{1, 2, 3}`, whose fingerprint hashes are one): the
        // state keeps the form its action made, as TLC's does.
        buf.clear();
        snapshot::write(value, buf);
        let key = xxh3_128(buf);
        let table = &self.vars[var];
        let key_of = |id: u32| table.key_of(id);
        if let Some(id) = table.ids.get(key, &key_of) {
            return id;
        }
        // Copied before the lock is taken; a value another thread adds
        // meanwhile leaves this copy unused in the arena.
        let kept = value.copied(&self.herd.get(), like);
        table.ids.get_or_insert(key, &key_of, || {
            // Under the table's lock, so the count is read and raised by
            // one thread at a time. No index left: the value takes the
            // last one's place in the row, which is never read, since the
            // search ends at this batch ([`Tables::full`]).
            if table.count.load(Ordering::Acquire) >= TABLE_LIMIT {
                let _ = self
                    .full
                    .compare_exchange(0, var + 1, Ordering::AcqRel, Ordering::Acquire);
                return TABLE_LIMIT - 1;
            }
            table.added.fetch_add(1, Ordering::Relaxed);
            let next = table.count.fetch_add(1, Ordering::AcqRel);
            table.values.set(next, (kept, hash, key));
            if let Some(images) = images {
                table.images.set(next, images());
            }
            next
        })
    }

    /// Appends the row of `state` to `out`. With `parent`, the indices of
    /// a predecessor taken off this queue, a variable that holds the very
    /// value the parent does ([`Value::same`]) takes the parent's index
    /// without a lookup. `hashes` are `state`'s variables' fingerprint
    /// hashes, kept with values new to their tables (0 when not given,
    /// under symmetry).
    pub(crate) fn encode(
        &self,
        state: &[Value<'_>],
        parent: Option<&[u32]>,
        hashes: &[u128],
        out: &mut Vec<u8>,
    ) {
        self.encode_rows(state, parent, hashes, None, out);
    }

    /// [`Tables::encode`] under symmetry: `images` are `state`'s
    /// [`crate::Fingerprinter::images`], one row of `state.len()` hashes a
    /// permutation, each new value kept with its column.
    pub(crate) fn encode_with_images(
        &self,
        state: &[Value<'_>],
        parent: Option<&[u32]>,
        images: &[u128],
        out: &mut Vec<u8>,
    ) {
        self.encode_rows(state, parent, &[], Some(images), out);
    }

    fn encode_rows(
        &self,
        state: &[Value<'_>],
        parent: Option<&[u32]>,
        hashes: &[u128],
        images: Option<&[u128]>,
        out: &mut Vec<u8>,
    ) {
        if self.whole.is_some() {
            // The one variable's hash, then its value.
            let hash = hashes.first().copied().unwrap_or(0);
            out.extend_from_slice(&hash.to_le_bytes());
            if let Some(value) = state.first() {
                snapshot::write(value, out);
            }
            return;
        }
        let n = state.len();
        // Values go in rows only with their hashes at hand, and never under
        // symmetry, whose images the tables keep.
        let rows_may_hold = self.symbols.is_some() && images.is_none() && hashes.len() == n;
        BUF.with_borrow_mut(|buf| {
            for (var, value) in state.iter().enumerate() {
                let was = parent
                    .and_then(|ids| ids.get(var))
                    .and_then(|&id| Some((id, self.value(var, id)?.0)));
                let table = &self.vars[var];
                if rows_may_hold
                    && !matches!(was, Some((_, p)) if Value::same(&p, value))
                    && table.inline.load(Ordering::Relaxed)
                {
                    out.push(0);
                    out.extend_from_slice(&hashes[var].to_le_bytes());
                    snapshot::write(value, out);
                    continue;
                }
                let id = match was {
                    Some((id, p)) if Value::same(&p, value) => id,
                    _ => {
                        if rows_may_hold {
                            let looked = table.looked.fetch_add(1, Ordering::Relaxed) + 1;
                            if looked.is_multiple_of(INLINE_AFTER)
                                && table.added.load(Ordering::Relaxed) * 2 >= looked
                            {
                                table.inline.store(true, Ordering::Relaxed);
                            }
                        }
                        let column = |images: &[u128]| -> Box<[u128]> {
                            images.iter().skip(var).step_by(n.max(1)).copied().collect()
                        };
                        let column = images
                            .filter(|i| n > 0 && i.len() % n == 0)
                            .map(|i| move || column(i));
                        self.index(
                            buf,
                            var,
                            value,
                            hashes.get(var).copied().unwrap_or(0),
                            was.map(|(_, p)| p),
                            column.as_ref().map(|c| c as &dyn Fn() -> Box<[u128]>),
                        )
                    }
                };
                snapshot::write_len(id as usize + 1, out);
            }
        });
    }

    /// The state a row stands for, its values the tables' own, listed in
    /// `arena`; `ids` receives its indices and `hashes` its variables'
    /// fingerprint hashes.
    pub(crate) fn decode<'v>(
        &self,
        row: &[u8],
        ids: &mut Vec<u32>,
        hashes: &mut Vec<u128>,
        arena: &'v Bump,
    ) -> Result<&'v [Value<'v>], BadRow>
    where
        'h: 'v,
    {
        ids.clear();
        hashes.clear();
        if let Some(symbols) = self.whole {
            let (hash, mut rest) = row.split_first_chunk::<16>().ok_or(BadRow)?;
            let value = snapshot::read(&mut rest, symbols, &arena).map_err(|_| BadRow)?;
            if !rest.is_empty() {
                return Err(BadRow);
            }
            // No index: the successors' rows take none from it.
            ids.push(u32::MAX);
            hashes.push(u128::from_le_bytes(*hash));
            return Ok(arena.alloc_slice_copy(&[value]));
        }
        let mut input = row;
        let mut values = bumpalo::collections::Vec::with_capacity_in(self.vars.len(), arena);
        for var in 0..self.vars.len() {
            let entry = snapshot::read_len(&mut input).map_err(|_| BadRow)?;
            if entry == 0 {
                // A value in the row: its hash, then its snapshot, read into
                // `arena`; no index, so the successors' rows take none.
                let symbols = self.symbols.ok_or(BadRow)?;
                let (hash, rest) = input.split_first_chunk::<16>().ok_or(BadRow)?;
                input = rest;
                let value = snapshot::read(&mut input, symbols, &arena).map_err(|_| BadRow)?;
                ids.push(u32::MAX);
                hashes.push(u128::from_le_bytes(*hash));
                values.push(value);
                continue;
            }
            let id = u32::try_from(entry - 1).map_err(|_| BadRow)?;
            let (value, hash) = self.value(var, id).ok_or(BadRow)?;
            ids.push(id);
            hashes.push(hash);
            values.push(value);
        }
        if input.is_empty() {
            Ok(values.into_bump_slice())
        } else {
            Err(BadRow)
        }
    }

    /// Under symmetry, the images of the state whose indices are `ids`
    /// (as [`crate::Fingerprinter::images`] gives them, a row of
    /// `ids.len()` a permutation), if each of its values has them.
    pub(crate) fn images(&self, ids: &[u32]) -> Option<Vec<u128>> {
        let n = ids.len();
        let columns: Vec<&Box<[u128]>> = ids
            .iter()
            .enumerate()
            .map(|(var, &id)| self.vars.get(var)?.images.get(id))
            .collect::<Option<_>>()?;
        let rows = columns.first().map_or(0, |c| c.len());
        if columns.iter().any(|c| c.len() != rows) {
            return None;
        }
        let mut out = vec![0; rows * n];
        for (var, column) in columns.iter().enumerate() {
            for (k, h) in column.iter().enumerate() {
                out[k * n + var] = *h;
            }
        }
        Some(out)
    }

    /// Each variable's values in index order, for a checkpoint.
    pub(crate) fn snapshot(&self) -> Vec<Vec<Value<'h>>> {
        self.vars
            .iter()
            .map(|t| {
                let n = t.count.load(Ordering::Acquire) as usize;
                (0..n)
                    .filter_map(|id| t.values.get(u32::try_from(id).ok()?).map(|(v, _, _)| *v))
                    .collect()
            })
            .collect()
    }

    /// Tables holding `values`, already in the search's arena `herd`, at
    /// the indices they come in, from a checkpoint, each with its
    /// fingerprint hash from `hash`.
    pub(crate) fn from_snapshot<E>(
        values: Vec<Vec<Value<'h>>>,
        herd: &'h Herd,
        hash: &dyn Fn(&Value<'h>) -> Result<u128, E>,
    ) -> Result<Self, E> {
        let tables = Self::new(values.len(), herd);
        let mut buf = Vec::new();
        for (table, vals) in tables.vars.iter().zip(values) {
            for (id, v) in vals.into_iter().enumerate() {
                let id = u32::try_from(id).unwrap_or(u32::MAX);
                let h = hash(&v)?;
                // Keyed as [`Tables::index`] keys it.
                buf.clear();
                snapshot::write(&v, &mut buf);
                let key = xxh3_128(&buf);
                // The value at its index whether or not its key has
                // another already.
                table.values.set(id, (v, h, key));
                table.count.store(id + 1, Ordering::Release);
                table.ids.get_or_insert(key, &|id| table.key_of(id), || id);
            }
        }
        Ok(tables)
    }
}

/// States waiting in TLC's order: rows and parents.
#[derive(Debug, Default, Clone)]
pub(crate) struct Block {
    bytes: Vec<u8>,
    ends: Vec<u32>,
    parents: Vec<Place>,
}

impl Block {
    pub(crate) fn len(&self) -> usize {
        self.parents.len()
    }

    pub(crate) fn row(&self, i: usize) -> &[u8] {
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.bytes[start..self.ends[i] as usize]
    }

    pub(crate) fn parent(&self, i: usize) -> Place {
        self.parents[i]
    }

    /// The bytes the block holds: its rows, their ends and parents.
    pub(crate) fn bytes(&self) -> usize {
        self.bytes.len() + self.ends.len() * 4 + self.parents.len() * 8
    }

    /// Appends a state whose row `encode` writes.
    pub(crate) fn push_with(&mut self, parent: Place, encode: impl FnOnce(&mut Vec<u8>)) {
        encode(&mut self.bytes);
        self.ends
            .push(u32::try_from(self.bytes.len()).unwrap_or(u32::MAX));
        self.parents.push(parent);
    }

    /// Appends a state's row.
    pub(crate) fn push(&mut self, parent: Place, row: &[u8]) {
        self.push_with(parent, |out| out.extend_from_slice(row));
    }

    /// The block's bytes for a checkpoint: count, then each state's
    /// parent, row length and row.
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        snapshot::write_len(self.len(), out);
        for i in 0..self.len() {
            out.extend_from_slice(&self.parents[i].to_le_bytes());
            let row = self.row(i);
            snapshot::write_len(row.len(), out);
            out.extend_from_slice(row);
        }
    }

    /// A block written by [`Block::write`], from the front of `input`.
    pub(crate) fn read(input: &mut &[u8]) -> Option<Self> {
        let n = snapshot::read_len(input).ok()?;
        let mut block = Self::default();
        for _ in 0..n {
            let (parent, rest) = input.split_first_chunk::<8>()?;
            *input = rest;
            let len = snapshot::read_len(input).ok()?;
            let (row, rest) = input.split_at_checked(len)?;
            *input = rest;
            block.push(u64::from_le_bytes(*parent), row);
        }
        Some(block)
    }
}

/// Bytes of a level's blocks kept in memory by default before the rest
/// go to the run's directory: a gigabyte, about 20 million states of 40
/// variables, or 35 million of 6.
pub const QUEUE_MEM: usize = 1 << 30;

/// A whole block of a level: in memory, or in the level's file.
#[derive(Debug)]
enum Slot {
    Memory(Block),
    /// In the level's file at `at`: `len` bytes whose XXH3-64 is `digest`,
    /// zstd's of the `raw` bytes [`Block::write`] gave, of `states`
    /// states.
    Disk {
        at: u64,
        len: usize,
        raw: usize,
        digest: u64,
        states: usize,
    },
}

impl Slot {
    fn states(&self) -> usize {
        match self {
            Self::Memory(block) => block.len(),
            Self::Disk { states, .. } => *states,
        }
    }
}

/// zstd's level for the queue's blocks: its fastest of the usual ones,
/// which spike S2 measured at a tenth of a row's bytes.
const ZSTD_LEVEL: i32 = 1;

/// A level's file in the run's directory, `queue-N.bin`: the blocks that
/// did not fit in memory, each compressed with zstd, one after another,
/// removed with the level.
#[derive(Debug)]
struct Spill {
    file: Option<File>,
    path: PathBuf,
    end: u64,
}

impl Spill {
    fn create(dir: &Path, number: u64) -> Result<Self, StoreError> {
        fs::create_dir_all(dir).map_err(|e| StoreError::io(dir, &e))?;
        let path = dir.join(format!("queue-{number}.bin"));
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .map_err(|e| StoreError::io(&path, &e))?;
        Ok(Self {
            file: Some(file),
            path,
            end: 0,
        })
    }

    /// Appends `block`, compressed; where it is.
    fn write(&mut self, block: &Block, buf: &mut Vec<u8>) -> Result<Slot, StoreError> {
        buf.clear();
        block.write(buf);
        let packed =
            zstd::bulk::compress(buf, ZSTD_LEVEL).map_err(|e| StoreError::io(&self.path, &e))?;
        let Some(file) = self.file.as_mut() else {
            return Err(StoreError::damaged(&self.path, "closed".to_owned()));
        };
        file.write_all(&packed)
            .map_err(|e| StoreError::io(&self.path, &e))?;
        let slot = Slot::Disk {
            at: self.end,
            len: packed.len(),
            raw: buf.len(),
            digest: xxh3_64(&packed),
            states: block.len(),
        };
        self.end += packed.len() as u64;
        Ok(slot)
    }

    /// The block written at `at`, `len` bytes that unpack to `raw`,
    /// checked against its digest.
    fn read(&self, at: u64, (len, raw): (usize, usize), digest: u64) -> Result<Block, StoreError> {
        let damaged = |what: &str| StoreError::damaged(&self.path, what.to_owned());
        let file = self.file.as_ref().ok_or_else(|| damaged("closed"))?;
        let mut packed = vec![0u8; len];
        read_at(file, &mut packed, at).map_err(|e| StoreError::io(&self.path, &e))?;
        if xxh3_64(&packed) != digest {
            return Err(damaged("a block of the queue is not as it was written"));
        }
        let bytes = zstd::bulk::decompress(&packed, raw)
            .ok()
            .filter(|bytes| bytes.len() == raw)
            .ok_or_else(|| damaged("a block of the queue does not unpack"))?;
        let mut input = bytes.as_slice();
        Block::read(&mut input)
            .filter(|_| input.is_empty())
            .ok_or_else(|| damaged("a block of the queue does not decode"))
    }
}

impl Drop for Spill {
    fn drop(&mut self) {
        // Closed before it is removed, for Windows.
        drop(self.file.take());
        if let Err(e) = fs::remove_file(&self.path)
            && e.kind() != io::ErrorKind::NotFound
        {
            kripke_eval::output::note(&format!(
                "kripke: could not remove {}: {e}",
                self.path.display()
            ));
        }
    }
}

/// Where a level's blocks go once those in memory hold `budget` bytes:
/// the run's directory (`-metadir`), the queue's file there.
#[derive(Debug, Clone)]
pub(crate) struct OnDisk {
    pub(crate) dir: PathBuf,
    pub(crate) budget: usize,
    /// Files made so far by every level of the run, which numbers the
    /// next.
    pub(crate) files: Arc<AtomicU64>,
}

impl OnDisk {
    /// Blocks past `budget` bytes of a level in `dir`.
    pub(crate) fn new(dir: PathBuf, budget: usize) -> Self {
        Self {
            dir,
            budget,
            files: Arc::default(),
        }
    }
}

/// Removes the queue's files (`queue-N.bin`) an earlier run left in `dir`.
fn remove_queue_files(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name
            .strip_prefix("queue-")
            .and_then(|r| r.strip_suffix(".bin"))
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// A level being filled: blocks of `cap` states, the last of fewer. Whole
/// blocks past [`OnDisk::budget`] bytes are written to the level's file
/// (ROADMAP K3b) and read back a block at a time when the level is
/// expanded ([`Frontier`]).
#[derive(Debug)]
pub(crate) struct Level {
    /// The whole blocks, in order.
    slots: Vec<Slot>,
    /// The block being filled, after them.
    filling: Block,
    cap: usize,
    len: usize,
    /// Bytes of the whole blocks in memory.
    held: usize,
    disk: Option<OnDisk>,
    spill: Option<Spill>,
    /// Blocks written to the level's files so far.
    written: u64,
    /// Their bytes as rows, and as written.
    packed: (u64, u64),
    /// The first error of writing a block: the block stayed in memory,
    /// and the search stops at the batch's end ([`Level::take_error`]).
    error: Option<StoreError>,
    buf: Vec<u8>,
}

impl Level {
    /// An empty level of blocks of `cap` states, kept in memory.
    #[cfg(test)]
    pub(crate) fn new(cap: usize) -> Self {
        Self::on_disk(cap, None)
    }

    /// An empty level of blocks of `cap` states, those past `disk`'s
    /// budget in its directory.
    pub(crate) fn on_disk(cap: usize, disk: Option<OnDisk>) -> Self {
        Self {
            slots: Vec::new(),
            filling: Block::default(),
            cap: cap.max(1),
            len: 0,
            held: 0,
            disk,
            spill: None,
            written: 0,
            packed: (0, 0),
            error: None,
            buf: Vec::new(),
        }
    }

    /// States in the level.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The bytes the level's blocks hold in memory.
    pub(crate) fn bytes(&self) -> usize {
        self.held + self.filling.bytes()
    }

    /// Blocks written to the queue's files so far, of every level.
    pub(crate) fn written(&self) -> u64 {
        self.written
    }

    /// Their bytes before zstd, and as written.
    pub(crate) fn packed(&self) -> (u64, u64) {
        self.packed
    }

    /// The error of writing a block to the level's file, if one failed.
    pub(crate) fn take_error(&mut self) -> Option<StoreError> {
        self.error.take()
    }

    /// The block being filled, whole: kept, or written to the level's
    /// file when the blocks in memory are past the budget.
    fn seal(&mut self) {
        if self.filling.len() == 0 {
            return;
        }
        let block = std::mem::take(&mut self.filling);
        let bytes = block.bytes();
        if let Some(disk) = &self.disk
            && self.held + bytes > disk.budget
            && self.error.is_none()
        {
            if self.spill.is_none() {
                let number = disk.files.fetch_add(1, Ordering::Relaxed);
                if number == 0 {
                    remove_queue_files(&disk.dir);
                }
                match Spill::create(&disk.dir, number) {
                    Ok(spill) => self.spill = Some(spill),
                    Err(e) => self.error = Some(e),
                }
            }
            if let Some(spill) = &mut self.spill {
                match spill.write(&block, &mut self.buf) {
                    Ok(slot) => {
                        if let Slot::Disk { len, raw, .. } = &slot {
                            self.packed.0 += *raw as u64;
                            self.packed.1 += *len as u64;
                        }
                        self.slots.push(slot);
                        self.written += 1;
                        return;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
        self.held += bytes;
        self.slots.push(Slot::Memory(block));
    }

    pub(crate) fn push(&mut self, parent: Place, row: &[u8]) {
        self.push_with(parent, |out| out.extend_from_slice(row));
    }

    pub(crate) fn push_with(&mut self, parent: Place, encode: impl FnOnce(&mut Vec<u8>)) {
        self.filling.push_with(parent, encode);
        self.len += 1;
        if self.filling.len() >= self.cap {
            self.seal();
        }
    }

    /// Appends the states of `blocks`.
    pub(crate) fn extend(&mut self, blocks: &[Block]) {
        for block in blocks {
            for i in 0..block.len() {
                self.push(block.parent(i), block.row(i));
            }
        }
    }

    /// The level's blocks, to expand, leaving it empty.
    pub(crate) fn take(&mut self) -> Frontier {
        self.seal();
        self.len = 0;
        self.held = 0;
        Frontier {
            slots: std::mem::take(&mut self.slots),
            spill: self.spill.take(),
        }
    }

    /// How many blocks the level has.
    pub(crate) fn blocks(&self) -> usize {
        self.slots.len() + usize::from(self.filling.len() > 0)
    }

    /// Calls `each` with every block in order, those in the level's file
    /// read back for it.
    ///
    /// # Errors
    ///
    /// `each`'s, or that of reading a block back.
    pub(crate) fn each(
        &self,
        each: &mut dyn FnMut(&Block) -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        each_slot(&self.slots, self.spill.as_ref(), each)?;
        if self.filling.len() > 0 {
            each(&self.filling)?;
        }
        Ok(())
    }
}

/// Calls `each` with each of `slots`' blocks, in order.
fn each_slot(
    slots: &[Slot],
    spill: Option<&Spill>,
    each: &mut dyn FnMut(&Block) -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    for slot in slots {
        match slot {
            Slot::Memory(block) => each(block)?,
            Slot::Disk {
                at,
                len,
                raw,
                digest,
                ..
            } => {
                let Some(spill) = spill else {
                    return Err(StoreError::damaged(
                        Path::new("queue"),
                        "a block on disk without its file".to_owned(),
                    ));
                };
                each(&spill.read(*at, (*len, *raw), *digest)?)?;
            }
        }
    }
    Ok(())
}

/// A level being expanded: its blocks in order, those in its file read
/// back when their turn comes and every block freed once expanded, its
/// file removed with it.
#[derive(Debug, Default)]
pub(crate) struct Frontier {
    slots: Vec<Slot>,
    spill: Option<Spill>,
}

impl Frontier {
    /// How many blocks it has.
    pub(crate) fn blocks(&self) -> usize {
        self.slots.len()
    }

    /// The states of the blocks from `from` on.
    pub(crate) fn states_from(&self, from: usize) -> usize {
        self.slots.iter().skip(from).map(Slot::states).sum()
    }

    /// The states of block `b`.
    pub(crate) fn states(&self, b: usize) -> usize {
        self.slots.get(b).map_or(0, Slot::states)
    }

    /// Reads block `b` back from the level's file, if it is there.
    ///
    /// # Errors
    ///
    /// The system's, or a block that is not as it was written.
    pub(crate) fn load(&mut self, b: usize) -> Result<(), StoreError> {
        if let Some(Slot::Disk {
            at,
            len,
            raw,
            digest,
            ..
        }) = self.slots.get(b)
        {
            let Some(spill) = &self.spill else {
                return Err(StoreError::damaged(
                    Path::new("queue"),
                    "a block on disk without its file".to_owned(),
                ));
            };
            self.slots[b] = Slot::Memory(spill.read(*at, (*len, *raw), *digest)?);
        }
        Ok(())
    }

    /// Block `b`, once [`Frontier::load`]ed and until
    /// [`Frontier::release`]d.
    pub(crate) fn block(&self, b: usize) -> Option<&Block> {
        match self.slots.get(b) {
            Some(Slot::Memory(block)) => Some(block),
            _ => None,
        }
    }

    /// Frees block `b`, expanded.
    pub(crate) fn release(&mut self, b: usize) {
        if let Some(slot) = self.slots.get_mut(b) {
            *slot = Slot::Memory(Block::default());
        }
    }

    /// Calls `each` with every block from `from` on, in order, those in
    /// the level's file read back for it.
    ///
    /// # Errors
    ///
    /// `each`'s, or that of reading a block back.
    pub(crate) fn each_from(
        &self,
        from: usize,
        each: &mut dyn FnMut(&Block) -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        each_slot(
            self.slots.get(from..).unwrap_or(&[]),
            self.spill.as_ref(),
            each,
        )
    }
}

#[cfg(test)]
#[path = "queue_tests.rs"]
mod queue_tests;
