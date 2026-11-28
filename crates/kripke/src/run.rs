//! Running a check from the command line: load, bind, check, print TLC's
//! messages, write the JSON result, and give TLC's exit status.

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, LineWriter, Write, stdout};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use kripke_cfg::Config;
use kripke_check::{
    CheckError, Checkpointing, Event, FPMEM, Options, Outcome, Progress, QUEUE_MEM, Shown,
    Simulate, Verdict, check, checkpoint, report, table_bits,
};
use kripke_eval::{EvalError, Model, output};
use kripke_sany::Sany;
use serde::Serialize;
use xxhash_rust::xxh3::{Xxh3Default, xxh3_128};

use crate::cli::{CheckArgs, Mode, Workers};
use crate::json::{LassoJson, StepJson, lasso_json, trace_json};
use crate::transcript::{TLC_PROGRESS_EVERY, Transcript};
#[cfg(feature = "tui")]
use crate::tui::View;
#[cfg(not(feature = "tui"))]
use no_view::View;

/// TLC's exit status for a specification that does not parse.
const EXIT_SPEC_PARSE: u8 = 150;
/// TLC's exit status for a configuration that does not parse.
const EXIT_CONFIG: u8 = 151;
/// TLC's exit status for an evaluation error.
const EXIT_EVAL: u8 = 75;
/// TLC's exit status for an invariant it cannot check
/// (`FAILURE_SAFETY_EVAL`).
const EXIT_SAFETY_EVAL: u8 = 76;
/// TLC's exit status for anything else.
const EXIT_SYSTEM: u8 = 255;
/// TLC's default time between checkpoints, in minutes.
const CHECKPOINT_MINUTES: u32 = 30;
/// The file in the run's directory where a `-tui` run's output goes.
const LOG_FILE: &str = "kripke.out";

/// How a run ended, for the terminal view's colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ended {
    /// No error found.
    Passed,
    /// A false assumption, a violated invariant, action or temporal
    /// property, or a deadlock.
    Violated,
    /// Stopped before it finished.
    Stopped,
    /// An evaluation error, or a search that could not go on.
    Failed,
}

impl Ended {
    /// How a run with `verdict` ended.
    pub(crate) fn of(verdict: &Verdict) -> Self {
        match verdict {
            Verdict::Pass | Verdict::GoalsReached => Self::Passed,
            Verdict::AssumptionFalse(_)
            | Verdict::AssumptionFailed(..)
            | Verdict::InvariantViolatedInitial(_)
            | Verdict::PropertyViolatedInitial(_)
            | Verdict::InvariantViolated(_)
            | Verdict::ActionPropertyViolated(_)
            | Verdict::TemporalViolated(_)
            | Verdict::PostconditionFalse(_)
            | Verdict::PostconditionFailed(..)
            | Verdict::Deadlock => Self::Violated,
            Verdict::Stopped => Self::Stopped,
            _ => Self::Failed,
        }
    }
}

/// Prints a line, ignoring a failure: after the terminal view's terminal
/// hangs up there is nowhere to print, and `println!` would panic.
pub(crate) fn say(line: &str) {
    let _ = writeln!(stdout(), "{line}");
}

/// Where TLC's messages go: stdout, and in a `-tui` run also the run's log.
#[derive(Debug, Default)]
struct Out {
    log: Option<Vec<String>>,
}

impl Out {
    fn line(&mut self, line: impl Into<String>) {
        let line = line.into();
        println!("{line}");
        if let Some(log) = &mut self.log {
            log.push(line);
        }
    }
}

/// The terminal view's place in a build without it: never made.
#[cfg(not(feature = "tui"))]
mod no_view {
    use std::io;

    use kripke_cfg::Config;
    use kripke_check::{CheckError, Options, Outcome, Progress};
    use std::time::Instant;

    use kripke_eval::Model;

    use crate::transcript::Transcript;

    /// No view.
    #[derive(Debug)]
    pub(crate) enum View {}

    impl View {
        pub(crate) fn open(_title: String, _run_dir: String) -> io::Result<Self> {
            Err(io::Error::other("built without the tui feature"))
        }

        pub(crate) fn search(
            &mut self,
            _model: &Model,
            _config: &Config,
            _options: Options,
            _transcript: &mut Transcript,
            _log: &mut dyn FnMut(&str),
        ) -> (Result<Outcome, CheckError>, Vec<String>, Instant) {
            match *self {}
        }

        pub(crate) fn finish(
            self,
            _summary: Vec<String>,
            _log: String,
            _last: Option<Progress>,
            _ended: super::Ended,
        ) {
            match self {}
        }
    }
}

