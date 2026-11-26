//! The terminal interface (DESIGN.md, "TLC's command line, TLC's output,
//! and a JSON result"), built with the `tui` feature and
//! shown with `-tui`: the time running, the states found per level, the
//! pace and the queue, memory and disk in use, and the result once the
//! search ends.
//!
//! The search runs on a thread of its own and sends its events here; this
//! thread draws the view, reads the keys and samples memory and disk. TLC's
//! messages are kept, a progress line a minute as TLC prints them, for the
//! run's log (`run`).

mod app;
mod format;
mod history;
mod input;
mod signals;
mod style;
mod system;
mod view;

use std::io;
use std::mem;
use std::panic;
use std::path::PathBuf;
use std::process;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use kripke_cfg::Config;
use kripke_check::{CheckError, Event, Options, Outcome, Progress, check};
use kripke_eval::Model;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::run::{Ended, say};
use crate::transcript::Transcript;
use app::{App, Ending};
use input::Input;
use signals::Signals;
use style::Palette;
use system::Sampler;

/// How often the search reports to the view.
const REPORT_EVERY: Duration = Duration::from_secs(1);
/// The longest wait for a key between two draws.
const FRAME: Duration = Duration::from_millis(250);
/// How often memory and disk are read.
const SAMPLE_EVERY: Duration = Duration::from_secs(2);

/// The terminal view, open from [`View::open`] until [`View::finish`] or
/// until dropped; either gives the terminal back as it was.
#[derive(Debug)]
pub(crate) struct View {
    terminal: Option<DefaultTerminal>,
    app: App,
    started: Instant,
    disk_dir: Option<PathBuf>,
    sampler: Sampler,
    signals: Signals,
    input: Input,
}

/// Gives the terminal back and exits after a second signal: the search
/// does not finish its batch, and the run's log is not written.
fn forced_exit(hung_up: bool) -> ! {
    restore();
    if !hung_up {
        say(
            "kripke: a second signal ended the run at once; the search did not finish and its output was not written.",
        );
    }
    process::exit(signals::FORCED_EXIT)
}

/// Gives the terminal back, ignoring a failure: there is nothing more to do
/// about one, and after a hangup there is no terminal to say it on
/// (`ratatui::restore` says it with `eprintln!`, which would panic).
fn restore() {
    let _ = ratatui::try_restore();
}

/// Lets go of the terminal, after [`restore`]. ratatui's `Drop` shows the
/// cursor and says with `eprintln!` when it cannot, which panics when
/// stderr is a terminal that has gone; so the cursor is shown here, and
/// when that fails the terminal is let go of without its `Drop` (a few
/// kilobytes of buffers, once).
fn release(mut terminal: DefaultTerminal) {
    if terminal.show_cursor().is_err() {
        mem::forget(terminal);
    }
}

impl View {
    /// Takes over the terminal for the run in `run_dir`.
    ///
    /// # Errors
    ///
    /// The system's, when the signal handlers cannot be installed or the
    /// terminal opened for reading; the terminal's, when it cannot be put in
    /// raw mode or switched to its alternate screen (it is restored first).
    pub(crate) fn open(title: String, run_dir: String) -> io::Result<Self> {
        let input = Input::open()?;
        let signals = Signals::install()?;
        let terminal = ratatui::try_init().inspect_err(|_| {
            restore();
            signals.close();
        })?;
        let mut app = App::new(title, run_dir, Palette::from_env());
        app.cores = thread::available_parallelism().map_or(1, usize::from);
        Ok(Self {
            terminal: Some(terminal),
            app,
            started: Instant::now(),
            disk_dir: None,
            sampler: Sampler::new(),
            signals,
            input,
        })
    }

