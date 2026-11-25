//! Running a check from the command line: load, bind, check, print TLC's
//! messages, write the JSON result, and give TLC's exit status.

use std::env;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use kripke_cfg::Config;
use kripke_check::{
    CheckError, Checkpointing, Event, FPMEM, Options, Outcome, Verdict, check, checkpoint, report,
    table_bits,
};
use kripke_eval::{EvalError, Model};
use kripke_sany::Sany;
use serde::Serialize;
use xxhash_rust::xxh3::{Xxh3Default, xxh3_128};

use crate::cli::{CheckArgs, Mode, Workers};
use crate::transcript::Transcript;

/// TLC's exit status for a specification that does not parse.
const EXIT_SPEC_PARSE: u8 = 150;
/// TLC's exit status for a configuration that does not parse.
const EXIT_CONFIG: u8 = 151;
/// TLC's exit status for an evaluation error.
const EXIT_EVAL: u8 = 75;
/// TLC's exit status for anything else.
const EXIT_SYSTEM: u8 = 255;
/// TLC's default time between checkpoints, in minutes.
const CHECKPOINT_MINUTES: u32 = 30;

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
    seconds: f64,
    workers: usize,
    cpus: usize,
    fingerprint_bits: u32,
    fingerprint_seed: u64,
    collision_optimistic: f64,
}

fn verdict_name(v: &Verdict) -> (&'static str, Option<String>) {
    match v {
        Verdict::Pass => ("pass", None),
        Verdict::AssumptionFalse(at) => ("assumption_false", Some(at.clone())),
        Verdict::InvariantViolatedInitial(n) => ("invariant_violated_initial", Some(n.clone())),
        Verdict::InvariantViolated(n) => ("invariant_violated", Some(n.clone())),
        Verdict::ActionPropertyViolated(n) => ("action_property_violated", Some(n.clone())),
        Verdict::Deadlock => ("deadlock", None),
        Verdict::Stopped => ("stopped", None),
        Verdict::Failed(m) => ("failed", Some(m.clone())),
        _ => ("evaluation_error", None),
    }
}

