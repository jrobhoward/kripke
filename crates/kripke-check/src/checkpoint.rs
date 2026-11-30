//! Checkpoints: the search's state at a batch boundary, written so that a
//! later run resumes it (`-recover`) and finds what the uninterrupted run
//! would have found.
//!
//! Any batch boundary is a point in the order one worker takes the states
//! in (DESIGN.md, "Breadth first, level by level"), so a checkpoint is
//! that point: the counts so far, the trace log, the states of the level
//! not yet expanded, and the next level's states found so far. A directory
//! holds one checkpoint:
//!
//! - `log.bin`: the trace log (`tracelog.rs`), 21 bytes an entry
//!   (fingerprint and parent's place, little-endian). It only grows, and
//!   the run writes it as it goes once it outgrows memory, so a
//!   checkpoint writes what is still in memory and syncs it; entries past
//!   the checkpoint's count are dropped on recovery.
//! - `states-N.bin`: each variable's table of values
//!   ([`kripke_value::snapshot`]) and the states to expand as the queue
//!   holds them, rows of indices into those tables with their parents'
//!   places in the log, ending with an XXH3-128 digest of what precedes
//!   it.
//! - `graph-N.bin`, with liveness properties: the behavior graph so far
//!   (`liveness.rs`, `saved`), ending with its XXH3-128 digest.
//! - `checkpoint.json`: what the checkpoint is (counts, the log's length
//!   and digest, the states file and its digest, kripke's version and
//!   digests of the inputs), replaced in one rename once the rest is on
//!   disk. A checkpoint exists when this file names it; a run killed while
//!   writing one leaves the one before.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kripke_eval::Model;
use kripke_value::{Herd, Value, snapshot};
use serde::{Deserialize, Serialize};
use xxhash_rust::xxh3::{Xxh3Default, xxh3_128};

use crate::error::StoreError;
use crate::fingerprint::Fingerprint;
use crate::fpstore::sync_dir;
use crate::liveness::{Graph, read_graph, write_graph};
use crate::queue::{Block, Frontier, Level, Tables};
use crate::tracelog::{LOG, TraceLog};

/// The version of the files' layout; a checkpoint of another is refused.
/// 2: the states file holds the queue's tables and rows (K3a). 3: a
/// state's place in the log is 40 bits in the log and 64 in the states
/// file, where both were 32 (K3d). 6: a row's entry for a variable is its
/// index plus one, or 0 and the value itself (D5).
const FORMAT: u32 = 6;
/// The revision of what a run finds: raised by a change after which a run
/// may find other counts, another verdict, the states in another order or
/// other fingerprints than before (a fix of the evaluator's, of the
/// search's order, of the hash), so that such a run is not continued from
/// a checkpoint written before it. A release that raises neither this nor
/// [`FORMAT`] recovers the checkpoints of the one before; kripke's version
/// is in the manifest to be named, not compared.
const RESULTS: u32 = 2;
const MANIFEST: &str = "checkpoint.json";
const STATES_MAGIC: &[u8; 8] = b"KRIPKEST";
const GRAPH_MAGIC: &[u8; 8] = b"KRIPKELG";

/// Where and how often to write checkpoints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpointing {
    /// The directory (TLC's `-metadir`); made at the first checkpoint.
    pub dir: PathBuf,
    /// How long between checkpoints; one is written at the first batch
    /// boundary after this much time, counted from the start (or the
    /// recovery) and then from the last checkpoint.
    pub every: Duration,
    /// Digests of what decides the run's results, by name (`specification`,
    /// `configuration`, `options`): recorded in each checkpoint, and
    /// compared when one is recovered.
    pub inputs: Vec<(String, u128)>,
}

/// What a checkpoint holds, recovered.
#[derive(Debug)]
pub(crate) struct Recovered<'h> {
    pub(crate) level: u64,
    pub(crate) initial: u64,
    pub(crate) generated: u64,
    pub(crate) distinct: u64,
    pub(crate) depth: u64,
    /// The outdegree histogram so far; empty from an older checkpoint.
    pub(crate) outdegree: Vec<u64>,
    pub(crate) log: TraceLog,
    /// Each variable's values, as the queue's rows index them.
    pub(crate) values: Vec<Vec<Value<'h>>>,
    /// The behavior graph, when the checkpoint holds one.
    pub(crate) graph: Option<Graph>,
    pub(crate) writer: Writer,
}

