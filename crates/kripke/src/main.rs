//! `kripke`: a TLA+ model checker with TLC's command line.

#![forbid(unsafe_code)]

mod additions;
mod cli;
mod error;
mod fault;
mod json;
mod run;
mod transcript;
#[cfg(feature = "tui")]
mod tui;

use std::env;
use std::process::ExitCode;

use cli::Command;
use kripke_eval::set_thread_stack;

/// mimalloc rather than the system allocator: the search allocates
/// successors on worker threads and frees them on others, and with glibc's
/// malloc that cost a fifth of the run (docs/BASELINE.md).
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Exit status for a command line kripke cannot run (tlx and tla-mc use
/// the same). Runs exit with TLC's statuses (`run`).
const EXIT_USAGE: u8 = 2;

/// The stack of the thread a check runs on: the search's workers' size, so
/// that the initial predicate, evaluated on it, recurses as deep as they.
const CHECK_STACK: usize = 64 << 20;

/// TLC's status for a run that did not finish.
const EXIT_UNFINISHED: u8 = 255;

fn main() -> ExitCode {
    fault::install();
    match cli::parse(env::args_os().skip(1)) {
        Ok(Command::Help) => {
            print!("{}", cli::USAGE);
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            println!("kripke {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Command::Check(args)) => {
            let check = std::thread::Builder::new()
                .name("check".to_owned())
                .stack_size(CHECK_STACK)
                .spawn(move || {
                    // A recursion too deep for this stack is then an error
                    // of the specification's, not an overflow.
                    set_thread_stack(CHECK_STACK);
                    run::run(&args)
                });
            match check.map(std::thread::JoinHandle::join) {
                Ok(Ok(code)) => ExitCode::from(code),
                Ok(Err(_)) => ExitCode::from(EXIT_UNFINISHED),
                Err(e) => {
                    eprintln!("kripke: the check could not start: {e}");
                    ExitCode::from(EXIT_UNFINISHED)
                }
            }
        }
        Err(e) => {
            eprintln!("kripke: {e}\n\n{}", cli::USAGE);
            ExitCode::from(EXIT_USAGE)
        }
    }
}
