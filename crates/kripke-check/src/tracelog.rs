//! The trace log: each distinct state's fingerprint and the place in the
//! log of the state it was found from, in the order states are found. It
//! is read back only to build a counterexample, and on recovery to
//! rebuild the set of states seen.
//!
//! Entries are kept in memory up to a cap, then appended to `log.bin` in
//! the run's directory, made then (DESIGN.md, "Checkpoints at batch boundaries"): at 5.79 billion states
//! the log is 122 GB, more than the memory of the machines it runs on.
//! An entry on disk is 21 bytes, the fingerprint (16) and the parent's
//! place (5), little-endian; 40 bits place 1.1 trillion states, where 32
//! placed 4.3 billion. Checkpoints sync the file and record how many
//! entries of it they count, with the digest of their bytes.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use xxhash_rust::xxh3::Xxh3Default;

use crate::error::StoreError;
use crate::fingerprint::Fingerprint;

/// A state's place in the trace log.
pub(crate) type Place = u64;

/// The parent of an initial state; also one past the last place.
pub(crate) const ROOT: Place = (1 << 40) - 1;

/// Bytes an entry on disk.
pub(crate) const ENTRY: usize = 21;

/// The log's file in the run's directory.
pub(crate) const LOG: &str = "log.bin";

/// Entries kept in memory before they are written: 4 million, 96 MB.
pub const LOG_MEM: usize = 1 << 22;

fn io_error(path: &Path, e: &io::Error) -> StoreError {
    StoreError::io(path, e)
}

fn encode(fp: Fingerprint, parent: Place, out: &mut Vec<u8>) {
    out.extend_from_slice(&fp.to_le_bytes());
    out.extend_from_slice(&parent.to_le_bytes()[..5]);
}

pub(crate) fn decode(entry: &[u8; ENTRY]) -> (Fingerprint, Place) {
    let (fp, parent) = entry.split_at(16);
    let mut fp_bytes = [0u8; 16];
    fp_bytes.copy_from_slice(fp);
    let mut parent_bytes = [0u8; 8];
    parent_bytes[..5].copy_from_slice(parent);
    (
        u128::from_le_bytes(fp_bytes),
        u64::from_le_bytes(parent_bytes),
    )
}

/// The trace log of a run.
pub(crate) struct TraceLog {
    /// The entries after those on disk.
    fps: Vec<Fingerprint>,
    parents: Vec<Place>,
    /// Entries in the file, which come before those in memory.
    on_disk: u64,
    /// The run's directory; `None` keeps every entry in memory.
    dir: Option<PathBuf>,
    /// `log.bin`, open for reading and appending once made.
    file: Option<File>,
    /// The digest of the file's bytes.
    digest: Xxh3Default,
    /// Entries kept in memory before they are written.
    cap: usize,
}