/// The counts and position a checkpoint records, and the fingerprint
/// store's runs (each file's name and keys).
#[derive(Debug, Clone)]
pub(crate) struct At {
    pub(crate) level: u64,
    pub(crate) initial: u64,
    pub(crate) generated: u64,
    pub(crate) distinct: u64,
    pub(crate) depth: u64,
    pub(crate) seen_runs: Vec<(String, u64)>,
    pub(crate) outdegree: Option<[u64; crate::search::OUTDEGREE_BUCKETS]>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: u32,
    /// [`RESULTS`] when it was written; 0 in a manifest from before there
    /// was one.
    #[serde(default)]
    results: u32,
    /// The version of kripke that wrote it.
    kripke: String,
    /// Seconds since 1970 when it was written.
    written: u64,
    inputs: Vec<(String, String)>,
    sequence: u64,
    level: u64,
    initial: u64,
    generated: u64,
    distinct: u64,
    depth: u64,
    log_entries: u64,
    log_digest: String,
    states: String,
    states_digest: String,
    rest: u64,
    next: u64,
    /// The behavior graph's file and digest, with liveness properties.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    graph: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    graph_digest: Option<String>,
    /// The set of seen fingerprints' runs in the run's directory, each
    /// file's name and keys: they hold the log's first fingerprints, in
    /// order, so a recovery reopens them and inserts only the rest.
    /// Absent from an older checkpoint, which then rebuilds the set from
    /// the whole log.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    seen_runs: Vec<(String, u64)>,
    /// TLC's outdegree histogram so far. Absent from an older checkpoint,
    /// whose recovery starts it again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    outdegree: Vec<u64>,
}

/// How much of a checkpoint's file is kept in memory before it is written.
const CHUNK: usize = 1 << 20;

/// A checkpoint's file written a chunk at a time, its XXH3-128 digest
/// taken as it goes and written at its end, so that the states file and
/// the graph's are never whole in memory (about the queue's size again
/// at a large checkpoint). The bytes are the ones a whole buffer gave.
pub(crate) struct Hashed {
    file: File,
    hasher: Xxh3Default,
    buf: Vec<u8>,
    /// The frame being filled, of a file written in frames
    /// ([`Hashed::frame`]).
    frame: Vec<u8>,
}

/// Bytes of a frame of the states file, about: a frame ends after the
/// item that passes them.
const FRAME: usize = 1 << 20;

impl Hashed {
    /// Creates (or truncates) the file at `path`.
    fn create(path: &Path) -> io::Result<Self> {
        Ok(Self {
            file: File::create(path)?,
            hasher: Xxh3Default::new(),
            buf: Vec::with_capacity(CHUNK),
            frame: Vec::new(),
        })
    }

    /// Where the next item of a file written in frames goes: whole items
    /// (a count, a value, a block of states) one after another, each frame
    /// its length in 8 bytes and then its items, so that a reader holds a
    /// frame at a time and never the file ([`Frames`]).
    pub(crate) fn frame(&mut self) -> &mut Vec<u8> {
        &mut self.frame
    }

    /// After an item: the frame written, once it is long enough.
    ///
    /// # Errors
    ///
    /// The system's.
    pub(crate) fn item_done(&mut self) -> io::Result<()> {
        if self.frame.len() >= FRAME {
            self.end_frame()?;
        }
        Ok(())
    }

    fn end_frame(&mut self) -> io::Result<()> {
        if self.frame.is_empty() {
            return Ok(());
        }
        self.buf
            .extend_from_slice(&(self.frame.len() as u64).to_le_bytes());
        self.buf.extend_from_slice(&self.frame);
        self.frame.clear();
        self.spill()
    }

    /// Where the next bytes go.
    pub(crate) fn buf(&mut self) -> &mut Vec<u8> {
        &mut self.buf
    }

