//! The terminal interface (ROADMAP U1), built with the `tui` feature and
//! shown with `-tui`: the time running, whether the state space is still
//! growing, memory and disk in use, and an estimate of the time left.
//!
//! The search runs on a thread of its own and sends its events here; this
//! thread draws the view, reads the keys and samples memory and disk. TLC's
//! messages are kept, a progress line a minute as TLC prints them, and
//! printed when the view closes, so the output once the run ends is the
//! one the plain run would give.

mod app;
mod estimate;
mod format;
mod history;
mod procfs;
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
use kripke_check::{CheckError, Event, Options, Outcome, check};
use kripke_eval::Model;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, KeyCode, KeyEventKind, KeyModifiers};

use crate::transcript::Transcript;
use app::App;

/// How often the search reports to the view.
const REPORT_EVERY: Duration = Duration::from_secs(1);
/// The longest wait for a key between two draws.
const FRAME: Duration = Duration::from_millis(250);
/// How often memory and disk are read.
const SAMPLE_EVERY: Duration = Duration::from_secs(2);
/// TLC's time between progress lines.
const PROGRESS_LINE_EVERY: Duration = Duration::from_secs(60);

/// Runs the search with the terminal view, then prints TLC's messages
/// from the search.
///
/// # Errors
///
/// The search's error. A failure of the terminal closes the view and the
/// search goes on, printing TLC's messages.
pub(crate) fn search(
    model: &Model,
    config: &Config,
    options: Options,
    run_dir: String,
    title: String,
) -> Result<Outcome, CheckError> {
    let stop = Arc::new(AtomicBool::new(false));
    let options = Options {
        progress_every: REPORT_EVERY,
        stop: Some(Arc::clone(&stop)),
        ..options
    };
    let started = Instant::now();
    let mut transcript = Transcript::new(run_dir.clone(), PROGRESS_LINE_EVERY, started);
    let mut app = App::new(title, run_dir);
    let disk_dir = options.metadir.clone();
    let (tx, rx) = mpsc::channel::<Event>();

    thread::scope(|scope| {
        let searching = scope.spawn(move || {
            let mut events = |event: Event| {
                // The view gone, events have nowhere to go; the search
                // goes on regardless.
                let _ = tx.send(event);
            };
            check(model, config, &options, &mut events)
        });

        let mut lines = Vec::new();
        let shown = ratatui::try_init().and_then(|mut terminal| {
            let looped = view_loop(
                &mut terminal,
                &rx,
                &mut Ui {
                    app: &mut app,
                    transcript: &mut transcript,
                    lines: &mut lines,
                    stop: &stop,
                    disk_dir: disk_dir.as_ref(),
                    started,
                },
            );
            ratatui::restore();
            looped
        });
        for line in &lines {
            println!("{line}");
        }
        if let Err(e) = shown {
            println!("Warning: the terminal view closed ({e}); printing TLC's messages instead.");
            for event in &rx {
                if let Some(line) = transcript.line(&event, Instant::now(), SystemTime::now()) {
                    println!("{line}");
                }
            }
        }
        // A panic in the search goes on as it would without the view.
        searching.join().unwrap_or_else(|p| panic::resume_unwind(p))
    })
}

/// What the view loop updates.
struct Ui<'a> {
    app: &'a mut App,
    transcript: &'a mut Transcript,
    lines: &'a mut Vec<String>,
    stop: &'a AtomicBool,
    disk_dir: Option<&'a PathBuf>,
    started: Instant,
}

impl Ui<'_> {
    /// Takes in the events waiting; false once the search has ended.
    fn drain(&mut self, rx: &Receiver<Event>) -> bool {
        loop {
            match rx.try_recv() {
                Ok(event) => {
                    let now = Instant::now();
                    if let Some(line) = self.transcript.line(&event, now, SystemTime::now()) {
                        self.app.on_message(line.clone());
                        self.lines.push(line);
                    }
                    self.app.on_event(&event, now - self.started);
                }
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    fn sample(&mut self) {
        self.app.process = procfs::process();
        self.app.machine = procfs::machine();
        self.app.disk = self.disk_dir.and_then(|d| procfs::disk_used(d).ok());
    }

    /// Reads a key if one comes within [`FRAME`].
    fn key(&mut self) -> io::Result<()> {
        if !event::poll(FRAME)? {
            return Ok(());
        }
        if let event::Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            let ctrl_c =
                key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL);
            if (key.code == KeyCode::Char('q') || ctrl_c)
                && self.app.on_stop_key(self.started.elapsed())
            {
                self.stop.store(true, Ordering::Relaxed);
            }
        }
        Ok(())
    }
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
