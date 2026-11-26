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
//! variable takes its parent's index without a lookup, and each thread
//! keeps a cache of the indices it has looked up, so that threads seldom
//! share a lock.
//!
//! The tables' values live in the search's arena (DESIGN.md, "Values in
//! arenas"), copied there from a worker's arena when new to their table,
//! sharing what they have in common with the parent's value; every worker
//! reads them in place. Each value is kept with its fingerprint hash (the
//! [`crate::Fingerprinter`]'s hash of one variable), given when it is
//! first stored, so a state taken off the queue comes with its variables'
//! hashes and its successors' fingerprints need not encode it again.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};

use kripke_value::{Bump, Herd, Value, snapshot};
use xxhash_rust::xxh3::xxh3_128;

use crate::fingerprint::Folded;
use crate::tracelog::Place;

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

/// One variable's distinct values, and how many: ids are given in turn
/// from that count, not from the keys', since one value may be held under
/// two keys ([`Tables::index`]).
#[derive(Debug)]
struct Table<'h> {
    ids: RwLock<(HashMap<u128, u32, Folded>, u32)>,
    values: Store<(Value<'h>, u128)>,
    /// Under symmetry, each value's hash under each permutation, given
    /// when the value is first stored ([`Tables::encode_with_images`]); not
    /// for values a checkpoint brought back.
    images: Store<Box<[u128]>>,
}

/// Each variable's table, shared by the workers, its values in `'h`.
#[derive(Debug)]
pub(crate) struct Tables<'h> {
    /// These tables among all made in the process, for each thread's
    /// caches.
    id: u64,
    /// The search's arena, which holds the tables' values.
    herd: &'h Herd,
    vars: Vec<Table<'h>>,
}

static NEXT_TABLES: AtomicU64 = AtomicU64::new(0);

/// One thread's cache of looked-up indices.
struct Local {
    tables: u64,
    ids: HashMap<(usize, u128), u32, Folded>,
    buf: Vec<u8>,
}

thread_local! {
    static LOCAL: RefCell<Local> = RefCell::new(Local {
        tables: u64::MAX,
        ids: HashMap::default(),
        buf: Vec::new(),
    });
}

/// A row that does not decode: an index past its table, or bytes cut
/// short. Rows are made by [`Tables::encode`] or read from a checkpoint
/// whose digest matched, so this is a bug, not bad input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BadRow;

impl<'h> Tables<'h> {
    pub(crate) fn new(vars: usize, herd: &'h Herd) -> Self {
        Self {
            id: NEXT_TABLES.fetch_add(1, Ordering::Relaxed),
            herd,
            vars: (0..vars)
                .map(|_| Table {
                    ids: RwLock::new((HashMap::default(), 0)),
                    values: Store::new(),
                    images: Store::new(),
                })
                .collect(),
        }
    }

    fn with_local<R>(&self, f: impl FnOnce(&mut Local) -> R) -> R {
        LOCAL.with(|local| {
            let mut local = local.borrow_mut();
            if local.tables != self.id {
                local.tables = self.id;
                local.ids.clear();
            }
            f(&mut local)
        })
    }

    /// Variable `var`'s value at `id`.
    fn value(&self, var: usize, id: u32) -> Option<(Value<'h>, u128)> {
        self.vars.get(var)?.values.get(id).copied()
    }