    /// Writes what is buffered, once it is a chunk or more.
    ///
    /// # Errors
    ///
    /// The system's.
    pub(crate) fn spill(&mut self) -> io::Result<()> {
        if self.buf.len() >= CHUNK {
            self.write_out()?;
        }
        Ok(())
    }

    fn write_out(&mut self) -> io::Result<()> {
        self.hasher.update(&self.buf);
        self.file.write_all(&self.buf)?;
        self.buf.clear();
        Ok(())
    }

    /// Writes the rest and the digest after it, and syncs the file: the
    /// digest.
    fn finish(mut self) -> io::Result<u128> {
        self.end_frame()?;
        self.write_out()?;
        let digest = self.hasher.digest128();
        self.file.write_all(&digest.to_le_bytes())?;
        self.file.sync_all()?;
        Ok(digest)
    }
}

fn hex(d: u128) -> String {
    format!("{d:032x}")
}

fn io_error(path: &Path, e: &io::Error) -> StoreError {
    StoreError::io(path, e)
}

/// Writes a run's checkpoints into one directory.
pub(crate) struct Writer {
    cfg: Checkpointing,
    sequence: u64,
    last: Instant,
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Writer")
            .field("dir", &self.cfg.dir)
            .field("sequence", &self.sequence)
            .finish_non_exhaustive()
    }
}

impl Writer {
    /// For a run that starts afresh: its first checkpoint replaces any in
    /// the directory.
    pub(crate) fn new(cfg: Checkpointing) -> Self {
        Self {
            cfg,
            sequence: 0,
            last: Instant::now(),
        }
    }

    /// Whether a checkpoint is due.
    pub(crate) fn due(&self) -> bool {
        self.last.elapsed() >= self.cfg.every
    }

    /// Whether the run writes checkpoints at all: not with an interval of
    /// [`Duration::MAX`], which a run has that only recovers one
    /// (`-checkpoint 0 -recover DIR`).
    pub(crate) fn writes(&self) -> bool {
        self.cfg.every != Duration::MAX
    }

