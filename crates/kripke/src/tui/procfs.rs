//! Memory, CPU and load from `/proc`, the disk the run's directory takes,
//! and the space left on its filesystem. On a system without `/proc` those
//! readings are `None`.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::time::Duration;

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
    /// Swap in use (`SwapTotal` less `SwapFree`; 0 without swap).
    pub swap_used: u64,
}

/// A filesystem's size and the space left on it, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Filesystem {
    /// Its size.
    pub total: u64,
    /// The space an unprivileged process may still use.
    pub free: u64,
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
    let swap = kilobytes(text, "SwapTotal")
        .zip(kilobytes(text, "SwapFree"))
        .map_or(0, |(total, free)| total.saturating_sub(free));
    Some(Machine {
        total: kilobytes(text, "MemTotal")?,
        available: kilobytes(text, "MemAvailable")?,
        swap_used: swap,
    })
}

/// The CPU time a process has used, user and system, in clock ticks, from
/// the text of `/proc/<pid>/stat`: its 14th and 15th fields, counted after
/// the command name, which is in parentheses and may hold spaces or
/// parentheses itself.
pub fn parse_stat(text: &str) -> Option<u64> {
    let after = &text[text.rfind(')')? + 1..];
    let mut fields = after.split_whitespace().skip(11);
    let user: u64 = fields.next()?.parse().ok()?;
    let system: u64 = fields.next()?.parse().ok()?;
    user.checked_add(system)
}

/// The load average over the last minute, from the text of
/// `/proc/loadavg`.
pub fn parse_loadavg(text: &str) -> Option<f64> {
    text.split_whitespace().next()?.parse().ok()
}

/// CPU use between readings of a process's ticks, as a percentage of one
/// core (1,600% is 16 cores busy).
#[derive(Debug, Clone, Copy)]
pub struct CpuMeter {
    ticks_per_second: u64,
    last: Option<(Duration, u64)>,
}

impl CpuMeter {
    /// A meter for a system of `ticks_per_second` clock ticks.
    pub fn new(ticks_per_second: u64) -> Self {
        Self {
            ticks_per_second,
            last: None,
        }
    }

    /// Takes the reading `ticks` at `at`; the use since the reading
    /// before, none for the first or when no time has passed.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a percentage for display; ticks far below 2^53"
    )]
    pub fn read(&mut self, at: Duration, ticks: u64) -> Option<f64> {
        let last = self.last.replace((at, ticks));
        let (then, before) = last?;
        let seconds = at.saturating_sub(then).as_secs_f64();
        if seconds <= 0.0 || self.ticks_per_second == 0 {
            return None;
        }
        let used = ticks.saturating_sub(before) as f64 / self.ticks_per_second as f64;
        Some(100.0 * used / seconds)
    }
}

/// This process's CPU time in clock ticks, or `None` where `/proc` cannot
/// be read.
pub fn cpu_ticks() -> Option<u64> {
    parse_stat(&fs::read_to_string("/proc/self/stat").ok()?)
}

/// The machine's load over the last minute, or `None` where `/proc` cannot
/// be read.
pub fn load() -> Option<f64> {
    parse_loadavg(&fs::read_to_string("/proc/loadavg").ok()?)
}

/// Clock ticks a second, the unit of `/proc`'s CPU times.
pub fn ticks_per_second() -> u64 {
    #[cfg(unix)]
    {
        rustix::param::clock_ticks_per_second()
    }
    #[cfg(not(unix))]
    {
        0
    }
}

/// The filesystem that holds `path`, or would once it is made: the space
/// of its nearest ancestor that exists, the current directory for a
/// relative path none of whose ancestors does. `None` where it cannot be
/// read.
pub fn filesystem(path: &Path) -> Option<Filesystem> {
    let existing = path
        .ancestors()
        .map(|p| {
            if p.as_os_str().is_empty() {
                Path::new(".")
            } else {
                p
            }
        })
        .find(|p| p.exists())?;
    #[cfg(unix)]
    {
        let s = rustix::fs::statvfs(existing).ok()?;
        Some(Filesystem {
            total: s.f_blocks.saturating_mul(s.f_frsize),
            free: s.f_bavail.saturating_mul(s.f_frsize),
        })
    }
    #[cfg(not(unix))]
    {
        let _ = existing;
        None
    }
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