    /// The index of `value` in variable `var`'s table, added if new with
    /// its fingerprint hash `hash`, copied into the search's arena sharing
    /// what it can of `like`.
    fn index(
        &self,
        local: &mut Local,
        var: usize,
        value: &Value<'_>,
        hash: u128,
        like: Option<Value<'h>>,
        images: Option<&dyn Fn() -> Box<[u128]>>,
    ) -> u32 {
        // Keyed by its snapshot, which tells apart forms of one value
        // (`1..3` and `{1, 2, 3}`, whose fingerprint hashes are one): the
        // state keeps the form its action made, as TLC's does.
        local.buf.clear();
        snapshot::write(value, &mut local.buf);
        let key = xxh3_128(&local.buf);
        if let Some(&id) = local.ids.get(&(var, key)) {
            return id;
        }
        let table = &self.vars[var];
        let found = table
            .ids
            .read()
            .ok()
            .and_then(|ids| ids.0.get(&key).copied());
        let id = found.unwrap_or_else(|| {
            // Copied before the lock is taken; a value another thread adds
            // meanwhile leaves this copy unused in the arena.
            let kept = value.copied(&self.herd.get(), like);
            let mut guard = table
                .ids
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (ids, count) = &mut *guard;
            *ids.entry(key).or_insert_with(|| {
                let next = *count;
                *count += 1;
                table.values.set(next, (kept, hash));
                if let Some(images) = images {
                    table.images.set(next, images());
                }
                next
            })
        });
        local.ids.insert((var, key), id);
        id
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
        let n = state.len();
        self.with_local(|local| {
            for (var, value) in state.iter().enumerate() {
                let was = parent
                    .and_then(|ids| ids.get(var))
                    .and_then(|&id| Some((id, self.value(var, id)?.0)));
                let id = match was {
                    Some((id, p)) if Value::same(&p, value) => id,
                    _ => {
                        let column = |images: &[u128]| -> Box<[u128]> {
                            images.iter().skip(var).step_by(n.max(1)).copied().collect()
                        };
                        let column = images
                            .filter(|i| n > 0 && i.len() % n == 0)
                            .map(|i| move || column(i));
                        self.index(
                            local,
                            var,
                            value,
                            hashes.get(var).copied().unwrap_or(0),
                            was.map(|(_, p)| p),
                            column.as_ref().map(|c| c as &dyn Fn() -> Box<[u128]>),
                        )
                    }
                };
                snapshot::write_len(id as usize, out);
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
        let mut input = row;
        let mut values = bumpalo::collections::Vec::with_capacity_in(self.vars.len(), arena);
        for var in 0..self.vars.len() {
            let id = u32::try_from(snapshot::read_len(&mut input).map_err(|_| BadRow)?)
                .map_err(|_| BadRow)?;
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
                let n = t.ids.read().map_or(0, |ids| ids.1 as usize);
                (0..n)
                    .filter_map(|id| t.values.get(u32::try_from(id).ok()?).map(|(v, _)| *v))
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
            let mut guard = table
                .ids
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (ids, count) = &mut *guard;
            for (id, v) in vals.into_iter().enumerate() {
                let id = u32::try_from(id).unwrap_or(u32::MAX);
                let h = hash(&v)?;
                // Keyed as [`Tables::index`] keys it.
                buf.clear();
                snapshot::write(&v, &mut buf);
                let key = xxh3_128(&buf);
                ids.entry(key).or_insert(id);
                table.values.set(id, (v, h));
                *count = id + 1;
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

/// A level being filled: blocks of up to `cap` states.
#[derive(Debug)]
pub(crate) struct Level {
    blocks: Vec<Block>,
    cap: usize,
    len: usize,
}

impl Level {
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            blocks: Vec::new(),
            cap: cap.max(1),
            len: 0,
        }
    }

    /// States in the level.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn last(&mut self) -> &mut Block {
        if self.blocks.last().is_none_or(|b| b.len() >= self.cap) {
            self.blocks.push(Block::default());
        }
        let n = self.blocks.len();
        &mut self.blocks[n - 1]
    }

    pub(crate) fn push(&mut self, parent: Place, row: &[u8]) {
        self.last().push(parent, row);
        self.len += 1;
    }

    pub(crate) fn push_with(&mut self, parent: Place, encode: impl FnOnce(&mut Vec<u8>)) {
        self.last().push_with(parent, encode);
        self.len += 1;
    }

    /// The level's blocks, leaving it empty.
    pub(crate) fn take(&mut self) -> Vec<Block> {
        self.len = 0;
        std::mem::take(&mut self.blocks)
    }

    pub(crate) fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// A level of `blocks`, from a checkpoint.
    pub(crate) fn from_blocks(blocks: Vec<Block>, cap: usize) -> Self {
        let len = blocks.iter().map(Block::len).sum();
        Self {
            blocks,
            cap: cap.max(1),
            len,
        }
    }
}

#[cfg(test)]
#[path = "queue_tests.rs"]
mod queue_tests;