impl std::fmt::Debug for TraceLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TraceLog")
            .field("on_disk", &self.on_disk)
            .field("in_memory", &self.fps.len())
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl TraceLog {
    /// An empty log, written to `dir` past `cap` entries in memory.
    pub(crate) fn new(dir: Option<PathBuf>, cap: usize) -> Self {
        Self {
            fps: Vec::new(),
            parents: Vec::new(),
            on_disk: 0,
            dir,
            file: None,
            digest: Xxh3Default::new(),
            cap: cap.max(1),
        }
    }

    /// Entries in `log.bin`.
    pub(crate) const fn on_disk(&self) -> u64 {
        self.on_disk
    }

    /// Entries in the log.
    pub(crate) fn len(&self) -> u64 {
        self.on_disk + self.fps.len() as u64
    }

    /// Appends an entry and gives its place.
    ///
    /// # Errors
    ///
    /// A message when the entries could not be written, or the log has no
    /// place left.
    pub(crate) fn push(&mut self, fp: Fingerprint, parent: Place) -> Result<Place, StoreError> {
        let place = self.len();
        if place >= ROOT {
            return Err(StoreError::LogFull { limit: ROOT });
        }
        self.fps.push(fp);
        self.parents.push(parent);
        if self.fps.len() >= self.cap && self.dir.is_some() {
            self.write_out()?;
        }
        Ok(place)
    }

    /// The entry at `place`: its fingerprint and its parent's place.
    pub(crate) fn get(&self, place: Place) -> Option<(Fingerprint, Place)> {
        if let Some(i) = place.checked_sub(self.on_disk) {
            let i = usize::try_from(i).ok()?;
            return Some((*self.fps.get(i)?, *self.parents.get(i)?));
        }
        let mut file = self.file.as_ref()?;
        let mut entry = [0u8; ENTRY];
        file.seek(SeekFrom::Start(place * ENTRY as u64)).ok()?;
        file.read_exact(&mut entry).ok()?;
        Some(decode(&entry))
    }

    /// For a checkpoint: every entry written and synced; how many there
    /// are and the digest of their bytes.
    ///
    /// # Errors
    ///
    /// A message naming the file that could not be written.
    pub(crate) fn persist(&mut self) -> Result<(u64, u128), StoreError> {
        self.write_out()?;
        let path = self.path()?;
        let file = self.open()?;
        file.sync_data().map_err(|e| io_error(&path, &e))?;
        Ok((self.on_disk, self.digest.digest128()))
    }

    fn path(&self) -> Result<PathBuf, StoreError> {
        self.dir
            .as_ref()
            .map(|d| d.join(LOG))
            .ok_or(StoreError::NoDirectory)
    }

    /// `log.bin`, made empty in the run's directory the first time.
    fn open(&mut self) -> Result<&mut File, StoreError> {
        let path = self.path()?;
        if self.file.is_none() {
            if let Some(dir) = &self.dir {
                fs::create_dir_all(dir).map_err(|e| io_error(dir, &e))?;
            }
            File::create(&path).map_err(|e| io_error(&path, &e))?;
            let file = OpenOptions::new()
                .read(true)
                .append(true)
                .open(&path)
                .map_err(|e| io_error(&path, &e))?;
            self.file = Some(file);
        }
        self.file
            .as_mut()
            .ok_or_else(|| io_error(&path, &io::Error::other("not open")))
    }

    /// Appends the entries in memory to the file.
    fn write_out(&mut self) -> Result<(), StoreError> {
        let path = self.path()?;
        let mut bytes = Vec::with_capacity(self.fps.len() * ENTRY);
        for (&fp, &parent) in self.fps.iter().zip(&self.parents) {
            encode(fp, parent, &mut bytes);
        }
        let file = self.open()?;
        file.write_all(&bytes).map_err(|e| io_error(&path, &e))?;
        self.digest.update(&bytes);
        self.on_disk += self.fps.len() as u64;
        self.fps.clear();
        self.parents.clear();
        Ok(())
    }

    /// The log of the checkpoint in `dir`: the first `entries` entries of
    /// its `log.bin`, whose bytes must have the digest `digest`; entries a
    /// later run appended past them are dropped. `each` is given each
    /// entry's fingerprint, in order, as the file is read.
    ///
    /// # Errors
    ///
    /// A message when the file cannot be read, is shorter than `entries`,
    /// or its digest differs.
    pub(crate) fn recover(
        dir: &Path,
        entries: u64,
        digest: u128,
        cap: usize,
        each: &mut dyn FnMut(Fingerprint),
    ) -> Result<Self, StoreError> {
        let path = dir.join(LOG);
        let length = entries * ENTRY as u64;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|e| io_error(&path, &e))?;
        let size = file.metadata().map_err(|e| io_error(&path, &e))?.len();
        if size < length {
            return Err(StoreError::damaged(
                &path,
                format!("shorter than the checkpoint says ({size} bytes, not {length})"),
            ));
        }
        file.set_len(length).map_err(|e| io_error(&path, &e))?;
        let mut sum = Xxh3Default::new();
        let mut reader = BufReader::with_capacity(1 << 20, &file);
        let mut entry = [0u8; ENTRY];
        for _ in 0..entries {
            reader
                .read_exact(&mut entry)
                .map_err(|e| io_error(&path, &e))?;
            sum.update(&entry);
            each(decode(&entry).0);
        }
        if sum.digest128() != digest {
            return Err(StoreError::damaged(
                &path,
                "its digest does not match the checkpoint",
            ));
        }
        drop(reader);
        drop(file);
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(&path)
            .map_err(|e| io_error(&path, &e))?;
        Ok(Self {
            fps: Vec::new(),
            parents: Vec::new(),
            on_disk: entries,
            dir: Some(dir.to_owned()),
            file: Some(file),
            digest: sum,
            cap: cap.max(1),
        })
    }
}

#[cfg(test)]
#[path = "tracelog_tests.rs"]
mod tracelog_tests;