/// The JSON result (`-result FILE`): what the run found, and how.
#[derive(Debug, Serialize)]
struct RunResult<'a> {
    kripke: &'a str,
    spec: String,
    config: String,
    verdict: &'a str,
    name: Option<String>,
    message: Option<String>,
    initial: u64,
    generated: u64,
    distinct: u64,
    left_on_queue: u64,
    depth: u64,
    trace_length: Option<usize>,
    /// The counterexample's states ([`crate::json`]); empty without one.
    trace: Vec<StepJson>,
    /// For a liveness counterexample, how its cycle closes.
    lasso: Option<LassoJson>,
    seconds: f64,
    workers: usize,
    cpus: usize,
    fingerprint_bits: u32,
    fingerprint_seed: u64,
    collision_optimistic: f64,
    /// The digest of the states found (ROADMAP K7), 32 hexadecimal
    /// digits: equal digests, equal sets of fingerprints.
    reached_digest: String,
    /// The reachability goals (`-reach`): each name and the length of
    /// its trace, `None` when not reached.
    goals: Vec<(String, Option<usize>)>,
    /// Each goal's shortest trace, `None` when not reached.
    goal_traces: Vec<GoalTrace>,
    /// A simulation's seed, traces, distinct states and steps by each
    /// action (`-simulate`).
    simulation: Option<SimulationResult>,
}

/// A reachability goal and the shortest trace to it.
#[derive(Debug, Serialize)]
struct GoalTrace {
    name: String,
    trace: Option<Vec<StepJson>>,
}

/// What a simulation adds to the JSON result.
#[derive(Debug, Serialize)]
struct SimulationResult {
    seed: i64,
    traces: u64,
    distinct: u64,
    actions: Vec<(String, u64)>,
}

fn verdict_name(v: &Verdict) -> (&'static str, Option<String>) {
    match v {
        Verdict::Pass => ("pass", None),
        Verdict::AssumptionFalse(at) => ("assumption_false", Some(at.clone())),
        Verdict::AssumptionFailed(at, m) => ("assumption_failed", Some(format!("{at}: {m}"))),
        Verdict::InvariantViolatedInitial(n) => ("invariant_violated_initial", Some(n.clone())),
        Verdict::PropertyViolatedInitial(n) => ("property_violated_initial", Some(n.clone())),
        Verdict::InvariantViolated(n) => ("invariant_violated", Some(n.clone())),
        Verdict::ActionPropertyViolated(n) => ("action_property_violated", Some(n.clone())),
        Verdict::TemporalViolated(n) => ("temporal_violated", Some(n.clone())),
        Verdict::TemporalPrefixViolated(n) => ("temporal_prefix_violated", Some(n.clone())),
        Verdict::Deadlock => ("deadlock", None),
        Verdict::Stopped => ("stopped", None),
        Verdict::Failed(e) => ("failed", Some(e.to_string())),
        Verdict::GoalsReached => ("goals_reached", None),
        Verdict::PostconditionFalse(at) => ("postcondition_false", Some(at.clone())),
        Verdict::PostconditionFailed(at, m) => ("postcondition_failed", Some(format!("{at}: {m}"))),
        _ => ("evaluation_error", None),
    }
}

/// The run's directory, made only when something is written there (a
/// checkpoint, or the trace log once it outgrows memory): `-recover DIR`
/// goes on in DIR; otherwise `-metadir`, or TLC's
/// `states/<yy-MM-dd-HH-mm-ss>` beside the specification.
fn run_dir(args: &CheckArgs, spec: &Path, out: &mut Out) -> PathBuf {
    if let (Some(recover), Some(metadir)) = (&args.recover, &args.metadir)
        && recover != metadir
    {
        out.line(format!(
            "Warning: -recover {} goes on in that directory; -metadir {} is not used.",
            recover.display(),
            metadir.display()
        ));
    }
    match (&args.recover, &args.metadir) {
        (Some(dir), _) | (None, Some(dir)) => dir.clone(),
        (None, None) => spec
            .parent()
            .map(Path::to_owned)
            .unwrap_or_default()
            .join("states")
            .join(report::run_dir_name(SystemTime::now())),
    }
}

/// How often to checkpoint into `dir`: every `-checkpoint` minutes (TLC's
/// 30 by default; 0 for none, though `-recover` still reads its
/// checkpoint). The inputs a checkpoint records: SANY's export of the
/// specification with TLC's string order, the configuration file, and the
/// options that change results.
fn checkpointing(
    args: &CheckArgs,
    dir: &Path,
    cfg: &Path,
    xml: &str,
    order: &[String],
    seed: u64,
) -> Result<Option<Checkpointing>, String> {
    let minutes = args.checkpoint_minutes.unwrap_or(CHECKPOINT_MINUTES);
    if minutes == 0 && args.recover.is_none() {
        return Ok(None);
    }
    let dir = dir.to_owned();
    let config_text = std::fs::read(cfg).map_err(|e| format!("{}: {e}", cfg.display()))?;
    let mut specification = Xxh3Default::new();
    specification.update(xml.as_bytes());
    for text in order {
        specification.update(&[0]);
        specification.update(text.as_bytes());
    }
    let options = format!("fp {seed} deadlock {}", args.check_deadlock);
    Ok(Some(Checkpointing {
        dir,
        every: if minutes == 0 {
            Duration::MAX
        } else {
            Duration::from_secs(u64::from(minutes) * 60)
        },
        inputs: vec![
            ("specification".to_owned(), specification.digest128()),
            ("configuration".to_owned(), xxh3_128(&config_text)),
            ("options".to_owned(), xxh3_128(options.as_bytes())),
        ],
    }))
}

