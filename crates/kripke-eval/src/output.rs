//! Where TLA+'s `Print` and `PrintT` write, and the checker's own notes
//! during a search: stdout (stderr for a note), or a sink a caller sets,
//! as the terminal view does so that nothing draws over it.

use std::sync::{Arc, RwLock};

/// A line's destination; called from any worker.
pub type Sink = Arc<dyn Fn(&str) + Send + Sync>;

static SINK: RwLock<Option<Sink>> = RwLock::new(None);

/// Sends what is printed from now on to `sink`, or back to stdout.
pub fn set_sink(sink: Option<Sink>) {
    if let Ok(mut s) = SINK.write() {
        *s = sink;
    }
}

fn current() -> Option<Sink> {
    SINK.read().ok().and_then(|s| s.clone())
}

/// A line of `Print` or `PrintT`.
pub fn print(line: &str) {
    match current() {
        Some(sink) => sink(line),
        None => println!("{line}"),
    }
}

/// A note of the checker's during the search, on stderr without a sink.
pub fn note(line: &str) {
    match current() {
        Some(sink) => sink(line),
        None => eprintln!("{line}"),
    }
}
