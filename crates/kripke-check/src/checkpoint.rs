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
//! - `log.bin`: the trace log, 20 bytes an entry (fingerprint and parent,
//!   little-endian). It only grows, so each checkpoint appends the entries
//!   since the last; a later run's entries past the checkpoint's count are
//!   dropped on recovery.
//! - `states-N.bin`: the states to expand, each its parent's place in the
//!   log and its variables ([`kripke_value::snapshot`]), ending with an
//!   XXH3-128 digest of what precedes it.
//! - `checkpoint.json`: what the checkpoint is (counts, the log's length
//!   and digest, the states file and its digest, kripke's version and
//!   digests of the inputs), replaced in one rename once the rest is on
//!   disk. A checkpoint exists when this file names it; a run killed while
//!   writing one leaves the one before.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kripke_eval::{Model, State};
use kripke_value::snapshot;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use xxhash_rust::xxh3::{Xxh3Default, xxh3_128};

use crate::fingerprint::Fingerprint;

/// The version of the files' layout; a checkpoint of another is refused.
const FORMAT: u32 = 1;
const MANIFEST: &str = "checkpoint.json";
const LOG: &str = "log.bin";
const ENTRY: usize = 20;
const STATES_MAGIC: &[u8; 8] = b"KRIPKEST";
/// States encoded per task when a checkpoint is written.
const CHUNK: usize = 4096;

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
pub(crate) struct Recovered {
    pub(crate) level: u64,
    pub(crate) initial: u64,
    pub(crate) generated: u64,
    pub(crate) distinct: u64,
    pub(crate) depth: u64,
    pub(crate) log: Vec<(Fingerprint, u32)>,
    /// The states of the level being expanded not yet expanded.
    pub(crate) rest: Vec<(State, u32)>,
    /// The next level's states found so far.
    pub(crate) next: Vec<(State, u32)>,
    pub(crate) writer: Writer,
}

/// The counts and position a checkpoint records.
#[derive(Debug, Clone, Copy)]
pub(crate) struct At {
    pub(crate) level: u64,
    pub(crate) initial: u64,
    pub(crate) generated: u64,
    pub(crate) distinct: u64,
    pub(crate) depth: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: u32,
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
}

fn hex(d: u128) -> String {
    format!("{d:032x}")
}

fn io_error(path: &Path, e: &io::Error) -> String {
    format!("{}: {e}", path.display())
}