/// The specification's file: `SPEC` or `SPEC.tla`.
fn spec_file(spec: &Path) -> PathBuf {
    if spec.extension().is_some_and(|e| e == "tla") {
        spec.to_owned()
    } else {
        spec.with_extension("tla")
    }
}

/// TLC's status when `-userFile`'s file cannot be made.
const EXIT_USER_FILE: u8 = 1;

/// Sends `Print` and `PrintT` to `path` (`-userFile`), made anew as TLC
/// makes it, a line written as it is printed.
fn user_file(path: &Path) -> std::io::Result<()> {
    let file = Mutex::new(LineWriter::new(File::create(path)?));
    output::set_user_sink(Some(Arc::new(move |line: &str| {
        if let Ok(mut f) = file.lock() {
            // A line that cannot be written is lost, as on a closed stdout.
            let _ = writeln!(f, "{line}");
        }
    })));
    Ok(())
}

/// Runs the check `args` describes and returns the exit status.
pub(crate) fn run(args: &CheckArgs) -> u8 {
    let start = Instant::now();
    let mut out = Out {
        log: args.tui.then(Vec::new),
    };
    out.line(format!("kripke {}", env!("CARGO_PKG_VERSION")));
    if args.tui && !stdout().is_terminal() {
        out.line("Warning: -tui needs a terminal; printing TLC's messages instead.");
        out.log = None;
    }
    if let Some(path) = &args.user_file
        && let Err(e) = user_file(path)
    {
        println!(
            "Error: Failed to create user output log file {}: {e}.",
            path.display()
        );
        return EXIT_USER_FILE;
    }
    let spec = spec_file(&args.spec);
    let cfg = args
        .config
        .clone()
        .unwrap_or_else(|| spec.with_extension("cfg"));
    let seed = u64::from(args.fp.unwrap_or(0));
    let cpus = thread::available_parallelism().map_or(1, usize::from);
    let workers = match args.workers {
        Workers::Count(n) => n.get(),
        Workers::Auto => cpus,
    };
    // `-simulate`: TLC's default depth 100; a seed of the clock's when
    // none is given, printed as TLC prints it so the run can be repeated.
    let simulate = match args.mode {
        Mode::Exhaustive => None,
        Mode::Simulate { traces } => Some(Simulate {
            traces: traces.map(std::num::NonZeroU64::get),
            depth: args.depth.map_or(100, |d| u64::from(d.get())),
            seed: args.seed.map_or_else(clock_seed, |s| s as u64),
            aril: args.aril.map_or(0, |a| a as u64),
        }),
    };
    let plural = if workers == 1 { "" } else { "s" };
    out.line(match &simulate {
        None => format!(
            "Running breadth-first search Model-Checking with fp {seed} and seed {} with {workers} worker{plural} on {cpus} cores (128-bit fingerprints).",
            args.seed.unwrap_or(0),
        ),
        Some(sim) => format!(
            "Running Random Simulation with seed {} with {workers} worker{plural} on {cpus} cores (128-bit fingerprints).",
            sim.seed as i64
        ),
    });

    let (config, xml, ir) = match load(args, &spec, &cfg) {
        Ok(loaded) => loaded,
        Err(status) => return status,
    };
    let order = string_order(&spec, &config, &mut out);
    let dir = run_dir(args, &spec, &mut out);
    let checkpointing = match checkpointing(args, &dir, &cfg, &xml, &order, seed) {
        Ok(c) => c,
        Err(e) => {
            println!("Error: {e}");
            return EXIT_SYSTEM;
        }
    };
    let model = match Model::new_ordered(ir, &config, &order) {
        Ok(m) => m,
        Err(e) => {
            println!("Error: {e}");
            return match e {
                EvalError::Config(_) => EXIT_CONFIG,
                EvalError::Unsupported { .. } => EXIT_SYSTEM,
                _ => EXIT_EVAL,
            };
        }
    };

    out.line(format!(
        "Starting... ({})",
        report::timestamp(SystemTime::now())
    ));
    let run_dir = checkpointing
        .as_ref()
        .map(|c| c.dir.display().to_string())
        .unwrap_or_default();
    let recover_dir = checkpointing.as_ref().map(|c| c.dir.clone());
    // Whether a stop has a checkpoint to leave: not with `-checkpoint 0`.
    let checkpoints_on = checkpointing
        .as_ref()
        .is_some_and(|c| c.every != Duration::MAX);
    // "Computing initial states..." is the search's, after the assumptions
    // hold, as TLC prints it.
    if args.recover.is_some() {
        out.line(format!("Starting recovery from checkpoint {run_dir}"));
    } else if let Some(c) = &checkpointing
        && checkpoint::exists(&c.dir)
    {
        out.line(format!(
            "Warning: {run_dir} holds a checkpoint; this run's first checkpoint replaces it (-recover {run_dir} resumes it instead)."
        ));
    }
    let options = Options {
        check_deadlock: args.check_deadlock,
        fp_seed: seed,
        workers,
        recover: args.recover.is_some(),
        checkpoint: checkpointing.clone(),
        metadir: Some(dir.clone()),
        fp_bits: table_bits(
            physical_memory(),
            args.fpmem.map_or(FPMEM, |m| f64::from(m) / 1e6),
        ),
        queue_mem: args
            .queuemem
            .map_or(QUEUE_MEM, |mb| (mb as usize).saturating_mul(1 << 20)),
        goals: args.reach.clone(),
        continue_after: args.continue_after,
        shown: Shown {
            view: args.view,
            diff: args.difftrace,
        },
        dump: args.dump.clone(),
        // Relative to the specification's directory, as TLC writes it.
        dump_trace: args
            .dump_trace
            .iter()
            .map(|f| spec.parent().map_or_else(|| f.clone(), |d| d.join(f)))
            .collect(),
        simulate: simulate.clone(),
        seed: args.seed.map_or(0, |s| s as u64),
        ..Options::default()
    };
    let mut view = open_view(&mut out, title(&spec, &cfg, workers), &dir);
    // The view's log, written as the run goes: what came before the view
    // first.
    let mut log = view.as_ref().map(|_| {
        let mut log = Log::open(&dir, args.recover.is_some());
        for line in out.log.iter().flatten() {
            log.write(line);
        }
        log
    });
    let (searched, during, ended) = match (&mut view, &mut log) {
        (Some(v), Some(log)) => {
            let mut transcript = Transcript::new(run_dir, TLC_PROGRESS_EVERY, Instant::now())
                .warnings_off(args.no_warning);
            v.search(&model, &config, options, &mut transcript, &mut |line| {
                log.write(line);
            })
        }
        _ => {
            // A simulation runs until stopped: SIGINT or SIGTERM ends it
            // with TLC's summary, as `timeout --signal=INT` expects. A
            // search that writes checkpoints takes them as a stop too: it
            // ends at the next batch boundary with a checkpoint of there,
            // where a kill would go back to the last one written. Without
            // checkpoints a stop would leave nothing, and the signal kills.
            let options = Options {
                stop: if simulate.is_some() || checkpoints_on {
                    interrupt_flag()
                } else {
                    options.stop.clone()
                },
                ..options.clone()
            };
            (
                search(&model, &config, &options, run_dir, args.no_warning),
                Vec::new(),
                Instant::now(),
            )
        }
    };
    // To the search's end: the view's own latency is not the run's.
    let took = ended.saturating_duration_since(start);

    let (lines, summary, status, outcome) = result(&model, searched, took, recover_dir.as_deref());
    let end = End {
        during: &during,
        lines: &lines,
        summary,
        last: outcome.as_ref().map(|o| Progress {
            level: o.depth,
            generated: o.generated,
            distinct: o.distinct,
            left: o.left,
        }),
        ended: outcome
            .as_ref()
            .map_or(Ended::Failed, |o| Ended::of(&o.verdict)),
    };
    print_end(view, log, end);
    if let (Some(path), Some(outcome)) = (&args.result, &outcome) {
        write_result(
            &model,
            path,
            (&spec, &cfg),
            outcome,
            took.as_secs_f64(),
            (workers, cpus),
            seed,
        );
    }
    status
}

