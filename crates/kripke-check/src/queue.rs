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
//! keeps its own copies of the values it decodes and a cache of the
//! indices it has looked up, so that threads seldom share a lock or a
//! reference count (BASELINE.md, "Workers, continued").
//!
//! Each value is kept with its fingerprint hash (the
//! [`crate::Fingerprinter`]'s hash of one variable), given when it is
//! first stored, so a state taken off the queue comes with its variables'
//! hashes and its successors' fingerprints need not encode it again.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};

use kripke_eval::State;
use kripke_value::{Value, snapshot};
use xxhash_rust::xxh3::xxh3_128;

use crate::fingerprint::Folded;
use crate::tracelog::Place;

/// The largest value a thread copies for itself, in sets, tuples, records
/// and functions; larger ones are shared.
const COPY_BUDGET: usize = 4096;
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

/// One variable's distinct values.
#[derive(Debug)]
struct Table {
    ids: RwLock<HashMap<u128, u32, Folded>>,
    values: Store<(Value, u128)>,
}

/// Each variable's table, shared by the workers.
#[derive(Debug)]
pub(crate) struct Tables {
    /// These tables among all made in the process, for each thread's
    /// caches.
    id: u64,
    vars: Vec<Table>,
}

static NEXT_TABLES: AtomicU64 = AtomicU64::new(0);

/// One thread's copies of decoded values and cache of looked-up indices.
struct Local {
    tables: u64,
    copies: Vec<Vec<Option<(Value, u128)>>>,
    ids: HashMap<(usize, u128), u32, Folded>,
    buf: Vec<u8>,
}

thread_local! {
    static LOCAL: RefCell<Local> = RefCell::new(Local {
        tables: u64::MAX,
        copies: Vec::new(),
        ids: HashMap::default(),
        buf: Vec::new(),
    });
}

/// A row that does not decode: an index past its table, or bytes cut
/// short. Rows are made by [`Tables::encode`] or read from a checkpoint
/// whose digest matched, so this is a bug, not bad input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BadRow;

impl Tables {
    pub(crate) fn new(vars: usize) -> Self {
        Self {
            id: NEXT_TABLES.fetch_add(1, Ordering::Relaxed),
            vars: (0..vars)
                .map(|_| Table {
                    ids: RwLock::new(HashMap::default()),
                    values: Store::new(),
                })
                .collect(),
        }
    }

    fn with_local<R>(&self, f: impl FnOnce(&mut Local) -> R) -> R {
        LOCAL.with(|local| {
            let mut local = local.borrow_mut();
            if local.tables != self.id {
                local.tables = self.id;
                local.copies = vec![Vec::new(); self.vars.len()];
                local.ids.clear();
            }
            f(&mut local)
        })
    }

    /// The index of `value` in variable `var`'s table, added if new with
    /// its fingerprint hash `hash`.
    fn index(&self, local: &mut Local, var: usize, value: &Value, hash: u128) -> u32 {
        local.buf.clear();
        snapshot::write(value, &mut local.buf);
        let key = xxh3_128(&local.buf);
        if let Some(&id) = local.ids.get(&(var, key)) {
            return id;
        }
        let table = &self.vars[var];
        let found = table.ids.read().ok().and_then(|ids| ids.get(&key).copied());
        let id = found.unwrap_or_else(|| {
            let mut ids = table
                .ids
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let next = u32::try_from(ids.len()).unwrap_or(u32::MAX);
            *ids.entry(key).or_insert_with(|| {
                table.values.set(next, (value.clone(), hash));
                next
            })
        });
        local.ids.insert((var, key), id);
        id
    }

    /// Appends the row of `state` to `out`. With `parent`, a predecessor
    /// and its indices, a variable that holds the very value the parent
    /// does ([`Value::same`]) takes the parent's index without a lookup.
    /// `hashes` are `state`'s variables' fingerprint hashes, kept with
    /// values new to their tables (0 when not given, under symmetry).
    pub(crate) fn encode(
        &self,
        state: &[Value],
        parent: Option<(&[Value], &[u32])>,
        hashes: &[u128],
        out: &mut Vec<u8>,
    ) {
        self.with_local(|local| {
            for (var, value) in state.iter().enumerate() {
                let id = match parent {
                    Some((values, ids))
                        if values.get(var).is_some_and(|p| Value::same(p, value)) =>
                    {
                        ids[var]
                    }
                    _ => self.index(local, var, value, hashes.get(var).copied().unwrap_or(0)),
                };
                snapshot::write_len(id as usize, out);
            }
        });
    }

    /// The state a row stands for, from this thread's copies of the
    /// tables' values; `ids` receives its indices and `hashes` its
    /// variables' fingerprint hashes.
    pub(crate) fn decode(
        &self,
        row: &[u8],
        ids: &mut Vec<u32>,
        hashes: &mut Vec<u128>,
    ) -> Result<State, BadRow> {
        ids.clear();
        hashes.clear();
        let mut input = row;
        self.with_local(|local| {
            let mut values = Vec::with_capacity(self.vars.len());
            for (var, table) in self.vars.iter().enumerate() {
                let id = u32::try_from(snapshot::read_len(&mut input).map_err(|_| BadRow)?)
                    .map_err(|_| BadRow)?;
                let copies = &mut local.copies[var];
                let at = id as usize;
                if copies.len() <= at {
                    copies.resize(at + 1, None);
                }
                let (value, hash) = match &copies[at] {
                    Some((v, h)) => (v.clone(), *h),
                    None => {
                        let (shared, hash) = table.values.get(id).ok_or(BadRow)?;
                        let own = shared
                            .unshared(COPY_BUDGET)
                            .unwrap_or_else(|| shared.clone());
                        copies[at] = Some((own.clone(), *hash));
                        (own, *hash)
                    }
                };
                ids.push(id);
                hashes.push(hash);
                values.push(value);
            }
            if input.is_empty() {
                Ok(values.into())
            } else {
                Err(BadRow)
            }
        })
    }

    /// Each variable's values in index order, for a checkpoint.
    pub(crate) fn snapshot(&self) -> Vec<Vec<Value>> {
        self.vars
            .iter()
            .map(|t| {
                let n = t.ids.read().map_or(0, |ids| ids.len());
                (0..n)
                    .filter_map(|id| {
                        t.values
                            .get(u32::try_from(id).ok()?)
                            .map(|(v, _)| v.clone())
                    })
                    .collect()
            })
            .collect()
    }

    /// Tables holding `values` at the indices they come in, from a
    /// checkpoint, each with its fingerprint hash from `hash`.
    pub(crate) fn from_snapshot<E>(
        values: Vec<Vec<Value>>,
        hash: &dyn Fn(&Value) -> Result<u128, E>,
    ) -> Result<Self, E> {
        let tables = Self::new(values.len());
        let mut buf = Vec::new();
        for (table, vals) in tables.vars.iter().zip(values) {
            let mut ids = table
                .ids
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (id, v) in vals.into_iter().enumerate() {
                buf.clear();
                snapshot::write(&v, &mut buf);
                let id = u32::try_from(id).unwrap_or(u32::MAX);
                ids.insert(xxh3_128(&buf), id);
                let h = hash(&v)?;
                table.values.set(id, (v, h));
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