    /// Writes a checkpoint of a search at a batch boundary.
    ///
    /// # Errors
    ///
    /// A message naming the file that could not be written; the checkpoint
    /// before stays the one in the directory.
    pub(crate) fn write(
        &mut self,
        model: &Model,
        at: At,
        log: &mut TraceLog,
        tables: &Tables<'_>,
        (rest, next): ((&Frontier, usize), &Level),
        graph: Option<&Graph>,
    ) -> Result<(), StoreError> {
        let dir = self.cfg.dir.clone();
        fs::create_dir_all(&dir).map_err(|e| io_error(&dir, &e))?;

        // The log, all on disk.
        let (log_entries, log_digest) = log.persist()?;

        // The tables and the states to expand.
        let sequence = self.sequence + 1;
        let states_name = format!("states-{sequence}.bin");
        let states_path = dir.join(&states_name);
        let (rest, from) = rest;
        let (rest_n, next_n) = (rest.states_from(from) as u64, next.len() as u64);
        let tmp = dir.join(format!("{states_name}.tmp"));
        let io = |e: io::Error| io_error(&states_path, &e);
        let digest = {
            let mut out = Hashed::create(&tmp).map_err(io)?;
            let body = out.buf();
            body.extend_from_slice(STATES_MAGIC);
            body.extend_from_slice(&FORMAT.to_le_bytes());
            body.extend_from_slice(&(model.variables().len() as u64).to_le_bytes());
            // In frames from here on, which a recovery reads one at a
            // time.
            for values in tables.snapshot() {
                snapshot::write_len(values.len(), out.frame());
                for v in &values {
                    snapshot::write(v, out.frame());
                    out.item_done().map_err(io)?;
                }
            }
            // The rest of the level and the next so far, a block at a
            // time: those in the queue's files are read back for it.
            snapshot::write_len(rest.blocks().saturating_sub(from), out.frame());
            rest.each_from(from, &mut |b| {
                b.write(out.frame());
                out.item_done().map_err(io)
            })?;
            snapshot::write_len(next.blocks(), out.frame());
            next.each(&mut |b| {
                b.write(out.frame());
                out.item_done().map_err(io)
            })?;
            let digest = out.finish().map_err(io)?;
            fs::rename(&tmp, &states_path).map_err(io)?;
            digest
        };

        // The behavior graph, with liveness properties.
        let graph_file = match graph {
            None => None,
            Some(g) => {
                let name = format!("graph-{sequence}.bin");
                let path = dir.join(&name);
                let tmp = dir.join(format!("{name}.tmp"));
                let written = (|| -> io::Result<u128> {
                    let mut out = Hashed::create(&tmp)?;
                    out.buf().extend_from_slice(GRAPH_MAGIC);
                    out.buf().extend_from_slice(&FORMAT.to_le_bytes());
                    write_graph(g, &mut out)?;
                    let digest = out.finish()?;
                    fs::rename(&tmp, &path)?;
                    Ok(digest)
                })();
                let digest = written.map_err(|e| io_error(&path, &e))?;
                Some((name, hex(digest)))
            }
        };

        // The manifest, in one rename.
        let manifest = Manifest {
            format: FORMAT,
            results: RESULTS,
            kripke: env!("CARGO_PKG_VERSION").to_owned(),
            written: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            inputs: self
                .cfg
                .inputs
                .iter()
                .map(|(name, d)| (name.clone(), hex(*d)))
                .collect(),
            sequence,
            level: at.level,
            initial: at.initial,
            generated: at.generated,
            distinct: at.distinct,
            depth: at.depth,
            log_entries,
            log_digest: hex(log_digest),
            states: states_name.clone(),
            states_digest: hex(digest),
            rest: rest_n,
            next: next_n,
            graph_digest: graph_file.as_ref().map(|(_, d)| d.clone()),
            seen_runs: at.seen_runs.clone(),
            outdegree: at.outdegree.map(|b| b.to_vec()).unwrap_or_default(),
            graph: graph_file.map(|(n, _)| n),
        };
        let manifest_path = dir.join(MANIFEST);
        let tmp = dir.join(format!("{MANIFEST}.tmp"));
        let text = serde_json::to_string_pretty(&manifest)
            .map_err(|e| StoreError::damaged(&manifest_path, e.to_string()))?;
        let replaced = (|| -> io::Result<()> {
            let mut file = File::create(&tmp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            fs::rename(&tmp, &manifest_path)?;
            // The rename itself, on disk.
            sync_dir(&dir)
        })();
        replaced.map_err(|e| io_error(&manifest_path, &e))?;

        // The files the manifest named before.
        if self.sequence > 0 {
            for kind in ["states", "graph"] {
                let old = dir.join(format!("{kind}-{}.bin", self.sequence));
                if let Err(e) = fs::remove_file(&old)
                    && e.kind() != io::ErrorKind::NotFound
                {
                    // Left behind, not in the way: the manifest names the new one.
                    kripke_eval::output::note(&format!(
                        "kripke: could not remove {}: {e}",
                        old.display()
                    ));
                }
            }
        }
        self.sequence = sequence;
        self.last = Instant::now();
        Ok(())
    }
}

/// Whether `dir` holds a checkpoint.
#[must_use]
pub fn exists(dir: &Path) -> bool {
    dir.join(MANIFEST).is_file()
}

/// Reads the checkpoint in `cfg.dir` for `model`, and the writer that
/// goes on from it.
///
/// # Errors
///
/// A message saying why the checkpoint cannot be used: none in the
/// directory, another format or kripke version, an input that changed, a
/// file whose digest does not match.
/// The log's entries are read from `log.bin` as it stands, without
/// holding them in memory: `each` is given each one's fingerprint, and the
/// recovered log keeps `cap` entries in memory before writing them. The
/// states to expand are read a frame at a time, never the file whole:
/// `block` is given each block, of the next level when its first argument
/// says so and of the rest of the level being expanded otherwise, in
/// order.
pub(crate) fn recover<'h>(
    model: &Model,
    cfg: Checkpointing,
    cap: usize,
    herd: &'h Herd,
    each: &mut dyn FnMut(Fingerprint),
    block: &mut dyn FnMut(bool, Block),
) -> Result<Recovered<'h>, StoreError> {
    let dir = cfg.dir.clone();
    let manifest_path = dir.join(MANIFEST);
    let text = fs::read_to_string(&manifest_path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            StoreError::NoCheckpoint(dir.clone())
        } else {
            io_error(&manifest_path, &e)
        }
    })?;
    let m: Manifest = serde_json::from_str(&text).map_err(|e| {
        StoreError::damaged(&manifest_path, format!("not a kripke checkpoint: {e}"))
    })?;
    if m.format != FORMAT {
        return Err(StoreError::Mismatch(format!(
            "the checkpoint, written by kripke {}, is of format {}; this kripke ({}) reads \
             format {FORMAT}",
            m.kripke,
            m.format,
            env!("CARGO_PKG_VERSION")
        )));
    }
    if m.results != RESULTS {
        return Err(StoreError::Mismatch(format!(
            "the checkpoint was written by kripke {}, and a change since may give a run other \
             results (revision {} then, {RESULTS} in this kripke, {}): the run has to start again",
            m.kripke,
            m.results,
            env!("CARGO_PKG_VERSION")
        )));
    }
    for (name, digest) in &cfg.inputs {
        match m.inputs.iter().find(|(n, _)| n == name) {
            Some((_, d)) if *d == hex(*digest) => {}
            Some(_) => {
                return Err(StoreError::Mismatch(format!(
                    "the {name} changed since the checkpoint was written"
                )));
            }
            None => {
                return Err(StoreError::Mismatch(format!(
                    "the checkpoint does not record the {name}"
                )));
            }
        }
    }
    if let Some((name, _)) = m
        .inputs
        .iter()
        .find(|(n, _)| !cfg.inputs.iter().any(|(c, _)| c == n))
    {
        return Err(StoreError::Mismatch(format!(
            "the checkpoint records a {name} this run does not give"
        )));
    }

    // The log, as far as the checkpoint counts it.
    let digest = u128::from_str_radix(&m.log_digest, 16)
        .map_err(|_| StoreError::damaged(&manifest_path, "a log digest that is not one"))?;
    let log = TraceLog::recover(&dir, m.log_entries, digest, cap, each)?;

    // The tables and the states: the file read through once for its
    // digest, then again a frame at a time.
    let states_path = dir.join(&m.states);
    let corrupt = |what: &str| StoreError::damaged(&states_path, what);
    let io = |e: io::Error| io_error(&states_path, &e);
    let (digest, frames_len) = file_digest(&states_path)
        .map_err(io)?
        .ok_or_else(|| corrupt("cut short"))?;
    if digest.is_none_or(|d| hex(d) != m.states_digest) {
        return Err(corrupt("its digest does not match the checkpoint"));
    }
    let mut reader = BufReader::with_capacity(CHUNK, File::open(&states_path).map_err(io)?);
    let mut head = [0u8; 20];
    reader
        .read_exact(&mut head)
        .map_err(|_| corrupt("cut short"))?;
    let mut input = &head[..];
    let short = || corrupt("cut short");
    if take(&mut input, 8).ok_or_else(short)? != STATES_MAGIC {
        return Err(corrupt("not a kripke states file"));
    }
    if u32_of(take(&mut input, 4).ok_or_else(short)?) != FORMAT {
        return Err(corrupt("of another format"));
    }
    let variables = u64_of(take(&mut input, 8).ok_or_else(short)?);
    if variables != model.variables().len() as u64 {
        return Err(corrupt("its states have another number of variables"));
    }
    let mut frames = Frames {
        reader,
        left: frames_len.saturating_sub(20),
        frame: Vec::new(),
        at: 0,
    };
    let bad = |e: FrameError| match e {
        FrameError::Io(e) => io_error(&states_path, &e),
        FrameError::Short => corrupt("cut short"),
        FrameError::Item(what) => corrupt(&what),
    };
    let member = herd.get();
    let mut values = Vec::new();
    for _ in 0..variables {
        let n = frames
            .item(|input| snapshot::read_len(input).map_err(|e| e.to_string()))
            .map_err(bad)?;
        let mut table = Vec::with_capacity(n.min(1 << 20));
        for _ in 0..n {
            table.push(
                frames
                    .item(|input| {
                        snapshot::read(input, model.symbols(), &member).map_err(|e| e.to_string())
                    })
                    .map_err(bad)?,
            );
        }
        values.push(table);
    }
    let mut counts = [0u64; 2];
    for (level, count) in counts.iter_mut().enumerate() {
        let n = frames
            .item(|input| snapshot::read_len(input).map_err(|e| e.to_string()))
            .map_err(bad)?;
        for _ in 0..n {
            let b = frames
                .item(|input| Block::read(input).ok_or_else(|| "cut short".to_owned()))
                .map_err(bad)?;
            *count += b.len() as u64;
            block(level == 1, b);
        }
    }
    if !frames.at_end().map_err(bad)? {
        return Err(corrupt("bytes after its states"));
    }
    if (counts[0], counts[1]) != (m.rest, m.next) {
        return Err(corrupt("its counts do not match the checkpoint"));
    }

    // The behavior graph, when the checkpoint names one.
    let graph = match (&m.graph, &m.graph_digest) {
        (Some(name), Some(want)) => {
            let path = dir.join(name);
            let data = fs::read(&path).map_err(|e| io_error(&path, &e))?;
            let corrupt = |what: &str| StoreError::damaged(&path, what);
            let (body, trailer) = data
                .split_last_chunk::<16>()
                .ok_or_else(|| corrupt("cut short"))?;
            if xxh3_128(body) != u128::from_le_bytes(*trailer) || hex(xxh3_128(body)) != *want {
                return Err(corrupt("its digest does not match the checkpoint"));
            }
            let mut input = body;
            if take(&mut input, 8) != Some(&GRAPH_MAGIC[..]) {
                return Err(corrupt("not a kripke behavior graph"));
            }
            if take(&mut input, 4).map(u32_of) != Some(FORMAT) {
                return Err(corrupt("of another format"));
            }
            Some(read_graph(input).ok_or_else(|| corrupt("not a behavior graph kripke wrote"))?)
        }
        _ => None,
    };

    let writer = Writer {
        cfg,
        sequence: m.sequence,
        last: Instant::now(),
    };
    Ok(Recovered {
        level: m.level,
        initial: m.initial,
        generated: m.generated,
        distinct: m.distinct,
        depth: m.depth,
        outdegree: m.outdegree,
        log,
        values,
        graph,
        writer,
    })
}