/// The configuration and the specification's semantic tree, with the text
/// whose digest names the inputs (SANY's export, or the modules' text
/// for kripke's own front end); TLC's exit status when either cannot be
/// read, its error printed.
fn load(
    args: &CheckArgs,
    spec: &Path,
    cfg: &Path,
) -> Result<(Config, String, kripke_ir::Spec), u8> {
    let mut config = match kripke_cfg::read(cfg) {
        Ok(c) => c,
        Err(e) => {
            println!("Error: {e}");
            return Err(EXIT_CONFIG);
        }
    };
    let additions = Additions::of(args);
    if !additions.is_empty() && (args.xml.is_some() || env::var_os("KRIPKE_SANY_JAR").is_some()) {
        println!(
            "Error: -inv and -postCondition need kripke's own front end, not SANY (-xml, KRIPKE_SANY_JAR)"
        );
        return Err(EXIT_SPEC_PARSE);
    }
    additions.configure(&mut config);
    let exported = match &args.xml {
        Some(xml) => std::fs::read_to_string(xml).map_err(|e| format!("{}: {e}", xml.display())),
        // SANY only when asked: `KRIPKE_SANY_JAR` names the
        // jar; `KRIPKE_TLC_JAR`, which the oracle and scripts read, is not
        // asking.
        None => match env::var_os("KRIPKE_SANY_JAR") {
            Some(jar) => Sany {
                java: env::var_os("KRIPKE_JAVA")
                    .map_or_else(|| PathBuf::from("java"), PathBuf::from),
                jar: PathBuf::from(jar),
            }
            .export(spec, &library())
            .map_err(|e| e.to_string()),
            None => Ok(String::new()),
        },
    };
    // Without SANY (no `-xml`, no `KRIPKE_SANY_JAR`), kripke's own front
    // end; the inputs' digest is then of the modules' text.
    let loaded = exported.and_then(|xml| {
        if xml.is_empty() && args.xml.is_none() {
            own_front_end(spec, &additions)
        } else {
            kripke_sany::from_xml(&xml)
                .map(|ir| (xml, ir))
                .map_err(|e| e.to_string())
        }
    });
    match loaded {
        // `-postCondition M!OP` with no `OP` in `M`: TLC's exception (TLC
        // throws it after the search; kripke before it).
        Ok((_, ir)) if additions.missing_postcondition(&ir) => {
            if let Some((module, op)) = &additions.postcondition {
                println!(
                    "Error: {}Could not find operator: {op} in module: {module}",
                    kripke_eval::JAVA_EXCEPTION
                );
            }
            Err(EXIT_SYSTEM)
        }
        Ok((xml, ir)) => Ok((config, xml, ir)),
        Err(e) => {
            println!("Error: {e}");
            Err(EXIT_SPEC_PARSE)
        }
    }
}