    /// Runs the search with the view, and returns its result, TLC's
    /// messages during it (each also given to `log` as it comes), and when
    /// it ended: taken on the search's thread, since the view notices the
    /// end only at its next frame. A failure of the terminal, a hangup
    /// included, closes the view and stops the search as `q` does: at its
    /// next batch, with a checkpoint when checkpoints are on.
    pub(crate) fn search(
        &mut self,
        model: &Model,
        config: &Config,
        options: Options,
        transcript: &mut Transcript,
        log: &mut dyn FnMut(&str),
    ) -> (Result<Outcome, CheckError>, Vec<String>, Instant) {
        let stop = Arc::new(AtomicBool::new(false));
        let options = Options {
            progress_every: REPORT_EVERY,
            stop: Some(Arc::clone(&stop)),
            ..options
        };
        self.disk_dir.clone_from(&options.metadir);
        let (tx, rx) = mpsc::channel::<Msg>();
        let mut lines = Vec::new();
        // `Print`'s lines, and the checker's notes, to the view and the
        // log rather than over the view, in order with the events.
        let out_tx = std::sync::Mutex::new(tx.clone());
        kripke_eval::output::set_sink(Some(Arc::new(move |line: &str| {
            if let Ok(tx) = out_tx.lock() {
                let _ = tx.send(Msg::Line(line.to_owned()));
            }
        })));

        let (outcome, ended) = thread::scope(|scope| {
            let searching = scope.spawn(move || {
                let mut events = |event: Event| {
                    // The view gone, events have nowhere to go; the search
                    // goes on regardless.
                    let _ = tx.send(Msg::Event(event, Instant::now()));
                };
                // The sink's sender dropped when the search ends, a panic
                // too, so that the view sees the end.
                let _sink = SinkGuard;
                let outcome = check(model, config, &options, &mut events);
                (outcome, Instant::now())
            });
            let mut ui = Ui {
                app: &mut self.app,
                transcript,
                lines: &mut lines,
                log,
                stop: &stop,
                disk_dir: self.disk_dir.as_ref(),
                sampler: &mut self.sampler,
                signals: &self.signals,
                input: &self.input,
                started: self.started,
            };
            let shown = match &mut self.terminal {
                Some(terminal) => view_loop(terminal, &rx, &mut ui),
                None => Ok(()),
            };
            if let Err(e) = shown {
                restore();
                if let Some(terminal) = self.terminal.take() {
                    release(terminal);
                }
                // The view's terminal gone, or failing, the run has no one
                // to show it to: it ends as a stop ends it, with its log.
                ui.stop.store(true, Ordering::Relaxed);
                if !ui.signals.hung_up() {
                    say(&format!(
                        "Warning: the terminal view closed ({e}); the search stops at its next batch, and its output goes to the run's log."
                    ));
                }
                ui.without_view(&rx);
            }
            // A panic in the search goes on as it would without the view.
            searching.join().unwrap_or_else(|p| panic::resume_unwind(p))
        });
        (outcome, lines, ended)
    }

    /// Shows the result, with the outcome's counts in `last`, until a
    /// closing key, then gives the terminal back.
    pub(crate) fn finish(
        mut self,
        summary: Vec<String>,
        log: String,
        last: Option<Progress>,
        ended: Ended,
    ) {
        let Some(mut terminal) = self.terminal.take() else {
            self.signals.close();
            return;
        };
        // Hung up, there is no terminal to draw on; stopped by a signal,
        // whoever sent it wants the run to end, not to wait for a key.
        if self.signals.hung_up() || self.signals.stop_asked() {
            restore();
            release(terminal);
            self.signals.close();
            return;
        }
        if let Some(dir) = &self.disk_dir {
            self.app.disk = system::disk_used(dir).ok();
            self.app.filesystem = system::filesystem(dir);
        }
        self.app.finish(
            Ending {
                summary,
                log,
                ended,
            },
            last,
            self.started.elapsed(),
        );
        // An error drawing or reading keys ends the wait: the summary is
        // printed when the view closes either way.
        let _ = finish_loop(
            &mut terminal,
            &self.app,
            self.started,
            &self.signals,
            &self.input,
        );
        restore();
        release(terminal);
        self.signals.close();
    }
}

impl Drop for View {
    fn drop(&mut self) {
        if let Some(terminal) = self.terminal.take() {
            restore();
            release(terminal);
        }
        self.signals.close();
    }
}

/// Clears the output sink when dropped.
struct SinkGuard;

impl Drop for SinkGuard {
    fn drop(&mut self) {
        kripke_eval::output::set_sink(None);
    }
}

/// What the search sends the view: its events, and the lines the
/// specification prints (`Print`) or the checker notes.
enum Msg {
    /// An event of the search, with when it was sent: the view takes
    /// events in a frame at a time, and levels may end many to a frame.
    Event(Event, Instant),
    Line(String),
}

/// What the view loop updates.
struct Ui<'a> {
    app: &'a mut App,
    transcript: &'a mut Transcript,
    lines: &'a mut Vec<String>,
    log: &'a mut dyn FnMut(&str),
    stop: &'a AtomicBool,
    disk_dir: Option<&'a PathBuf>,
    sampler: &'a mut Sampler,
    signals: &'a Signals,
    input: &'a Input,
    started: Instant,
}