/// The run's directory, made only when something is written there (a
/// checkpoint, or the trace log once it outgrows memory): `-recover DIR`
/// goes on in DIR; otherwise `-metadir`, or TLC's
/// `states/<yy-MM-dd-HH-mm-ss>` beside the specification.
fn run_dir(args: &CheckArgs, spec: &Path) -> PathBuf {
    if let (Some(recover), Some(metadir)) = (&args.recover, &args.metadir)
        && recover != metadir
    {
        println!(
            "Warning: -recover {} goes on in that directory; -metadir {} is not used.",
            recover.display(),
            metadir.display()
        );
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

/// Runs the check `args` describes and returns the exit status.
pub(crate) fn run(args: &CheckArgs) -> u8 {
    let start = Instant::now();
    println!("kripke {}", env!("CARGO_PKG_VERSION"));
    if matches!(args.mode, Mode::Simulate { .. }) {
        eprintln!("kripke: -simulate is not supported yet (ROADMAP K5)");
        return EXIT_SYSTEM;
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
    println!(
        "Running breadth-first search Model-Checking with fp {seed} and seed {} with {workers} worker{} on {cpus} cores (128-bit fingerprints).",
        args.seed.unwrap_or(0),
        if workers == 1 { "" } else { "s" }
    );

    let config = match kripke_cfg::read(&cfg) {
        Ok(c) => c,
        Err(e) => {
            println!("Error: {e}");
            return EXIT_CONFIG;
        }
    };
    let exported = match &args.xml {
        Some(xml) => std::fs::read_to_string(xml).map_err(|e| format!("{}: {e}", xml.display())),
        None => match env::var_os("KRIPKE_TLC_JAR") {
            Some(jar) => Sany {
                java: env::var_os("KRIPKE_JAVA").map_or_else(|| PathBuf::from("java"), PathBuf::from),
                jar: PathBuf::from(jar),
            }
            .export(&spec, &library())
            .map_err(|e| e.to_string()),
            None => Err("set KRIPKE_TLC_JAR to tla2tools.jar (kripke reads modules through SANY until ROADMAP P1), or pass -xml".to_owned()),
        },
    };
    let (xml, ir) = match exported.and_then(|xml| {
        kripke_sany::from_xml(&xml)
            .map(|ir| (xml, ir))
            .map_err(|e| e.to_string())
    }) {
        Ok(loaded) => loaded,
        Err(e) => {
            println!("Error: {e}");
            return EXIT_SPEC_PARSE;
        }
    };
    let order = string_order(&spec, &config);
    let dir = run_dir(args, &spec);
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

    println!("Starting... ({})", report::timestamp(SystemTime::now()));
    let run_dir = checkpointing
        .as_ref()
        .map(|c| c.dir.display().to_string())
        .unwrap_or_default();
    if args.recover.is_some() {
        println!("Starting recovery from checkpoint {run_dir}");
    } else {
        if let Some(c) = &checkpointing
            && checkpoint::exists(&c.dir)
        {
            println!(
                "Warning: {run_dir} holds a checkpoint; this run's first checkpoint replaces it (-recover {run_dir} resumes it instead)."
            );
        }
        println!("Computing initial states...");
    }
    let options = Options {
        check_deadlock: args.check_deadlock,
        fp_seed: seed,
        workers,
        recover: args.recover.is_some(),
        checkpoint: checkpointing.clone(),
        metadir: Some(dir),
        fp_bits: table_bits(args.fpmem.map_or(FPMEM, |m| f64::from(m) / 1e6)),
        ..Options::default()
    };
    let searched = search(
        args,
        &model,
        &config,
        options,
        run_dir,
        title(&spec, &cfg, workers),
    );
    let outcome = match searched {
        Ok(o) => o,
        Err(e) => {
            println!("Error: {e}");
            return match e {
                CheckError::Config(_) => EXIT_CONFIG,
                CheckError::Eval(_) => EXIT_EVAL,
                _ => EXIT_SYSTEM,
            };
        }
    };
    for line in report::result_lines(&model, &outcome, start.elapsed(), SystemTime::now()) {
        println!("{line}");
    }
    if let Some(path) = &args.result {
        write_result(
            path,
            &spec,
            &cfg,
            &outcome,
            start.elapsed().as_secs_f64(),
            (workers, cpus),
            seed,
        );
    }
    report::exit_status(&outcome.verdict)
}

/// Runs the search, printing TLC's messages as it goes, or with `-tui` in
/// the terminal view and printing them when it ends.
fn search(
    args: &CheckArgs,
    model: &Model,
    config: &Config,
    options: Options,
    run_dir: String,
    title: String,
) -> Result<Outcome, CheckError> {
    if args.tui {
        #[cfg(feature = "tui")]
        {
            use std::io::{IsTerminal, stdout};
            if stdout().is_terminal() {
                return crate::tui::search(model, config, options, run_dir, title);
            }
            println!("Warning: -tui needs a terminal; printing TLC's messages instead.");
        }
    }
    // Only the terminal view shows the title.
    let _ = title;
    let mut transcript = Transcript::new(run_dir, Duration::ZERO, Instant::now());
    let mut events = |event: Event| {
        if let Some(line) = transcript.line(&event, Instant::now(), SystemTime::now()) {
            println!("{line}");
        }
    };
    check(model, config, &options, &mut events)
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
    path: &Path,
    spec: &Path,
    cfg: &Path,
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
        seconds,
        workers,
        cpus,
        fingerprint_bits: 128,
        fingerprint_seed: seed,
        collision_optimistic: o.collision,
    };
    let written = serde_json::to_string_pretty(&result)
        .map_err(|e| e.to_string())
        .and_then(|text| std::fs::write(path, text + "\n").map_err(|e| e.to_string()));
    if let Err(e) = written {
        eprintln!("kripke: cannot write the result to {}: {e}", path.display());
    }
}

/// TLC's string order (ROADMAP V2), from the specification's source and
/// the modules beside it; without it strings still compare, but not as in
/// TLC, which a warning says.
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

fn string_order(spec: &Path, config: &kripke_cfg::Config) -> Vec<String> {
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
            kripke_sany::tlc_string_order(&source, &kripke_eval::config_texts(config), &mut load)
        });
    computed.unwrap_or_else(|e| {
        println!(
            "Warning: TLC's string order not computed ({e}); strings and model values will not compare as in TLC."
        );
        Vec::new()
    })
}