/// TLC's lines from the verdict to the end, the summary without the
/// counterexample, the exit status, and the outcome when the search gave
/// one.
fn result(
    model: &Model,
    searched: Result<Outcome, CheckError>,
    took: Duration,
    recover_dir: Option<&Path>,
) -> (Vec<String>, Vec<String>, u8, Option<Outcome>) {
    match searched {
        Ok(outcome) => {
            let mut lines = report::result_lines(model, &outcome, took, SystemTime::now());
            let mut summary = summary(&lines, &outcome.verdict, outcome.trace.len());
            // A stopped run's checkpoint, written at the stop: how to go on.
            if let Some(hint) = recover_hint(&outcome.verdict, recover_dir) {
                lines.insert(1.min(lines.len()), hint.clone());
                summary.insert(1.min(summary.len()), hint);
            }
            let status = report::exit_status(&outcome);
            (lines, summary, status, Some(outcome))
        }
        Err(e) => {
            let line = format!("Error: {e}");
            let status = match e {
                CheckError::Config(_) => EXIT_CONFIG,
                CheckError::Eval(_) => EXIT_EVAL,
                CheckError::NotStatePredicate { .. } => EXIT_SAFETY_EVAL,
                _ => EXIT_SYSTEM,
            };
            (vec![line.clone()], vec![line], status, None)
        }
    }
}

/// What the end of a run prints.
#[derive(Debug)]
struct End<'a> {
    /// TLC's messages during the search, when the view kept them.
    during: &'a [String],
    /// TLC's lines from the verdict to the end.
    lines: &'a [String],
    /// The verdict and the counts, without the counterexample.
    summary: Vec<String>,
    /// The outcome's counts, for the view.
    last: Option<Progress>,
    /// How the run ended, for the view.
    ended: Ended,
}

/// The terminal view, when this run's output is kept for its log (`-tui`
/// on a terminal) and the view opens; otherwise `None`, saying why.
fn open_view(out: &mut Out, title: String, dir: &Path) -> Option<View> {
    out.log.as_ref()?;
    match View::open(title, dir.display().to_string()) {
        Ok(view) => Some(view),
        Err(e) => {
            out.line(format!(
                "Warning: the terminal view could not open ({e}); printing TLC's messages instead."
            ));
            out.log = None;
            None
        }
    }
}

/// Prints the end of the run: TLC's `lines`, or with the view its result
/// and the run's whole output, the messages `during` the search included,
/// written to the log in `dir` (all of it printed when the log cannot be
/// written).
fn print_end(view: Option<View>, log: Option<Log>, end: End<'_>) {
    let End {
        during,
        lines,
        summary,
        last,
        ended,
    } = end;
    let (Some(view), Some(mut log)) = (view, log) else {
        for line in lines {
            println!("{line}");
        }
        return;
    };
    for line in lines {
        log.write(line);
    }
    match log.written() {
        Ok(path) => {
            let place = format!("Full output: {}", path.display());
            view.finish(summary.clone(), place.clone(), last, ended);
            for line in summary.iter().chain([&place]) {
                say(line);
            }
        }
        Err((path, e)) => {
            let failed = format!(
                "Warning: the output could not be written to {}: {e}",
                path.display()
            );
            view.finish(summary, failed.clone(), last, ended);
            for line in during.iter().chain(lines).chain([&failed]) {
                say(line);
            }
        }
    }
}

