//! What the view reads of the process and the machine. Memory, swap, CPU
//! and load come from sysinfo on Linux, macOS and Windows; the peak of the
//! process's resident memory from `/proc` on Linux, the most seen in a
//! sample elsewhere (sysinfo has no peak). The disk the run's directory
//! takes is a walk of it; the space left on its filesystem comes from
//! `statvfs` on Unix and from sysinfo's disks on Windows. A reading a
//! platform does not give is `None`.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// This process's memory, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Process {
    /// Resident now.
    pub resident: u64,
    /// The most resident so far.
    pub peak: u64,
}

/// The machine's memory, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Machine {
    /// Physical memory.
    pub total: u64,
    /// Memory available to start new work without swapping.
    pub available: u64,
    /// Swap in use (0 without swap).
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

/// One sample of the process and the machine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Readings {
    /// This process's memory.
    pub process: Option<Process>,
    /// The machine's memory.
    pub machine: Option<Machine>,
    /// This process's CPU use since the sample before, as a percentage of
    /// one core (1,600% is 16 cores busy); none in the first sample.
    pub cpu: Option<f64>,
    /// The machine's load over the last minute; none on Windows, which has
    /// no load average.
    pub load: Option<f64>,
}

/// Samples the process and the machine.
#[derive(Debug)]
pub struct Sampler {
    system: Option<System>,
    pid: Option<Pid>,
    sampled: bool,
    peak: u64,
}

impl Sampler {
    /// A sampler of this process; it reads nothing where sysinfo cannot.
    pub fn new() -> Self {
        Self {
            system: System::new().ok(),
            pid: sysinfo::get_current_pid().ok(),
            sampled: false,
            peak: 0,
        }
    }

    /// Reads the process and the machine.
    pub fn sample(&mut self) -> Readings {
        let mut readings = Readings {
            process: None,
            machine: None,
            cpu: None,
            load: load(),
        };
        let Some(system) = &mut self.system else {
            return readings;
        };
        system.refresh_memory();
        if system.total_memory() > 0 {
            readings.machine = Some(Machine {
                total: system.total_memory(),
                available: system.available_memory(),
                swap_used: system.used_swap(),
            });
        }
        if let Some(pid) = self.pid {
            system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid]),
                false,
                ProcessRefreshKind::nothing().with_memory().with_cpu(),
            );
            if let Some(p) = system.process(pid) {
                let resident = p.memory();
                self.peak = self.peak.max(resident).max(peak_resident().unwrap_or(0));
                readings.process = Some(Process {
                    resident,
                    peak: self.peak,
                });
                // CPU use is a difference: the first refresh has none.
                readings.cpu = self.sampled.then(|| f64::from(p.cpu_usage()));
            }
        }
        self.sampled = true;
        readings
    }
}

/// The machine's load over the last minute.
fn load() -> Option<f64> {
    if cfg!(windows) {
        return None;
    }
    System::load_average().ok().map(|l| l.one)
}

/// The process's peak resident memory, from `/proc/self/status` on Linux.
fn peak_resident() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        parse_status(&fs::read_to_string("/proc/self/status").ok()?).map(|p| p.peak)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// The value of a `Name:   1234 kB` line, in bytes.
#[cfg(any(target_os = "linux", test))]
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

/// The process's memory from the text of `/proc/<pid>/status`: `VmRSS`
/// and `VmHWM`.
#[cfg(any(target_os = "linux", test))]
pub fn parse_status(text: &str) -> Option<Process> {
    Some(Process {
        resident: kilobytes(text, "VmRSS")?,
        peak: kilobytes(text, "VmHWM")?,
    })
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
    #[cfg(windows)]
    {
        // Made absolute, not canonical: `canonicalize` gives a verbatim
        // path (`\\?\C:\...`), which no disk's mount point (`C:\`)
        // is a prefix of.
        let full = std::path::absolute(existing).ok()?;
        let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
        holding(
            &full,
            disks
                .iter()
                .map(|d| (d.mount_point(), d.total_space(), d.available_space())),
        )
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = existing;
        None
    }
}

/// The filesystem, among `(mount point, size, free)`, that holds `path`:
/// the one whose mount point is the longest ancestor of it.
#[cfg(any(windows, test))]
pub fn holding<'a>(
    path: &Path,
    mounts: impl Iterator<Item = (&'a Path, u64, u64)>,
) -> Option<Filesystem> {
    mounts
        .filter(|(mount, _, _)| path.starts_with(mount))
        .max_by_key(|(mount, _, _)| mount.components().count())
        .map(|(_, total, free)| Filesystem { total, free })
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
#[path = "system_tests.rs"]
mod system_tests;
