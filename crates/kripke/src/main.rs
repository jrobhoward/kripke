//! `kripke`: a TLA+ model checker with TLC's command line.

#![forbid(unsafe_code)]

mod cli;
mod error;
mod run;

use std::env;
use std::process::ExitCode;

use cli::Command;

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