impl Ui<'_> {
    /// Acts on a signal: asks the search to stop, once. An error when the
    /// terminal has hung up, which closes the view.
    fn on_signals(&mut self) -> io::Result<()> {
        if self.signals.forced() {
            forced_exit(self.signals.hung_up());
        }
        if self.signals.stop_asked() && !self.app.stopping {
            self.stop.store(true, Ordering::Relaxed);
            self.app.on_signal();
        }
        if self.signals.hung_up() {
            return Err(io::Error::other("the terminal hung up"));
        }
        Ok(())
    }

    /// Takes in the rest of the search's events with the view closed,
    /// still stopping it on a signal.
    fn without_view(&mut self, rx: &Receiver<Msg>) {
        loop {
            match rx.recv_timeout(FRAME) {
                Ok(event) => self.take(&event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.signals.forced() {
                forced_exit(self.signals.hung_up());
            }
            if self.signals.stop_asked() {
                self.stop.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Takes in one event: its line of TLC's, if any, and the view's state;
    /// or a line printed, as one of TLC's messages.
    fn take(&mut self, msg: &Msg) {
        let (event, now) = match msg {
            Msg::Line(line) => {
                (self.log)(line);
                self.app.on_message(line.clone());
                self.lines.push(line.clone());
                return;
            }
            Msg::Event(event, sent) => (event, *sent),
        };
        if let Some(line) = self.transcript.line(event, now, SystemTime::now()) {
            (self.log)(&line);
            self.app.on_message(line.clone());
            self.lines.push(line);
        }
        self.app.on_event(event, now - self.started);
    }

    /// Takes in the events waiting; false once the search has ended.
    fn drain(&mut self, rx: &Receiver<Msg>) -> bool {
        loop {
            match rx.try_recv() {
                Ok(event) => self.take(&event),
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    fn sample(&mut self) {
        let readings = self.sampler.sample();
        self.app.process = readings.process;
        self.app.machine = readings.machine;
        self.app.load = readings.load;
        // Kept from the sample before until two samples are apart.
        if readings.cpu.is_some() {
            self.app.cpu = readings.cpu;
        }
        self.app.disk = self.disk_dir.and_then(|d| system::disk_used(d).ok());
        self.app.filesystem = self.disk_dir.and_then(|d| system::filesystem(d));
    }

    /// Reads a key if one comes within [`FRAME`].
    fn key(&mut self) -> io::Result<()> {
        if let Some(key) = next_key(self.input)?
            && is_stop_key(&key)
            && self.app.on_stop_key(self.started.elapsed())
        {
            self.stop.store(true, Ordering::Relaxed);
        }
        Ok(())
    }
}

/// A key pressed within [`FRAME`], if any; an error once the terminal has
/// hung up. crossterm reads only once [`Input`] says there is something
/// to read.
fn next_key(input: &Input) -> io::Result<Option<KeyEvent>> {
    if !input.wait(FRAME)? || !event::poll(Duration::ZERO)? {
        return Ok(None);
    }
    Ok(match event::read()? {
        event::Event::Key(key) if key.kind == KeyEventKind::Press => Some(key),
        _ => None,
    })
}

/// `q` or Ctrl-C.
fn is_stop_key(key: &KeyEvent) -> bool {
    key.code == KeyCode::Char('q')
        || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
}

/// Draws the view until the search ends.
fn view_loop(
    terminal: &mut DefaultTerminal,
    rx: &Receiver<Msg>,
    ui: &mut Ui<'_>,
) -> io::Result<()> {
    let mut sampled: Option<Instant> = None;
    while ui.drain(rx) {
        ui.on_signals()?;
        if sampled.is_none_or(|t| t.elapsed() >= SAMPLE_EVERY) {
            ui.sample();
            sampled = Some(Instant::now());
        }
        let now = ui.started.elapsed();
        ui.app.tick(now);
        terminal.draw(|frame| view::draw(frame, ui.app, now))?;
        ui.key()?;
    }
    Ok(())
}

/// Draws the result until `q`, Enter, Esc, Ctrl-C or a signal.
fn finish_loop(
    terminal: &mut DefaultTerminal,
    app: &App,
    started: Instant,
    signals: &Signals,
    input: &Input,
) -> io::Result<()> {
    let ended = started.elapsed();
    loop {
        if signals.stop_asked() || signals.hung_up() {
            return Ok(());
        }
        terminal.draw(|frame| view::draw(frame, app, ended))?;
        if let Some(key) = next_key(input)?
            && (is_stop_key(&key) || matches!(key.code, KeyCode::Enter | KeyCode::Esc))
        {
            return Ok(());
        }
    }
}
