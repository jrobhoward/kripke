//! Signals that reach `kripke-puzzle` while its `kripke` runs, passed on to
//! it, so that `kripke` stops with it instead of running on alone; once
//! `kripke` has ended, `kripke-puzzle` ends as the signal would have ended
//! it. They are sent on with the system's `kill`, since the standard
//! library sends only SIGKILL to a child.

use std::io;
use std::process::{Command, Stdio};
use std::thread::{self, JoinHandle};

use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::{Handle, Signals};

/// SIGTERM, SIGINT and SIGHUP, for a `kripke` in a process group of its
/// own, which the terminal's signals do not reach.
pub(crate) const ALL: &[i32] = &[SIGTERM, SIGINT, SIGHUP];

/// SIGTERM alone, for a `kripke` that shares the terminal (`--tui`): the
/// terminal's SIGINT and SIGHUP reach it already, and a second would end
/// it at once rather than as a stop.
pub(crate) const TERM: &[i32] = &[SIGTERM];

/// Signals passed on to one process while it runs.
#[derive(Debug)]
pub(crate) struct Forwarding {
    handle: Handle,
    thread: JoinHandle<Option<i32>>,
}

impl Forwarding {
    /// Passes `signals` on to process `pid` until [`Forwarding::finish`].
    ///
    /// # Errors
    ///
    /// The system's, registering the handlers.
    pub(crate) fn start(pid: u32, signals: &[i32]) -> io::Result<Self> {
        let mut caught = Signals::new(signals)?;
        let handle = caught.handle();
        let thread = thread::spawn(move || {
            let mut last = None;
            for signal in caught.forever() {
                send(pid, signal);
                last = Some(signal);
            }
            last
        });
        Ok(Self { handle, thread })
    }

    /// Stops passing signals on, once the process has ended; the last one
    /// passed on, if any.
    pub(crate) fn finish(self) -> Option<i32> {
        self.handle.close();
        self.thread.join().ok().flatten()
    }
}

fn send(pid: u32, signal: i32) {
    let name = match signal {
        SIGTERM => "TERM",
        SIGINT => "INT",
        SIGHUP => "HUP",
        _ => return,
    };
    let sent = Command::new("kill")
        .args(["-s", name, &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !sent.is_ok_and(|s| s.success()) {
        eprintln!("kripke-puzzle: could not pass SIG{name} on to kripke (process {pid})");
    }
}

/// Ends this process as `signal` would have, its handler gone.
pub(crate) fn end_as(signal: i32) {
    let _ = signal_hook::low_level::emulate_default_handler(signal);
}