/// The XXH3-128 of all of the file at `path` but its last 16 bytes, if
/// those are that digest, and how many bytes it is of; `None` for a file
/// shorter than a digest. Read through, not held.
fn file_digest(path: &Path) -> io::Result<Option<(Option<u128>, u64)>> {
    let mut file = File::open(path)?;
    let Some(body) = file.metadata()?.len().checked_sub(16) else {
        return Ok(None);
    };
    let mut hasher = Xxh3Default::new();
    let mut buf = vec![0u8; CHUNK];
    let mut left = body;
    while left > 0 {
        let n = usize::try_from(left).unwrap_or(CHUNK).min(CHUNK);
        file.read_exact(&mut buf[..n])?;
        hasher.update(&buf[..n]);
        left -= n as u64;
    }
    let mut trailer = [0u8; 16];
    file.read_exact(&mut trailer)?;
    let digest = hasher.digest128();
    Ok(Some((
        (digest == u128::from_le_bytes(trailer)).then_some(digest),
        body,
    )))
}

/// Why an item of a file in frames could not be read.
enum FrameError {
    Io(io::Error),
    /// The file ends before the item.
    Short,
    /// The item does not decode: why.
    Item(String),
}

/// A file written in frames ([`Hashed::frame`]), read a frame at a time.
struct Frames {
    reader: BufReader<File>,
    /// Bytes of frames still in the file.
    left: u64,
    frame: Vec<u8>,
    /// How far into the frame the items read reach.
    at: usize,
}

