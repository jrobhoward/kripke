//! What kripke says when it panics: a fault of its own, never the
//! specification's, whose errors are results. Rust's message says where;
//! this adds what to send and where to send it.
//!
//! The view's terminal is restored before any of it is printed: ratatui's
//! own hook, set when the view opens, restores the terminal and then calls
//! the hook set here.

use std::io::{self, Write};
use std::panic;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the report has been printed: several workers may panic at once,
/// and one report is enough.
static REPORTED: AtomicBool = AtomicBool::new(false);

/// Adds [`report`], or [`out_of_memory`], to what Rust prints when a
/// thread panics.
pub(crate) fn install() {
    let rust = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        rust(info);
        if !REPORTED.swap(true, Ordering::SeqCst) {
            let payload = info.payload();
            let said = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str));
            let text = if said == Some(ARENA_FULL) {
                out_of_memory()
            } else {
                report(env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_REPOSITORY"))
            };
            // Nothing to do about a stderr that has gone, and a panic here
            // would end the process without the checkpoint's files closed.
            let _ = writeln!(io::stderr(), "{text}");
        }
    }));
}

/// What bumpalo's arenas say when the system has no more memory for them.
const ARENA_FULL: &str = "out of memory";

/// What follows Rust's message: that the fault is kripke's, what a report
/// of it holds, where it goes, and that the run's checkpoint is still
/// there.
pub(crate) fn report(version: &str, repository: &str) -> String {
    format!(
        "\nkripke {version} stopped on a fault of its own, not on an error of the specification.\n\
         Please report it at {repository}/issues with the lines above, the command line,\n\
         and the specification and its configuration if they can be shared.\n\
         {CHECKPOINT}"
    )
}

/// What follows Rust's message when an arena could not grow: no fault of
/// kripke's to report, and the likely cause.
pub(crate) fn out_of_memory() -> String {
    format!(
        "\nkripke ran out of memory while making a value. A set or a function that the\n\
         specification has it list whole is the usual cause.\n\
         {CHECKPOINT}"
    )
}

/// The last line of either.
const CHECKPOINT: &str =
    "A checkpoint the run wrote before this is still in its directory: -recover goes on from it.";

#[cfg(test)]
#[path = "fault_tests.rs"]
mod fault_tests;