/// Runs the search, printing TLC's messages as it goes.
fn search(
    model: &Model,
    config: &Config,
    options: &Options,
    run_dir: String,
    no_warning: bool,
) -> Result<Outcome, CheckError> {
    let mut transcript =
        Transcript::new(run_dir, Duration::ZERO, Instant::now()).warnings_off(no_warning);
    let mut events = |event: Event| {
        if let Some(line) = transcript.line(&event, Instant::now(), SystemTime::now()) {
            println!("{line}");
        }
    };
    check(model, config, options, &mut events)
}

/// After a stopped search whose directory holds a checkpoint: the line
/// that says how to go on from it.
fn recover_hint(verdict: &Verdict, dir: Option<&Path>) -> Option<String> {
    let dir = dir.filter(|d| *verdict == Verdict::Stopped && checkpoint::exists(d))?;
    Some(format!(
        "Its checkpoint is in {0}: -recover {0} goes on from it.",
        dir.display()
    ))
}

/// The verdict and the counts from TLC's `lines` at the end of a run
/// ([`report::result_lines`]), with the length of the counterexample, `n`
/// states, in place of its states.
fn summary(lines: &[String], verdict: &Verdict, n: usize) -> Vec<String> {
    let Some((first, rest)) = lines.split_first() else {
        return Vec::new();
    };
    let mut out = vec![first.clone()];
    if n > 0 {
        let s = if n == 1 { "" } else { "s" };
        out.push(format!("The counterexample has {n} state{s}."));
    }
    // The counts, the depth and the time; the time alone after a false
    // assumption.
    let tail = if matches!(
        verdict,
        Verdict::AssumptionFalse(_) | Verdict::AssumptionFailed(..)
    ) {
        1
    } else {
        3
    };
    out.extend(rest[rest.len().saturating_sub(tail)..].iter().cloned());
    out
}

/// A `-tui` run's output in [`LOG_FILE`] in its directory, written a line
/// at a time as the run goes, so that a run killed midway keeps its output
/// up to then. A failure to open or write it stops the writing and is kept,
/// for the end of the run to say and print the output instead.
#[derive(Debug)]
struct Log {
    path: PathBuf,
    file: Option<File>,
    error: Option<io::Error>,
}

impl Log {
    /// The log in `dir`, made if missing: after what is there with
    /// `append` (a recovered run's log goes on), in place of it otherwise.
    fn open(dir: &Path, append: bool) -> Self {
        let path = dir.join(LOG_FILE);
        let opened = fs::create_dir_all(dir).and_then(|()| {
            OpenOptions::new()
                .create(true)
                .write(true)
                .append(append)
                .truncate(!append)
                .open(&path)
        });
        match opened {
            Ok(file) => Self {
                path,
                file: Some(file),
                error: None,
            },
            Err(e) => Self {
                path,
                file: None,
                error: Some(e),
            },
        }
    }

    /// Appends a line, at once.
    fn write(&mut self, line: &str) {
        if let Some(file) = &mut self.file
            && let Err(e) = writeln!(file, "{line}")
        {
            self.file = None;
            self.error = Some(e);
        }
    }

    /// Where the log is, or where it is not and why.
    fn written(&self) -> Result<&Path, (&Path, &io::Error)> {
        match &self.error {
            None => Ok(&self.path),
            Some(e) => Err((&self.path, e)),
        }
    }
}