impl Frames {
    /// Reads the next frame once the one held is used up; whether there
    /// are items left.
    fn fill(&mut self) -> Result<bool, FrameError> {
        while self.at >= self.frame.len() {
            if self.left == 0 {
                return Ok(false);
            }
            let mut len = [0u8; 8];
            self.reader.read_exact(&mut len).map_err(FrameError::Io)?;
            let len = u64::from_le_bytes(len);
            self.left = self.left.saturating_sub(8);
            // A length the file does not have is a damaged frame, not
            // memory to ask for.
            if len > self.left {
                return Err(FrameError::Short);
            }
            let n = usize::try_from(len).map_err(|_| FrameError::Short)?;
            self.frame.resize(n, 0);
            self.reader
                .read_exact(&mut self.frame)
                .map_err(FrameError::Io)?;
            self.left -= len;
            self.at = 0;
        }
        Ok(true)
    }

    /// The next item, which `read` takes off the front of the frame.
    fn item<T>(
        &mut self,
        read: impl FnOnce(&mut &[u8]) -> Result<T, String>,
    ) -> Result<T, FrameError> {
        if !self.fill()? {
            return Err(FrameError::Short);
        }
        let mut input = &self.frame[self.at..];
        let item = read(&mut input).map_err(FrameError::Item)?;
        self.at = self.frame.len() - input.len();
        Ok(item)
    }

