//! Runs `kripke` as a process on a generated model and reads its JSON
//! result (`-result`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde_json::Value as Json;

#[cfg(unix)]
use crate::error::Interrupted;

/// How to run kripke.
#[derive(Debug, Clone)]
pub struct Checker {
    /// The `kripke` binary.
    pub kripke: PathBuf,
    /// `-workers`: a number or `auto`.
    pub workers: String,
    /// Run kripke with `-tui`, on this program's terminal: its view of
    /// the search, then of the result, until a key closes it. Without a
    /// terminal kripke prints its plain output there instead.
    pub tui: bool,
}

/// What a run found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The result's `verdict`.
    pub verdict: String,
    /// Distinct states.
    pub distinct: u64,
    /// The depth of the search, as TLC counts it: the levels reached, the
    /// initial states' being 1.
    pub depth: u64,
    /// The run's time in seconds.
    pub seconds: f64,
    /// The counterexample's steps (the result's `trace`), empty without
    /// one.
    pub trace: Vec<Json>,
}

impl Found {
    /// Reads a `-result` file's text.
    ///
    /// # Errors
    ///
    /// Text that is not kripke's result.
    pub fn from_result(text: &str) -> Result<Self> {
        let json: Json = serde_json::from_str(text).context("kripke's result is not JSON")?;
        let verdict = json["verdict"]
            .as_str()
            .context("kripke's result has no verdict")?
            .to_owned();
        Ok(Self {
            verdict,
            distinct: json["distinct"].as_u64().unwrap_or(0),
            depth: json["depth"].as_u64().unwrap_or(0),
            seconds: json["seconds"].as_f64().unwrap_or(0.0),
            trace: json["trace"].as_array().cloned().unwrap_or_default(),
        })
    }

    /// The `json` form of variable `name` in the trace's last state.
    #[must_use]
    pub fn last(&self, name: &str) -> Option<&Json> {
        self.trace
            .last()?
            .get("variables")?
            .as_array()?
            .iter()
            .find(|v| v["name"] == name)?
            .get("json")
    }

    /// The trace's actions after the initial state, in order.
    #[must_use]
    pub fn actions(&self) -> Vec<&str> {
        self.trace
            .iter()
            .skip(1)
            .filter_map(|step| step["action"].as_str())
            .collect()
    }
}

impl Checker {
    /// Writes `files` (name and text each) into `dir` and checks module
    /// `module` there with its configuration `module.cfg`.
    ///
    /// # Errors
    ///
    /// A file that cannot be written, a `kripke` that cannot be run, or a
    /// run that wrote no result (its output is in the error).
    pub fn check(&self, dir: &Path, module: &str, files: &[(&str, &str)]) -> Result<Found> {
        fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
        for (name, text) in files {
            let path = dir.join(name);
            fs::write(&path, text).with_context(|| path.display().to_string())?;
        }
        let result = dir.join(format!("{module}.json"));
        // A result left by an earlier run is not this run's.
        match fs::remove_file(&result) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| result.display().to_string());
            }
            _ => {}
        }
        let mut command = Command::new(&self.kripke);
        command
            .arg("-workers")
            .arg(&self.workers)
            .arg("-metadir")
            .arg(dir.join("states"))
            .arg("-result")
            .arg(&result)
            .arg("-config")
            .arg(dir.join(format!("{module}.cfg")))
            .arg(dir.join(format!("{module}.tla")));
        let cannot_run = || {
            format!(
                "cannot run {} (--kripke PATH or KRIPKE_BIN names the binary)",
                self.kripke.display()
            )
        };
        // With the view, kripke has the terminal: its keys, its screen. What
        // it found comes from the result file either way. Without it, kripke
        // runs in a process group of its own, so that a signal reaches it
        // once, passed on by this process.
        if self.tui {
            command.arg("-tui");
        } else {
            command
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
        }
        let child = command.spawn().with_context(cannot_run)?;
        #[cfg(unix)]
        let forwarding = crate::forward::Forwarding::start(
            child.id(),
            if self.tui {
                crate::forward::TERM
            } else {
                crate::forward::ALL
            },
        )
        .context("cannot pass signals on to kripke")?;
        let output = child.wait_with_output().with_context(cannot_run);
        #[cfg(unix)]
        if let Some(signal) = forwarding.finish() {
            return Err(Interrupted(signal).into());
        }
        let output = output?;
        let status = output.status;
        let said = if self.tui {
            String::new()
        } else {
            format!(
                ":\n{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        };
        let Ok(text) = fs::read_to_string(&result) else {
            bail!("kripke wrote no result ({status}){said}");
        };
        Found::from_result(&text)
    }
}

#[cfg(test)]
#[path = "checker_tests.rs"]
mod checker_tests;
