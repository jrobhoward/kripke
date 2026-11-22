//! `kripke`: a TLA+ model checker with TLC's command line.

#![forbid(unsafe_code)]

mod cli;
mod error;

use std::env;
use std::process::ExitCode;

use cli::Command;

/// Exit status for a command line kripke cannot run (tlx and tla-mc use
/// the same). The verdict statuses follow TLC's from ROADMAP K1.
const EXIT_USAGE: u8 = 2;

/// Exit status for a run kripke cannot carry out; TLC's for a system error.
const EXIT_SYSTEM: u8 = 255;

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
        Ok(Command::Check(args)) => {
            eprintln!(
                "kripke: cannot check {}: model checking is not implemented yet (docs/ROADMAP.md, phase 1)",
                args.spec.display()
            );
            ExitCode::from(EXIT_SYSTEM)
        }
        Err(e) => {
            eprintln!("kripke: {e}\n\n{}", cli::USAGE);
            ExitCode::from(EXIT_USAGE)
        }
    }
}
