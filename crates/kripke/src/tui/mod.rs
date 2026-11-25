//! The terminal interface (ROADMAP U1), built with the `tui` feature and
//! shown with `-tui`: the time running, whether the state space is still
//! growing, memory and disk in use, an estimate of the time left, and the
//! result once the search ends.
//!
//! The search runs on a thread of its own and sends its events here; this
//! thread draws the view, reads the keys and samples memory and disk. TLC's
//! messages are kept, a progress line a minute as TLC prints them, for the
//! run's log (`run`).

mod app;
mod estimate;
mod format;
mod history;
mod procfs;
mod style;
mod view;

use std::io;
use std::panic;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use kripke_cfg::Config;
use kripke_check::{CheckError, Event, Options, Outcome, Progress, check};
use kripke_eval::Model;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::run::Ended;
use crate::transcript::Transcript;
use app::{App, Ending};
use procfs::CpuMeter;
use style::Palette;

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
    cpu: CpuMeter,
}

impl View {
    /// Takes over the terminal for the run in `run_dir`.
    ///
    /// # Errors
    ///
    /// The terminal's, when it cannot be put in raw mode or switched to
    /// its alternate screen; the terminal is restored first.
    pub(crate) fn open(title: String, run_dir: String) -> io::Result<Self> {
        let terminal = ratatui::try_init().inspect_err(|_| ratatui::restore())?;
        let mut app = App::new(title, run_dir, Palette::from_env());
        app.cores = thread::available_parallelism().map_or(1, usize::from);
        Ok(Self {
            terminal: Some(terminal),
            app,
            started: Instant::now(),
            disk_dir: None,
            cpu: CpuMeter::new(procfs::ticks_per_second()),
        })
    }

    /// Runs the search with the view, and returns its result and TLC's
    /// messages during it. A failure of the terminal closes the view, says
    /// so, and the search goes on.
    pub(crate) fn search(
        &mut self,
        model: &Model,
        config: &Config,
        options: Options,
        transcript: &mut Transcript,
    ) -> (Result<Outcome, CheckError>, Vec<String>) {
        let stop = Arc::new(AtomicBool::new(false));
        let options = Options {
            progress_every: REPORT_EVERY,
            stop: Some(Arc::clone(&stop)),
            ..options
        };
        self.disk_dir.clone_from(&options.metadir);
        let (tx, rx) = mpsc::channel::<Event>();
        let mut lines = Vec::new();

        let outcome = thread::scope(|scope| {
            let searching = scope.spawn(move || {
                let mut events = |event: Event| {
                    // The view gone, events have nowhere to go; the search
                    // goes on regardless.
                    let _ = tx.send(event);
                };
                check(model, config, &options, &mut events)
            });
            let mut ui = Ui {
                app: &mut self.app,
                transcript,
                lines: &mut lines,
                stop: &stop,
                disk_dir: self.disk_dir.as_ref(),
                cpu: &mut self.cpu,
                started: self.started,
            };
            let shown = match &mut self.terminal {
                Some(terminal) => view_loop(terminal, &rx, &mut ui),
                None => Ok(()),
            };
            if let Err(e) = shown {
                self.terminal = None;
                ratatui::restore();
                println!(
                    "Warning: the terminal view closed ({e}); the search goes on, and its output goes to the run's log."
                );
                while let Ok(event) = rx.recv() {
                    ui.take(&event);
                }
            }
            // A panic in the search goes on as it would without the view.
            searching.join().unwrap_or_else(|p| panic::resume_unwind(p))
        });
        (outcome, lines)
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
            return;
        };
        if let Some(dir) = &self.disk_dir {
            self.app.disk = procfs::disk_used(dir).ok();
            self.app.filesystem = procfs::filesystem(dir);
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
        let _ = finish_loop(&mut terminal, &self.app, self.started);
        ratatui::restore();
    }
}

impl Drop for View {
    fn drop(&mut self) {
        if self.terminal.take().is_some() {
            ratatui::restore();
        }
    }
}

/// What the view loop updates.
struct Ui<'a> {
    app: &'a mut App,
    transcript: &'a mut Transcript,
    lines: &'a mut Vec<String>,
    stop: &'a AtomicBool,
    disk_dir: Option<&'a PathBuf>,
    cpu: &'a mut CpuMeter,
    started: Instant,
}

impl Ui<'_> {
    /// Takes in one event: its line of TLC's, if any, and the view's state.
    fn take(&mut self, event: &Event) {
        let now = Instant::now();
        if let Some(line) = self.transcript.line(event, now, SystemTime::now()) {
            self.app.on_message(line.clone());
            self.lines.push(line);
        }
        self.app.on_event(event, now - self.started);
    }

    /// Takes in the events waiting; false once the search has ended.
    fn drain(&mut self, rx: &Receiver<Event>) -> bool {
        loop {
            match rx.try_recv() {
                Ok(event) => self.take(&event),
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    fn sample(&mut self) {
        self.app.process = procfs::process();
        self.app.machine = procfs::machine();
        self.app.disk = self.disk_dir.and_then(|d| procfs::disk_used(d).ok());
        self.app.filesystem = self.disk_dir.and_then(|d| procfs::filesystem(d));
        self.app.load = procfs::load();
        if let Some(ticks) = procfs::cpu_ticks() {
            // Kept from the reading before until two readings are apart.
            if let Some(cpu) = self.cpu.read(self.started.elapsed(), ticks) {
                self.app.cpu = Some(cpu);
            }
        }
    }

    /// Reads a key if one comes within [`FRAME`].
    fn key(&mut self) -> io::Result<()> {
        if let Some(key) = next_key()?
            && is_stop_key(&key)
            && self.app.on_stop_key(self.started.elapsed())
        {
            self.stop.store(true, Ordering::Relaxed);
        }
        Ok(())
    }
}

/// A key pressed within [`FRAME`], if any.
fn next_key() -> io::Result<Option<KeyEvent>> {
    if !event::poll(FRAME)? {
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
    rx: &Receiver<Event>,
    ui: &mut Ui<'_>,
) -> io::Result<()> {
    let mut sampled: Option<Instant> = None;
    while ui.drain(rx) {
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

/// Draws the result until `q`, Enter, Esc or Ctrl-C.
fn finish_loop(terminal: &mut DefaultTerminal, app: &App, started: Instant) -> io::Result<()> {
    let ended = started.elapsed();
    loop {
        terminal.draw(|frame| view::draw(frame, app, ended))?;
        if let Some(key) = next_key()?
            && (is_stop_key(&key) || matches!(key.code, KeyCode::Enter | KeyCode::Esc))
        {
            return Ok(());
        }
    }
}
