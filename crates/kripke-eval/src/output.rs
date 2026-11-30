//! Where TLA+'s `Print` and `PrintT` write, and the checker's own notes
//! during a search: stdout (stderr for a note), or a sink a caller sets,
//! as the terminal view does so that nothing draws over it; `Print` and
//! `PrintT` alone to a file of the user's (TLC's `-userFile`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// A line's destination; called from any worker.
pub type Sink = Arc<dyn Fn(&str) + Send + Sync>;

static SINK: RwLock<Option<Sink>> = RwLock::new(None);

static USER: RwLock<Option<Sink>> = RwLock::new(None);

/// Sends `Print` and `PrintT` from now on to `sink` alone (TLC's
/// `-userFile`), or back to where the checker's notes go.
pub fn set_user_sink(sink: Option<Sink>) {
    if let Ok(mut s) = USER.write() {
        *s = sink;
    }
}

/// Whether `Print` and `PrintT` go to the user's sink: a trace's rebuild
/// then sends its output there too, rather than among the trace's lines.
#[must_use]
pub fn to_user_sink() -> bool {
    USER.read().is_ok_and(|s| s.is_some())
}

/// Sends what is printed from now on to `sink`, or back to stdout.
pub fn set_sink(sink: Option<Sink>) {
    if let Ok(mut s) = SINK.write() {
        *s = sink;
    }
}

thread_local! {
    /// The lines this thread's `Print` keeps instead of printing, while
    /// [`captured`] runs.
    static CAPTURE: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// Runs `f`, keeping the lines `Print` and `PrintT` give on this thread
/// rather than printing them, so that a caller prints them where TLC
/// does (a trace's rebuild prints each state's output before the state).
pub fn captured<R>(f: impl FnOnce() -> R) -> (R, Vec<String>) {
    let outer = CAPTURE.with(|c| c.replace(Some(Vec::new())));
    let result = f();
    let lines = CAPTURE.with(|c| c.replace(outer)).unwrap_or_default();
    (result, lines)
}

fn current() -> Option<Sink> {
    SINK.read().ok().and_then(|s| s.clone())
}

/// A line of `Print` or `PrintT`.
pub fn print(line: &str) {
    let kept = CAPTURE.with(|c| {
        c.borrow_mut()
            .as_mut()
            .map(|lines| lines.push(line.to_owned()))
            .is_some()
    });
    if kept {
        return;
    }
    if let Some(user) = USER.read().ok().and_then(|s| s.clone()) {
        user(line);
        return;
    }
    match current() {
        Some(sink) => sink(line),
        None => println!("{line}"),
    }
}

/// Lines of `Print` kept by [`captured`], printed now.
pub fn print_all(lines: &[String]) {
    for line in lines {
        print(line);
    }
}

/// A note of the checker's during the search, on stderr without a sink.
pub fn note(line: &str) {
    match current() {
        Some(sink) => sink(line),
        None => eprintln!("{line}"),
    }
}

/// Whether TLC's warnings are printed (not under `-nowarning`).
static WARN: AtomicBool = AtomicBool::new(true);

/// Whether TLC's hint to turn warnings off has been printed, after the
/// run's first warning.
static HINTED: AtomicBool = AtomicBool::new(false);

/// The warnings printed so far: TLC prints each once.
static PRINTED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Prints TLC's warnings from now on, or none (`-nowarning`).
pub fn set_warnings(on: bool) {
    WARN.store(on, Ordering::Relaxed);
}

/// Records that the hint after the run's first warning was printed, by
/// whoever printed that warning.
pub fn hinted() {
    HINTED.store(true, Ordering::Relaxed);
}

/// A warning met while evaluating, as TLC's `MP.printWarning` prints it:
/// once for each line printed, on stdout (not the user's file), TLC's hint
/// after the run's first warning, none under `-nowarning`.
pub fn warning(text: &str) {
    if !WARN.load(Ordering::Relaxed) {
        return;
    }
    // TLC keeps the message printed, the hint with it: the run's first
    // warning, met again, is printed once more without the hint.
    let mut line = format!("Warning: {text}");
    let first = !HINTED.load(Ordering::Relaxed);
    if first {
        line.push_str("\n(Use the -nowarning option to disable this warning.)");
    }
    let new = PRINTED
        .lock()
        .map(|mut printed| {
            printed
                .get_or_insert_with(HashSet::new)
                .insert(line.clone())
        })
        .unwrap_or(false);
    if !new {
        return;
    }
    if first {
        HINTED.store(true, Ordering::Relaxed);
    }
    match current() {
        Some(sink) => sink(&line),
        None => println!("{line}"),
    }
}