/// The terminal view's title: the specification, the configuration and the
/// workers.
fn title(spec: &Path, cfg: &Path, workers: usize) -> String {
    let name = |p: &Path| {
        p.file_name().map_or_else(
            || p.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    };
    let s = if workers == 1 { "" } else { "s" };
    format!("{}, {}, {workers} worker{s}", name(spec), name(cfg))
}

fn write_result(
    model: &Model,
    path: &Path,
    (spec, cfg): (&Path, &Path),
    o: &Outcome,
    seconds: f64,
    (workers, cpus): (usize, usize),
    seed: u64,
) {
    let (verdict, name) = verdict_name(&o.verdict);
    let message = match &o.verdict {
        Verdict::Error(e) => Some(e.to_string()),
        _ => None,
    };
    let result = RunResult {
        kripke: env!("CARGO_PKG_VERSION"),
        spec: spec.display().to_string(),
        config: cfg.display().to_string(),
        verdict,
        name,
        message,
        initial: o.initial,
        generated: o.generated,
        distinct: o.distinct,
        left_on_queue: o.left,
        depth: o.depth,
        trace_length: (!o.trace.is_empty()).then_some(o.trace.len()),
        trace: trace_json(model, &o.trace),
        lasso: o.lasso.as_ref().map(lasso_json),
        seconds,
        workers,
        cpus,
        fingerprint_bits: 128,
        fingerprint_seed: seed,
        collision_optimistic: o.collision,
        reached_digest: format!("{:032x}", o.reached),
        goals: o
            .goals
            .iter()
            .map(|(n, t)| (n.clone(), t.as_ref().map(Vec::len)))
            .collect(),
        goal_traces: o
            .goals
            .iter()
            .map(|(n, t)| GoalTrace {
                name: n.clone(),
                trace: t.as_ref().map(|t| trace_json(model, t)),
            })
            .collect(),
        simulation: o.simulation.as_ref().map(|s| SimulationResult {
            seed: s.seed as i64,
            traces: s.traces,
            distinct: s.distinct,
            actions: s.actions.clone(),
        }),
    };
    let written = serde_json::to_string_pretty(&result)
        .map_err(|e| e.to_string())
        .and_then(|text| std::fs::write(path, text + "\n").map_err(|e| e.to_string()));
    if let Err(e) = written {
        // After a hangup there is no terminal, and eprintln! would panic.
        let _ = writeln!(
            io::stderr(),
            "kripke: cannot write the result to {}: {e}",
            path.display()
        );
    }
}

/// The directories `KRIPKE_TLA_LIBRARY` names, as `PATH` does: where
/// modules are looked for after the specification's directory, as TLC's
/// `TLA-Library` (the TLAPS library, an unpacked CommunityModules).
fn library() -> Vec<PathBuf> {
    env::var_os("KRIPKE_TLA_LIBRARY")
        .map(|v| {
            env::split_paths(&v)
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The specification read by `kripke-syntax` rather than SANY: its root
/// module and the modules it uses, from beside it, `KRIPKE_TLA_LIBRARY`'s
/// directories, TLC's standard modules and, as SANY finds them, the
/// modules after the root in its own file; with the text of every module
/// read, for the inputs' digest.
fn own_front_end(spec: &Path, additions: &Additions) -> Result<(String, kripke_ir::Spec), String> {
    let source = std::fs::read_to_string(spec).map_err(|e| format!("{}: {e}", spec.display()))?;
    let mut modules = kripke_syntax::parse_all(&source)
        .map_err(|e| format!("{}: {e}", spec.display()))?
        .into_iter();
    let root = modules
        .next()
        .ok_or_else(|| format!("{}: no module", spec.display()))?;
    let beside: Vec<kripke_syntax::Module> = modules.collect();
    let mut places = vec![spec.parent().map(Path::to_owned).unwrap_or_default()];
    places.extend(library());
    let mut texts = source.clone();
    let mut load = |name: &str| {
        let text = places
            .iter()
            .find_map(|d| std::fs::read_to_string(d.join(format!("{name}.tla"))).ok())
            .or_else(|| kripke_syntax::standard_module(name).map(str::to_owned));
        let Some(text) = text else {
            // A module of the specification's own file, its text already
            // among the inputs.
            return beside.iter().find(|m| m.name == name).cloned();
        };
        texts.push_str(&text);
        kripke_syntax::parse(&text).ok()
    };
    let added = additions.applied(&root)?;
    let lowered = kripke_syntax::lower_warned(&added, &mut load);
    // A semantic error with `-inv` added: the expression's, in TLC's
    // words, when the specification lowers without it.
    let lowered = match lowered {
        Err(kripke_syntax::LowerError::Semantic(_)) if !additions.invariants.is_empty() => {
            match additions.blamed(&root, &mut load) {
                Some(expr) => {
                    return Err(format!(
                        "{BREAKPOINT_FAILED}Unknown location\n\nSemantic error while parsing breakpoint expression \"{expr}\""
                    ));
                }
                None => lowered,
            }
        }
        other => other,
    };
    let (ir, warnings) = lowered.map_err(|e| match e {
        // SANY's report of every semantic error, then TLC's line after it.
        kripke_syntax::LowerError::Semantic(_) => {
            print!("{e}");
            "Parsing or semantic analysis failed.".to_owned()
        }
        other => format!("{}: {other}", spec.display()),
    })?;
    // SANY's warnings alone fail nothing; TLC prints them, then runs.
    if !warnings.is_empty() {
        print!("{}", kripke_syntax::sany_report(&warnings));
    }
    Ok((texts, ir))
}

/// The start of TLC's message for an `-inv` expression it cannot read, as
/// TLC prints it (twice, without a space).
const BREAKPOINT_FAILED: &str =
    "Parsing or semantic analysis failed.Parsing or semantic analysis failed.";

/// What the command line adds to the specification: the module
/// `-postCondition` names, which the root module then extends as in TLC,
/// and each `-inv` expression as a definition named as TLC names it.
struct Additions {
    /// `-postCondition`'s module and operator.
    postcondition: Option<(String, String)>,
    /// Each `-inv`: its definition's name and the expression.
    invariants: Vec<(String, String)>,
}

impl Additions {
    fn of(args: &CheckArgs) -> Self {
        // TLC's `__DebuggerExpr__` and the time in milliseconds; one apart
        // for each further `-inv`.
        let millis = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        Self {
            postcondition: args.postcondition.clone(),
            invariants: args
                .invariants
                .iter()
                .enumerate()
                .map(|(i, e)| (format!("__DebuggerExpr__{}", millis + i as u128), e.clone()))
                .collect(),
        }
    }

    /// Whether `-postCondition`'s module, in `ir`, lacks its operator.
    fn missing_postcondition(&self, ir: &kripke_ir::Spec) -> bool {
        let Some((module, op)) = &self.postcondition else {
            return false;
        };
        !ir.modules
            .iter()
            .filter(|m| m.name == *module)
            .any(|m| m.defs.iter().any(|&d| ir.def(d).name == *op))
    }

    fn is_empty(&self) -> bool {
        self.postcondition.is_none() && self.invariants.is_empty()
    }

    /// The configuration with the additions: `-inv`'s invariants after its
    /// own, `-postCondition`'s operator before its postconditions.
    fn configure(&self, config: &mut Config) {
        let name = |text: &str| kripke_cfg::Name {
            text: text.to_owned(),
            pos: kripke_cfg::Pos { line: 0, column: 0 },
        };
        config
            .invariants
            .extend(self.invariants.iter().map(|(n, _)| name(n)));
        if let Some((_, op)) = &self.postcondition {
            config.postconditions.insert(0, name(op));
        }
    }

    /// `root` with the additions.
    fn applied(&self, root: &kripke_syntax::Module) -> Result<kripke_syntax::Module, String> {
        let mut out = root.clone();
        if let Some((module, _)) = &self.postcondition
            && *module != root.name
            && !out.extends.contains(module)
        {
            out.extends.push(module.clone());
        }
        for (name, expr) in &self.invariants {
            out.units.push(Self::definition(name, expr)?);
        }
        Ok(out)
    }

    /// `name == expr` as a unit of a module, or TLC's message.
    fn definition(name: &str, expr: &str) -> Result<kripke_syntax::Unit, String> {
        let text = format!("---- MODULE {name} ----\n{name} == {expr}\n====\n");
        let failed = || {
            format!(
                "{BREAKPOINT_FAILED}Syntax error while parsing breakpoint expression \"{expr}\""
            )
        };
        let module = kripke_syntax::parse(&text).map_err(|_| failed())?;
        match module.units.into_iter().next() {
            Some(unit @ kripke_syntax::Unit::Definition(_)) => Ok(unit),
            _ => Err(failed()),
        }
    }

    /// The first `-inv` expression that `root` does not lower with, when
    /// it lowers without them.
    fn blamed(
        &self,
        root: &kripke_syntax::Module,
        load: &mut dyn FnMut(&str) -> Option<kripke_syntax::Module>,
    ) -> Option<String> {
        let mut base = Self {
            postcondition: self.postcondition.clone(),
            invariants: Vec::new(),
        };
        kripke_syntax::lower(&base.applied(root).ok()?, load).ok()?;
        for added in &self.invariants {
            base.invariants = vec![added.clone()];
            if kripke_syntax::lower(&base.applied(root).ok()?, load).is_err() {
                return Some(added.1.clone());
            }
        }
        None
    }
}

/// TLC's string order (DESIGN.md, "TLC's string order, reproduced"), from
/// the specification's source and the modules beside it; without it strings
/// still compare, but not as in TLC, which a warning says.
fn string_order(spec: &Path, config: &kripke_cfg::Config, out: &mut Out) -> Vec<String> {
    let dir = spec.parent().map(Path::to_owned).unwrap_or_default();
    let mut places = vec![dir];
    places.extend(library());
    let computed = std::fs::read_to_string(spec)
        .map_err(|e| format!("{}: {e}", spec.display()))
        .and_then(|source| {
            let mut load = |name: &str| {
                places
                    .iter()
                    .find_map(|d| std::fs::read_to_string(d.join(format!("{name}.tla"))).ok())
            };
            kripke_syntax::tlc_string_order(&source, &kripke_eval::config_texts(config), &mut load)
                .map_err(|e| e.to_string())
        });
    computed.unwrap_or_else(|e| {
        out.line(format!(
            "Warning: TLC's string order not computed ({e}); strings and model values will not compare as in TLC."
        ));
        Vec::new()
    })
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod run_tests;

/// The machine's physical memory in bytes, through sysinfo (Linux, macOS,
/// Windows); 0 when it cannot be read.
fn physical_memory() -> u64 {
    sysinfo::System::new().ok().map_or(0, |mut system| {
        system.refresh_memory();
        system.total_memory()
    })
}

/// A seed for a simulation given none: the clock's nanoseconds.
fn clock_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

/// A flag the first SIGINT or SIGTERM sets; a second ends the process at
/// once. `None` where signals are not handled (without the `tui` feature,
/// or off Unix).
fn interrupt_flag() -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
    #[cfg(all(unix, feature = "tui"))]
    {
        use signal_hook::consts::{SIGINT, SIGTERM};
        use signal_hook::flag;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        for sig in [SIGINT, SIGTERM] {
            let _ = flag::register_conditional_shutdown(sig, 1, std::sync::Arc::clone(&stop));
            let _ = flag::register(sig, std::sync::Arc::clone(&stop));
        }
        Some(stop)
    }
    #[cfg(not(all(unix, feature = "tui")))]
    {
        None
    }
}
