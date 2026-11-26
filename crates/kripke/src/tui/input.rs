//! The terminal's input, watched for the view.
//!
//! crossterm 0.29 reads the terminal again and again, without returning,
//! once a read gives no bytes or an error other than "would block", which
//! is what a terminal that has hung up gives (its other side closed): the
//! view would spin there, deaf to signals. So the view asks the system
//! first whether there is something to read, takes a hangup as an error,
//! and lets crossterm read only then.

use std::io;
use std::time::Duration;

/// Where the view's keys come from: what crossterm reads.
#[derive(Debug)]
pub struct Input {
    #[cfg(unix)]
    fd: Fd,
}

/// The terminal crossterm reads.
#[cfg(unix)]
#[derive(Debug)]
enum Fd {
    /// Standard input, when it is a terminal.
    Stdin(io::Stdin),
    /// Otherwise the process's terminal, `/dev/tty`.
    Own(std::os::fd::OwnedFd),
}

impl Input {
    /// The terminal crossterm will read, as crossterm chooses it.
    ///
    /// # Errors
    ///
    /// The system's, when standard input is not a terminal and `/dev/tty`
    /// cannot be opened.
    pub fn open() -> io::Result<Self> {
        #[cfg(unix)]
        {
            use std::fs::File;
            use std::io::IsTerminal;

            let stdin = io::stdin();
            let fd = if stdin.is_terminal() {
                Fd::Stdin(stdin)
            } else {
                Fd::Own(File::open("/dev/tty")?.into())
            };
            Ok(Self { fd })
        }
        #[cfg(not(unix))]
        Ok(Self {})
    }

    /// Input read from `fd`, for tests.
    #[cfg(all(unix, test))]
    fn of(fd: std::os::fd::OwnedFd) -> Self {
        Self { fd: Fd::Own(fd) }
    }

    /// Whether there is something to read within `timeout`; false when a
    /// signal comes first, so that the view looks at it.
    ///
    /// # Errors
    ///
    /// When the terminal has hung up, or the system cannot wait on it.
    pub fn wait(&self, timeout: Duration) -> io::Result<bool> {
        #[cfg(unix)]
        {
            use rustix::event::{PollFd, PollFlags, Timespec, poll};
            use rustix::io::Errno;

            let timeout = Timespec::try_from(timeout).map_err(io::Error::other)?;
            let mut fds = match &self.fd {
                Fd::Stdin(stdin) => [PollFd::new(stdin, PollFlags::IN)],
                Fd::Own(fd) => [PollFd::new(fd, PollFlags::IN)],
            };
            match poll(&mut fds, Some(&timeout)) {
                Ok(_) => {}
                Err(Errno::INTR) => return Ok(false),
                Err(e) => return Err(e.into()),
            }
            let got = fds[0].revents();
            if got.intersects(PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL) {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "the terminal hung up",
                ));
            }
            Ok(got.contains(PollFlags::IN))
        }
        #[cfg(not(unix))]
        ratatui::crossterm::event::poll(timeout)
    }
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod input_tests;