    /// Whether every item has been read.
    fn at_end(&mut self) -> Result<bool, FrameError> {
        Ok(!self.fill()?)
    }
}

/// The first `n` bytes of `input`, taken off it.
fn take<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (head, tail) = input.split_at_checked(n)?;
    *input = tail;
    Some(head)
}

fn u32_of(b: &[u8]) -> u32 {
    u32::from_le_bytes(b.try_into().unwrap_or_default())
}

fn u64_of(b: &[u8]) -> u64 {
    u64::from_le_bytes(b.try_into().unwrap_or_default())
}

#[cfg(test)]
#[path = "checkpoint_tests.rs"]
mod checkpoint_tests;

/// Removes what a run's directory holds only for `-recover`: the trace
/// log, the set of seen states' runs and the checkpoint, once the run has
/// ended other than by a stop, after which nothing reads them (at 5.79
/// billion states, 120 GB of log and 60 GB of runs). `kripke.out` and
/// anything else stay. A file that cannot be removed is noted and left.
pub(crate) fn remove_run_files(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_str().is_some_and(is_run_file) {
            continue;
        }
        let path = entry.path();
        if let Err(e) = fs::remove_file(&path)
            && e.kind() != io::ErrorKind::NotFound
        {
            kripke_eval::output::note(&format!("kripke: could not remove {}: {e}", path.display()));
        }
    }
}

/// Whether `name` is one of the files a run writes for `-recover` or for
/// itself: `log.bin`, `checkpoint.json`, `fp-N.bin` and `fp-N.idx`,
/// `states-N.bin`, `graph-N.bin`, and the queue's `queue-N.bin`.
fn is_run_file(name: &str) -> bool {
    let numbered = |prefix: &str, suffix: &str| {
        name.strip_prefix(prefix)
            .and_then(|r| r.strip_suffix(suffix))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    name == LOG
        || name == MANIFEST
        || numbered("fp-", ".bin")
        || numbered("fp-", ".idx")
        || numbered("queue-", ".bin")
        || numbered("states-", ".bin")
        || numbered("graph-", ".bin")
}

/// The set of seen fingerprints' runs the checkpoint in `dir` records,
/// each file's name and keys; none when it records none or cannot be read
/// (the recovery then reports why).
pub(crate) fn seen_runs(dir: &Path) -> Vec<(String, u64)> {
    fs::read_to_string(dir.join(MANIFEST))
        .ok()
        .and_then(|text| serde_json::from_str::<Manifest>(&text).ok())
        .map(|m| m.seen_runs)
        .unwrap_or_default()
}
