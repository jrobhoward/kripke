//! `kripke`: a TLA+ model checker with TLC's command line.

#![forbid(unsafe_code)]

mod cli;
mod error;
mod run;
mod transcript;
#[cfg(feature = "tui")]
mod tui;

use std::env;
use std::process::ExitCode;

use cli::Command;

/// mimalloc rather than the system allocator: the search allocates
/// successors on worker threads and frees them on others, and with glibc's
/// malloc that cost a fifth of the run (docs/BASELINE.md).
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Exit status for a command line kripke cannot run (tlx and tla-mc use
/// the same). Runs exit with TLC's statuses (`run`).
const EXIT_USAGE: u8 = 2;

fn main() -> ExitCode {
    match cli::parse(env::args_os().skip(1)) {
        Ok(Command::Help) => {
            print!("{}", cli::USAGE);
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            println!("kripke {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Command::Check(args)) => ExitCode::from(run::run(&args)),
        Err(e) => {
            eprintln!("kripke: {e}\n\n{}", cli::USAGE);
            ExitCode::from(EXIT_USAGE)
        }
    }
}
