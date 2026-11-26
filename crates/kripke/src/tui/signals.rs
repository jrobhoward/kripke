//! SIGTERM, SIGINT and SIGHUP while the view holds the terminal.
//!
//! The signals are counted on a thread of their own. The first asks the
//! search to stop at its next batch, as `q` twice does, so the run ends
//! with its log and summary; SIGHUP also says the terminal is gone, so the
//! view closes without drawing again. The second asks the view to give
//! the terminal back and exit at once, for a run stuck in a long
//! checkpoint; a third exits from that thread, in case the view's is stuck
//! too. The view looks for a signal at every frame; if it has not taken
//! the first in within [`GRACE`], it is stuck (a read of a terminal that
//! has gone, inside crossterm), and that thread exits at once too, so that
//! one SIGTERM ends the run whatever the view is doing. Once the view has
//! closed, each signal has its default action again: handlers stay
//! installed, since removing them would leave the signals ignored rather
//! than restore the default.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The exit status after a second signal.
pub const FORCED_EXIT: i32 = 1;

/// How long the view has to take a signal in before it is taken as stuck:
/// many frames.
// The signals are Unix's; elsewhere only the tests use it.
#[cfg_attr(not(unix), allow(dead_code))]
pub const GRACE: Duration = Duration::from_secs(5);

/// The signals received while the view is open.
#[derive(Debug, Default)]
pub struct Signals {
    stop: Arc<AtomicBool>,
    force: Arc<AtomicBool>,
    hangup: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    heard: Arc<AtomicBool>,
}

impl Signals {
    /// Installs the handlers and starts the thread that counts signals.
    ///
    /// # Errors
    ///
    /// The system's, when a handler cannot be installed or the thread
    /// started.
    pub fn install() -> io::Result<Self> {
        let signals = Self::default();
        #[cfg(unix)]
        {
            use std::process;
            use std::thread;

            use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
            use signal_hook::flag;
            use signal_hook::iterator::Signals as Incoming;

            // Installed first, so it runs first: the default action once
            // the view has closed.
            for signal in [SIGTERM, SIGINT, SIGHUP] {
                flag::register_conditional_default(signal, Arc::clone(&signals.closed))?;
            }
            let mut incoming = Incoming::new([SIGTERM, SIGINT, SIGHUP])?;
            let (stop, force, hangup) = (
                Arc::clone(&signals.stop),
                Arc::clone(&signals.force),
                Arc::clone(&signals.hangup),
            );
            let (closed, heard) = (Arc::clone(&signals.closed), Arc::clone(&signals.heard));
            thread::Builder::new()
                .name("kripke-signals".to_owned())
                .spawn(move || {
                    for (count, signal) in incoming.forever().enumerate() {
                        if signal == SIGHUP {
                            hangup.store(true, Ordering::Relaxed);
                        }
                        match count {
                            0 => {
                                stop.store(true, Ordering::Relaxed);
                                if !taken_in(&heard, &closed, GRACE) {
                                    let _ = ratatui::try_restore();
                                    process::exit(FORCED_EXIT);
                                }
                            }
                            1 => force.store(true, Ordering::Relaxed),
                            _ => process::exit(FORCED_EXIT),
                        }
                    }
                })?;
        }
        Ok(signals)
    }

    /// Whether a signal has asked the search to stop; once it has, the
    /// signal counts as taken in.
    pub fn stop_asked(&self) -> bool {
        let asked = self.stop.load(Ordering::Relaxed);
        if asked {
            self.heard.store(true, Ordering::Relaxed);
        }
        asked
    }

    /// Whether a second signal has asked kripke to exit at once.
    pub fn forced(&self) -> bool {
        self.force.load(Ordering::Relaxed)
    }

    /// Whether the terminal has hung up.
    pub fn hung_up(&self) -> bool {
        self.hangup.load(Ordering::Relaxed)
    }

    /// The view has closed: signals act as they would without it.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
    }
}

/// Waits up to `grace` for the view to take a signal in (`heard`) or to
/// close; false if it does neither.
#[cfg_attr(not(unix), allow(dead_code))]
fn taken_in(heard: &AtomicBool, closed: &AtomicBool, grace: Duration) -> bool {
    let start = Instant::now();
    loop {
        if heard.load(Ordering::Relaxed) || closed.load(Ordering::Relaxed) {
            return true;
        }
        if start.elapsed() >= grace {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
#[path = "signals_tests.rs"]
mod signals_tests;