/// Writes a run's checkpoints into one directory.
pub(crate) struct Writer {
    cfg: Checkpointing,
    /// `log.bin`, open for appending once the first checkpoint made it.
    log: Option<File>,
    /// Log entries on disk, and the digest of their bytes.
    logged: usize,
    log_digest: Xxh3Default,
    sequence: u64,
    last: Instant,
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Writer")
            .field("dir", &self.cfg.dir)
            .field("logged", &self.logged)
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
            log: None,
            logged: 0,
            log_digest: Xxh3Default::new(),
            sequence: 0,
            last: Instant::now(),
        }
    }

    /// Whether a checkpoint is due.
    pub(crate) fn due(&self) -> bool {
        self.last.elapsed() >= self.cfg.every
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
        pool: &rayon::ThreadPool,
        at: At,
        log: &[(Fingerprint, u32)],
        rest: &[(State, u32)],
        next: &[(State, u32)],
    ) -> Result<(), String> {
        let dir = self.cfg.dir.clone();
        fs::create_dir_all(&dir).map_err(|e| io_error(&dir, &e))?;

        // The log's new entries.
        let log_path = dir.join(LOG);
        if self.log.is_none() {
            let file = File::create(&log_path).map_err(|e| io_error(&log_path, &e))?;
            self.log = Some(file);
            self.logged = 0;
            self.log_digest = Xxh3Default::new();
        }
        let mut bytes = Vec::with_capacity((log.len() - self.logged) * ENTRY);
        for (fp, parent) in &log[self.logged..] {
            bytes.extend_from_slice(&fp.to_le_bytes());
            bytes.extend_from_slice(&parent.to_le_bytes());
        }
        if let Some(file) = &mut self.log {
            file.write_all(&bytes)
                .and_then(|()| file.sync_data())
                .map_err(|e| io_error(&log_path, &e))?;
        }
        self.log_digest.update(&bytes);
        self.logged = log.len();

        // The states to expand, encoded in parallel.
        let sequence = self.sequence + 1;
        let states_name = format!("states-{sequence}.bin");
        let states_path = dir.join(&states_name);
        let mut header = Vec::new();
        header.extend_from_slice(STATES_MAGIC);
        header.extend_from_slice(&FORMAT.to_le_bytes());
        header.extend_from_slice(&(model.variables().len() as u64).to_le_bytes());
        header.extend_from_slice(&(rest.len() as u64).to_le_bytes());
        header.extend_from_slice(&(next.len() as u64).to_le_bytes());
        let chunks: Vec<Vec<u8>> = pool.install(|| {
            rest.par_chunks(CHUNK)
                .chain(next.par_chunks(CHUNK))
                .map(|chunk| {
                    let mut out = Vec::new();
                    for (state, parent) in chunk {
                        out.extend_from_slice(&parent.to_le_bytes());
                        for v in state.iter() {
                            snapshot::write(v, &mut out);
                        }
                    }
                    out
                })
                .collect()
        });
        let mut digest = Xxh3Default::new();
        let tmp = dir.join(format!("{states_name}.tmp"));
        let written = (|| -> io::Result<()> {
            let mut file = io::BufWriter::new(File::create(&tmp)?);
            file.write_all(&header)?;
            digest.update(&header);
            for chunk in &chunks {
                file.write_all(chunk)?;
                digest.update(chunk);
            }
            file.write_all(&digest.digest128().to_le_bytes())?;
            let file = file.into_inner().map_err(io::IntoInnerError::into_error)?;
            file.sync_all()?;
            fs::rename(&tmp, &states_path)
        })();
        written.map_err(|e| io_error(&states_path, &e))?;

        // The manifest, in one rename.
        let manifest = Manifest {
            format: FORMAT,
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
            log_entries: log.len() as u64,
            log_digest: hex(self.log_digest.digest128()),
            states: states_name.clone(),
            states_digest: hex(digest.digest128()),
            rest: rest.len() as u64,
            next: next.len() as u64,
        };
        let manifest_path = dir.join(MANIFEST);
        let tmp = dir.join(format!("{MANIFEST}.tmp"));
        let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
        let replaced = (|| -> io::Result<()> {
            let mut file = File::create(&tmp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            fs::rename(&tmp, &manifest_path)?;
            // The rename itself, on disk.
            File::open(&dir)?.sync_all()
        })();
        replaced.map_err(|e| io_error(&manifest_path, &e))?;

        // The states file the manifest named before.
        if self.sequence > 0 {
            let old = dir.join(format!("states-{}.bin", self.sequence));
            if let Err(e) = fs::remove_file(&old)
                && e.kind() != io::ErrorKind::NotFound
            {
                // Left behind, not in the way: the manifest names the new one.
                eprintln!("kripke: could not remove {}: {e}", old.display());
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
pub(crate) fn recover(model: &Model, cfg: Checkpointing) -> Result<Recovered, String> {
    let dir = cfg.dir.clone();
    let manifest_path = dir.join(MANIFEST);
    let text = fs::read_to_string(&manifest_path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            format!("no checkpoint in {}", dir.display())
        } else {
            io_error(&manifest_path, &e)
        }
    })?;
    let m: Manifest = serde_json::from_str(&text)
        .map_err(|e| format!("{}: not a kripke checkpoint: {e}", manifest_path.display()))?;
    if m.format != FORMAT {
        return Err(format!(
            "the checkpoint is of format {}; this kripke reads format {FORMAT}",
            m.format
        ));
    }
    if m.kripke != env!("CARGO_PKG_VERSION") {
        return Err(format!(
            "the checkpoint was written by kripke {}; this is kripke {}",
            m.kripke,
            env!("CARGO_PKG_VERSION")
        ));
    }
    for (name, digest) in &cfg.inputs {
        match m.inputs.iter().find(|(n, _)| n == name) {
            Some((_, d)) if *d == hex(*digest) => {}
            Some(_) => {
                return Err(format!(
                    "the {name} changed since the checkpoint was written"
                ));
            }
            None => return Err(format!("the checkpoint does not record the {name}")),
        }
    }
    if let Some((name, _)) = m
        .inputs
        .iter()
        .find(|(n, _)| !cfg.inputs.iter().any(|(c, _)| c == n))
    {
        return Err(format!(
            "the checkpoint records a {name} this run does not give"
        ));
    }

    // The log, as far as the checkpoint counts it.
    let log_path = dir.join(LOG);
    let entries = usize::try_from(m.log_entries).map_err(|_| "a log past memory".to_owned())?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&log_path)
        .map_err(|e| io_error(&log_path, &e))?;
    let mut bytes = vec![0u8; entries * ENTRY];
    file.read_exact(&mut bytes).map_err(|e| {
        format!(
            "{}: shorter than the checkpoint says: {e}",
            log_path.display()
        )
    })?;
    let mut log_digest = Xxh3Default::new();
    log_digest.update(&bytes);
    if hex(log_digest.digest128()) != m.log_digest {
        return Err(format!(
            "{}: its digest does not match the checkpoint",
            log_path.display()
        ));
    }
    let log = bytes
        .as_chunks::<ENTRY>()
        .0
        .iter()
        .map(|e| {
            let (fp, parent) = e.split_at(16);
            (
                u128::from_le_bytes(fp.try_into().unwrap_or_default()),
                u32_of(parent),
            )
        })
        .collect();
    // Entries a later, unfinished checkpoint appended.
    file.set_len((entries * ENTRY) as u64)
        .and_then(|()| file.seek(SeekFrom::End(0)).map(|_| ()))
        .map_err(|e| io_error(&log_path, &e))?;

    // The states.
    let states_path = dir.join(&m.states);
    let data = fs::read(&states_path).map_err(|e| io_error(&states_path, &e))?;
    let corrupt = |what: &str| format!("{}: {what}", states_path.display());
    let (body, trailer) = data
        .split_last_chunk::<16>()
        .ok_or_else(|| corrupt("cut short"))?;
    if xxh3_128(body) != u128::from_le_bytes(*trailer) || hex(xxh3_128(body)) != m.states_digest {
        return Err(corrupt("its digest does not match the checkpoint"));
    }
    let mut input = body;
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
    let rest_n = u64_of(take(&mut input, 8).ok_or_else(short)?);
    let next_n = u64_of(take(&mut input, 8).ok_or_else(short)?);
    if (rest_n, next_n) != (m.rest, m.next) {
        return Err(corrupt("its counts do not match the checkpoint"));
    }
    let mut states = Vec::new();
    for _ in 0..rest_n + next_n {
        let parent = u32_of(take(&mut input, 4).ok_or_else(short)?);
        let mut values = Vec::with_capacity(model.variables().len());
        for _ in 0..variables {
            let v =
                snapshot::read(&mut input, model.symbols()).map_err(|e| corrupt(&e.to_string()))?;
            values.push(v);
        }
        states.push((State::from(values), parent));
    }
    if !input.is_empty() {
        return Err(corrupt("bytes after its states"));
    }
    let next = states.split_off(
        usize::try_from(rest_n)
            .unwrap_or(usize::MAX)
            .min(states.len()),
    );
    let rest = states;

    let writer = Writer {
        cfg,
        log: Some(file),
        logged: entries,
        log_digest,
        sequence: m.sequence,
        last: Instant::now(),
    };
    Ok(Recovered {
        level: m.level,
        initial: m.initial,
        generated: m.generated,
        distinct: m.distinct,
        depth: m.depth,
        log,
        rest,
        next,
        writer,
    })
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
