//! Recorded runs, kept on disk so a slow TLC run is made once.
//!
//! A record is a JSON file at
//! `<root>/<corpus>/<model>/<oracle>-<key>.json`, beside the run's full
//! output in `<oracle>-<key>.log`. The key is a digest of everything the
//! result depends on: the oracle and its build, the options, the number of
//! workers and the model's input files. A record of a timeout stands for
//! "slower than this limit" and is reused only for a limit no longer than
//! its own.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::OracleError;
use crate::hash;
use crate::outcome::{Outcome, Verdict};

/// The format of a record file; a change that older readers would misread
/// bumps it, and records of another format are not reused.
pub const RECORD_FORMAT: u32 = 1;

/// One run of one model with one oracle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// [`RECORD_FORMAT`] when written.
    pub format: u32,
    /// The corpus.
    pub corpus: String,
    /// The model.
    pub model: String,
    /// The oracle's name.
    pub oracle: String,
    /// The oracle build's digest ([`crate::Oracle::identity`]).
    pub oracle_identity: String,
    /// The model's options.
    pub options: Vec<String>,
    /// Worker threads.
    pub workers: usize,
    /// The digest of the model's input files.
    pub input_hash: String,
    /// The cache key.
    pub key: String,
    /// When the run started, in seconds since the Unix epoch.
    pub started_unix: u64,
    /// Wall-clock seconds.
    pub seconds: f64,
    /// The time limit the run had, in seconds.
    pub timeout_seconds: u64,
    /// The exit status, if the process exited rather than being killed.
    pub exit_code: Option<i32>,
    /// Hardware threads on the machine that ran it.
    pub cpus: usize,
    /// The command line.
    pub command: String,
    /// What it found.
    pub outcome: Outcome,
}

/// The cache key of a run.
#[must_use]
pub fn key(
    oracle: &str,
    oracle_identity: &str,
    options: &[String],
    workers: usize,
    input_hash: &str,
) -> String {
    let workers = workers.to_string();
    let mut parts: Vec<&[u8]> = vec![
        oracle.as_bytes(),
        oracle_identity.as_bytes(),
        workers.as_bytes(),
        input_hash.as_bytes(),
    ];
    parts.extend(options.iter().map(|o| o.as_bytes()));
    let mut digest = hash::parts(parts);
    digest.truncate(24);
    digest
}

/// The directory records live in.
#[derive(Debug, Clone)]
pub struct Cache {
    root: PathBuf,
}

impl Cache {
    /// A cache rooted at `root`.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// `KRIPKE_ORACLE_CACHE`, else `$XDG_CACHE_HOME/kripke/oracle`, else
    /// `~/.cache/kripke/oracle`; `None` without any of them. Outside the
    /// workspace's `target/` so that `cargo clean` keeps the records.
    #[must_use]
    pub fn default_root() -> Option<PathBuf> {
        if let Some(dir) = env::var_os("KRIPKE_ORACLE_CACHE") {
            return Some(PathBuf::from(dir));
        }
        if let Some(dir) = env::var_os("XDG_CACHE_HOME") {
            return Some(PathBuf::from(dir).join("kripke/oracle"));
        }
        env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache/kripke/oracle"))
    }

    /// Where a run's scratch directories go.
    #[must_use]
    pub fn scratch(&self) -> PathBuf {
        self.root.join("scratch")
    }

    fn base(&self, corpus: &str, model: &str, oracle: &str, key: &str) -> PathBuf {
        self.root
            .join(corpus)
            .join(model)
            .join(format!("{oracle}-{key}"))
    }

    /// The record file of a run.
    #[must_use]
    pub fn record_path(&self, corpus: &str, model: &str, oracle: &str, key: &str) -> PathBuf {
        self.base(corpus, model, oracle, key).with_extension("json")
    }

    /// The output file of a run.
    #[must_use]
    pub fn log_path(&self, corpus: &str, model: &str, oracle: &str, key: &str) -> PathBuf {
        self.base(corpus, model, oracle, key).with_extension("log")
    }

    /// The record of a run, if there is one in the current format.
    ///
    /// # Errors
    ///
    /// [`OracleError::Io`] when the file exists but cannot be read, and
    /// [`OracleError::Record`] when it is not a record.
    pub fn load(
        &self,
        corpus: &str,
        model: &str,
        oracle: &str,
        key: &str,
    ) -> Result<Option<Record>, OracleError> {
        let path = self.record_path(corpus, model, oracle, key);
        if !path.exists() {
            return Ok(None);
        }
        let text = fs::read_to_string(&path).map_err(OracleError::io(&path))?;
        let record: Record =
            serde_json::from_str(&text).map_err(|source| OracleError::Record { path, source })?;
        Ok((record.format == RECORD_FORMAT).then_some(record))
    }

    /// Writes a record, replacing any earlier one atomically.
    ///
    /// # Errors
    ///
    /// [`OracleError::Io`] when the directory or the file cannot be
    /// written.
    pub fn store(&self, record: &Record) -> Result<PathBuf, OracleError> {
        let path = self.record_path(&record.corpus, &record.model, &record.oracle, &record.key);
        let dir = path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(dir).map_err(OracleError::io(dir))?;
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(record).map_err(|source| OracleError::Record {
            path: path.clone(),
            source,
        })?;
        fs::write(&tmp, text + "\n").map_err(OracleError::io(&tmp))?;
        fs::rename(&tmp, &path).map_err(OracleError::io(&path))?;
        Ok(path)
    }
}

/// Whether a record answers a request for a run with this time limit: any
/// finished run does, and a timeout only for a limit no longer than its
/// own.
#[must_use]
pub fn reusable(record: &Record, timeout_seconds: u64) -> bool {
    match record.outcome.verdict {
        Verdict::Timeout { seconds } => timeout_seconds <= seconds,
        _ => true,
    }
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod cache_tests;
