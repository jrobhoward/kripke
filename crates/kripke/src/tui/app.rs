//! What the terminal view shows, updated from the search's events, TLC's
//! messages, the keys pressed and readings of memory and disk. Times are
//! durations since the view started.

use std::collections::VecDeque;
use std::time::Duration;

use kripke_check::{Event, Progress, SimProgress};

use super::estimate::{Estimate, estimate};
use super::history::{History, Sample};
use super::style::Palette;
use super::system::{Filesystem, Machine, Process};
use crate::run::Ended;

/// How long the pace is measured over.
pub const PACE_WINDOW: Duration = Duration::from_secs(60);

/// How long after a first stop key a second one stops the search.
pub const STOP_CONFIRM: Duration = Duration::from_secs(3);

/// TLC's messages kept for the view.
const MESSAGES: usize = 100;

/// What the search is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Computing the initial states, or reading a checkpoint back.
    Starting,
    /// Expanding states.
    Searching,
    /// Writing a checkpoint.
    Checkpointing,
    /// Checking the liveness properties, after the search.
    CheckingLiveness,
    /// The search has ended; the view shows its result.
    Finished,
}

/// The run's result, shown once the search has ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ending {
    /// The verdict and the counts, in TLC's words.
    pub summary: Vec<String>,
    /// Where the full output went, or why it could not be written.
    pub log: String,
    /// How the run ended.
    pub ended: Ended,
}

/// The view's state.
#[derive(Debug)]
pub struct App {
    /// The specification, configuration and workers.
    pub title: String,
    /// What the search is doing.
    pub phase: Phase,
    /// The reports so far.
    pub history: History,
    /// The latest of TLC's messages, oldest first.
    pub messages: VecDeque<String>,
    /// This process's memory, when it can be read.
    pub process: Option<Process>,
    /// The machine's memory, when it can be read.
    pub machine: Option<Machine>,
    /// The bytes in the run's directory.
    pub disk: Option<u64>,
    /// The filesystem that holds the run's directory.
    pub filesystem: Option<Filesystem>,
    /// This process's CPU use, as a percentage of one core.
    pub cpu: Option<f64>,
    /// The machine's load over the last minute.
    pub load: Option<f64>,
    /// The machine's cores.
    pub cores: usize,
    /// The run's directory.
    pub run_dir: String,
    /// When a stop key was pressed and not yet confirmed.
    pub stop_pending: Option<Duration>,
    /// Whether the search has been asked to stop.
    pub stopping: bool,
    /// The result, once the search has ended.
    pub ending: Option<Ending>,
    /// A simulation's latest progress (`-simulate`): traces rather than
    /// levels.
    pub simulation: Option<SimProgress>,
    /// The colours to draw with.
    pub palette: Palette,
}

impl App {
    /// The view of a run in `run_dir`, drawn with `palette`, before any
    /// event.
    pub fn new(title: String, run_dir: String, palette: Palette) -> Self {
        Self {
            title,
            phase: Phase::Starting,
            history: History::new(PACE_WINDOW),
            messages: VecDeque::new(),
            process: None,
            machine: None,
            disk: None,
            filesystem: None,
            cpu: None,
            load: None,
            cores: 1,
            run_dir,
            stop_pending: None,
            stopping: false,
            ending: None,
            simulation: None,
            palette,
        }
    }

    /// The search has ended at `at` with `ending`, and with the counts in
    /// `last` (the outcome's, newer than the last report). Its level is
    /// kept from the last report: the level being expanded, where the
    /// outcome gives the depth found.
    pub fn finish(&mut self, ending: Ending, last: Option<Progress>, at: Duration) {
        if let Some(last) = last {
            let level = self
                .history
                .latest()
                .map_or(last.level, |s| s.progress.level);
            self.history.push(Sample {
                at,
                progress: Progress { level, ..last },
            });
        }
        self.phase = Phase::Finished;
        self.stop_pending = None;
        self.stopping = false;
        self.ending = Some(ending);
    }

    /// Takes in an event of the search, at `at`.
    pub fn on_event(&mut self, event: &Event, at: Duration) {
        if self.phase == Phase::Finished {
            return;
        }
        match event {
            Event::InitialStates { .. } | Event::Recovered { .. } => self.phase = Phase::Searching,
            Event::Progress(progress) => {
                self.history.push(Sample {
                    at,
                    progress: *progress,
                });
            }
            Event::SimulationProgress(p) => {
                self.simulation = Some(*p);
                self.phase = Phase::Searching;
            }
            Event::CheckpointStarted => self.phase = Phase::Checkpointing,
            Event::CheckingLiveness { .. } => self.phase = Phase::CheckingLiveness,
            Event::CheckpointWritten | Event::CheckpointFailed(_) => {
                self.phase = Phase::Searching;
            }
            _ => {}
        }
    }

    /// Keeps one of TLC's messages.
    pub fn on_message(&mut self, line: String) {
        if self.messages.len() == MESSAGES {
            self.messages.pop_front();
        }
        self.messages.push_back(line);
    }

    /// A stop key at `at`: the first asks for a second within
    /// [`STOP_CONFIRM`]; the second returns true, to stop the search.
    pub fn on_stop_key(&mut self, at: Duration) -> bool {
        if self.stopping || self.phase == Phase::Finished {
            return false;
        }
        match self.stop_pending {
            Some(first) if at.saturating_sub(first) <= STOP_CONFIRM => {
                self.stop_pending = None;
                self.stopping = true;
                true
            }
            _ => {
                self.stop_pending = Some(at);
                false
            }
        }
    }

    /// A signal asked the search to stop.
    pub fn on_signal(&mut self) {
        if self.phase == Phase::Finished {
            return;
        }
        self.stop_pending = None;
        self.stopping = true;
        self.on_message("Stopping: a signal asked the search to stop.".to_owned());
    }

    /// Forgets a stop key not confirmed in time.
    pub fn tick(&mut self, at: Duration) {
        if self
            .stop_pending
            .is_some_and(|first| at.saturating_sub(first) > STOP_CONFIRM)
        {
            self.stop_pending = None;
        }
    }

    /// The estimate of the time left from the reports so far.
    pub fn estimate(&self) -> Estimate {
        let (Some((level, found, _)), Some(latest), Some(pace)) = (
            self.history.current(),
            self.history.latest(),
            self.history.pace(),
        ) else {
            return Estimate::Unknown;
        };
        estimate(
            &self.history.spans(),
            level,
            found,
            latest.progress.left,
            pace.expanded,
        )
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod app_tests;
