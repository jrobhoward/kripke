//! Memory from `/proc`, and the disk the run's directory takes. On a system
//! without `/proc` the memory readings are `None`.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

/// This process's memory, in bytes, from `/proc/self/status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Process {
    /// Resident now (`VmRSS`).
    pub resident: u64,
    /// The most resident so far (`VmHWM`).
    pub peak: u64,
}

/// The machine's memory, in bytes, from `/proc/meminfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Machine {
    /// Physical memory (`MemTotal`).
    pub total: u64,
    /// Memory available to start new work without swapping (`MemAvailable`).
    pub available: u64,
}

/// The value of a `Name:   1234 kB` line, in bytes.
fn kilobytes(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let rest = line.strip_prefix(name)?.strip_prefix(':')?;
        let mut words = rest.split_whitespace();
        let n: u64 = words.next()?.parse().ok()?;
        match words.next() {
            Some("kB") => n.checked_mul(1024),
            _ => None,
        }
    })
}

/// The process's memory from the text of `/proc/<pid>/status`.
pub fn parse_status(text: &str) -> Option<Process> {
    Some(Process {
        resident: kilobytes(text, "VmRSS")?,
        peak: kilobytes(text, "VmHWM")?,
    })
}

/// The machine's memory from the text of `/proc/meminfo`.
pub fn parse_meminfo(text: &str) -> Option<Machine> {
    Some(Machine {
        total: kilobytes(text, "MemTotal")?,
        available: kilobytes(text, "MemAvailable")?,
    })
}

/// This process's memory, or `None` where `/proc` cannot be read.
pub fn process() -> Option<Process> {
    parse_status(&fs::read_to_string("/proc/self/status").ok()?)
}

/// The machine's memory, or `None` where `/proc` cannot be read.
pub fn machine() -> Option<Machine> {
    parse_meminfo(&fs::read_to_string("/proc/meminfo").ok()?)
}

/// The bytes of the files under `dir`, as `du -sb` counts them: their
/// lengths, links not followed. A file removed during the walk (the search
/// replaces checkpoint files by renaming) is skipped.
///
/// # Errors
///
/// An error reading `dir` or a directory under it, other than its removal.
pub fn disk_used(dir: &Path) -> io::Result<u64> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    let mut total = 0u64;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let meta = match entry.metadata() {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if meta.is_dir() {
            total = total.saturating_add(disk_used(&entry.path())?);
        } else if meta.is_file() {
            total = total.saturating_add(meta.len());
        }
    }
    Ok(total)
}

#[cfg(test)]
#[path = "procfs_tests.rs"]
mod procfs_tests;
