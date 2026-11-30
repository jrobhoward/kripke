//! Runs one model with one oracle, under a time limit.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::cache::{Cache, RECORD_FORMAT, Record, key, reusable};
use crate::error::OracleError;
use crate::hash;
use crate::manifest::Model;
use crate::oracle::Oracle;
use crate::outcome::{Outcome, Verdict};
use crate::tlc_output;

/// How to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Worker threads.
    pub workers: usize,
    /// The time limit; the run is killed when it is reached.
    pub timeout: Duration,
    /// Run under `nice -n` this level, so as not to slow other work.
    pub nice: Option<i32>,
}

/// A run's record and anything it left behind.
#[derive(Debug)]
pub struct Ran {
    /// The record, already stored.
    pub record: Record,
    /// Whether the record came from the cache rather than a new run.
    pub cached: bool,
    /// A scratch directory that could not be removed.
    pub leftover: Option<(PathBuf, String)>,
}

/// How often a running process is checked on.
const POLL: Duration = Duration::from_millis(50);

/// What a run's record is filed under.
struct RunKey {
    oracle_identity: String,
    input_hash: String,
    key: String,
}

fn run_key(oracle: &Oracle, model: &Model, workers: usize) -> Result<RunKey, OracleError> {
    let oracle_identity = oracle.identity()?;
    let input_hash = hash::inputs(model)?;
    // TLC's Java properties decide its result as its options do.
    let mut options = model.options.clone();
    if matches!(oracle, Oracle::Tlc { .. }) {
        options.extend(model.tlc_properties.iter().cloned());
    }
    let key = key(
        oracle.name(),
        &oracle_identity,
        &options,
        workers,
        &input_hash,
    );
    Ok(RunKey {
        oracle_identity,
        input_hash,
        key,
    })
}

/// The recorded run of `model` with `oracle` and these settings, if the
/// cache has one usable for them; runs nothing.
///
/// # Errors
///
/// [`OracleError::Io`] when an input or the record cannot be read, and
/// [`OracleError::Record`] when the record is malformed.
pub fn lookup(
    oracle: &Oracle,
    corpus: &str,
    model: &Model,
    settings: Settings,
    cache: &Cache,
) -> Result<Option<Record>, OracleError> {
    let RunKey { key, .. } = run_key(oracle, model, settings.workers)?;
    let record = cache.load(corpus, &model.id, oracle.name(), &key)?;
    Ok(record.filter(|r| reusable(r, settings.timeout.as_secs())))
}

/// Runs `model` with `oracle`, or reuses its record when the cache has a
/// usable one and `rerun` is false; stores the new record.
///
/// # Errors
///
/// [`OracleError::Io`] when an input, the log or the record cannot be read
/// or written, and [`OracleError::Spawn`] when the oracle cannot be
/// started.
pub fn run(
    oracle: &Oracle,
    corpus: &str,
    model: &Model,
    settings: Settings,
    cache: &Cache,
    rerun: bool,
) -> Result<Ran, OracleError> {
    let RunKey {
        oracle_identity,
        input_hash,
        key,
    } = run_key(oracle, model, settings.workers)?;
    let timeout_seconds = settings.timeout.as_secs();

    if !rerun
        && let Some(record) = cache.load(corpus, &model.id, oracle.name(), &key)?
        && reusable(&record, timeout_seconds)
    {
        return Ok(Ran {
            record,
            cached: true,
            leftover: None,
        });
    }

    let scratch = cache.scratch().join(format!(
        "{}-{}-{}",
        oracle.name(),
        model.id,
        std::process::id()
    ));
    fs::create_dir_all(&scratch).map_err(OracleError::io(&scratch))?;
    let mut invocation = oracle.invocation(model, settings.workers, &scratch);
    if let Some(level) = settings.nice {
        invocation = invocation.niced(level);
    }
    let log = cache.log_path(corpus, &model.id, oracle.name(), &key);
    let started_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());

    let executed = execute(&invocation, &log, settings.timeout)
        .and_then(|ran| Ok((ran, fs::read(&log).map_err(OracleError::io(&log))?)));
    // The scratch directory goes whether or not the run could be made.
    let leftover = fs::remove_dir_all(&scratch)
        .err()
        .map(|e| (scratch, e.to_string()));
    let ((exit_code, seconds, timed_out), output) = executed?;
    let mut outcome = tlc_output::read(&String::from_utf8_lossy(&output), exit_code);
    if timed_out {
        outcome = Outcome {
            verdict: Verdict::Timeout {
                seconds: timeout_seconds,
            },
            ..outcome
        };
    }

    let record = Record {
        format: RECORD_FORMAT,
        corpus: corpus.to_owned(),
        model: model.id.clone(),
        oracle: oracle.name().to_owned(),
        oracle_identity,
        options: model.options.clone(),
        workers: settings.workers,
        input_hash,
        key,
        started_unix,
        seconds,
        timeout_seconds,
        exit_code,
        cpus: thread::available_parallelism().map_or(1, usize::from),
        command: invocation.display(),
        outcome,
    };
    cache.store(&record)?;
    Ok(Ran {
        record,
        cached: false,
        leftover,
    })
}

/// Runs the invocation with its output (both streams) in `log`; returns
/// the exit status (`None` when killed), the seconds taken, and whether
/// the time limit killed it.
fn execute(
    invocation: &crate::oracle::Invocation,
    log: &Path,
    timeout: Duration,
) -> Result<(Option<i32>, f64, bool), OracleError> {
    if let Some(dir) = log.parent() {
        fs::create_dir_all(dir).map_err(OracleError::io(dir))?;
    }
    let out = File::create(log).map_err(OracleError::io(log))?;
    let err = out.try_clone().map_err(OracleError::io(log))?;
    let start = Instant::now();
    let mut child = Command::new(&invocation.program)
        .args(&invocation.args)
        .current_dir(&invocation.cwd)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn()
        .map_err(|source| OracleError::Spawn {
            program: invocation.program.to_string_lossy().into_owned(),
            source,
        })?;
    loop {
        if let Some(status) = child.try_wait().map_err(OracleError::io(log))? {
            return Ok((status.code(), start.elapsed().as_secs_f64(), false));
        }
        if start.elapsed() >= timeout {
            // The process may have exited between the check and the kill;
            // either way it is reaped below.
            let _ = child.kill();
            child.wait().map_err(OracleError::io(log))?;
            return Ok((None, start.elapsed().as_secs_f64(), true));
        }
        thread::sleep(POLL);
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod run_tests;
