//! `kripke-oracle`: runs a corpus's models with TLC or kripke, keeps the
//! results, and compares one checker's results with another's.

#![forbid(unsafe_code)]

use std::fs;
use std::io::{self, Write as _};
use std::path::{self, Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use kripke_oracle::compare::compare_expected;
use kripke_oracle::manifest::selected;
use kripke_oracle::random;
use kripke_oracle::run::{self, Settings};
use kripke_oracle::trace::{self, Step};
use kripke_oracle::variants;
use kripke_oracle::{
    Cache, Comparison, Corpus, Model, Oracle, Record, compare, exact_trace, load, with_traces,
};

#[derive(Debug, Parser)]
#[command(name = "kripke-oracle", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// List a corpus's models with their configuration and options.
    Models {
        #[command(flatten)]
        corpus: CorpusArgs,
    },
    /// Run a corpus's models with one checker, reusing recorded results.
    Run {
        #[command(flatten)]
        corpus: CorpusArgs,
        #[command(flatten)]
        checkers: CheckerArgs,
        #[command(flatten)]
        settings: SettingsArgs,
        /// The checker to run.
        #[arg(long, value_enum, default_value_t = Name::Tlc)]
        oracle: Name,
        /// Run again even when a usable record exists.
        #[arg(long)]
        rerun: bool,
    },
    /// Write variants of a corpus's passing models into a directory, with
    /// their manifest (`variants.toml`): level variants fail partway with
    /// one shortest counterexample, deadlock variants check deadlock where
    /// the configuration turned it off (docs/ROADMAP.md, C2).
    Variants {
        #[command(flatten)]
        corpus: CorpusArgs,
        /// The directory to write them into.
        #[arg(long)]
        out: PathBuf,
        /// Which variants: `level`, `deadlock`, `smaller` or `unfair`.
        #[arg(long, default_value = "level")]
        kind: VariantKind,
        /// The environment variable the manifest reads its root from.
        #[arg(long, default_value = "KRIPKE_CORPUS_VARIANTS")]
        root_env: String,
    },
    /// Write models made at random into a directory, with their manifest
    /// (`random.toml`), to be compared with TLC (docs/ROADMAP.md, C4, C7).
    Random {
        /// Which models: `expressions`, `ill-typed`, `specs`, `liveness`,
        /// `symmetry`, `community`, `instances` or `nested`.
        #[arg(long)]
        kind: RandomKind,
        /// The first seed.
        #[arg(long)]
        first: u64,
        /// The last seed.
        #[arg(long)]
        last: u64,
        /// The directory to write them into.
        #[arg(long)]
        out: PathBuf,
        /// An expressions model's expression alone, numbered from 0, to find
        /// which of the model's differs.
        #[arg(long)]
        only: Option<usize>,
        /// The environment variable the manifest reads its root from.
        #[arg(long, default_value = "KRIPKE_CORPUS_RANDOM")]
        root_env: String,
    },
    /// Compare a candidate's recorded results with a reference's.
    Compare {
        #[command(flatten)]
        corpus: CorpusArgs,
        #[command(flatten)]
        checkers: CheckerArgs,
        #[command(flatten)]
        settings: SettingsArgs,
        /// The checker whose results are taken as right, or `manifest`:
        /// the results the corpus records (tlaplus/Examples).
        #[arg(long, value_enum, default_value_t = Name::Tlc)]
        reference: Name,
        /// The checker compared with it.
        #[arg(long, value_enum, default_value_t = Name::Kripke)]
        candidate: Name,
        /// Run models that have no usable record, instead of reporting
        /// them as missing.
        #[arg(long)]
        run_missing: bool,
    },
}

#[derive(Debug, Args)]
struct CorpusArgs {
    /// The corpus manifest (TOML).
    #[arg(long)]
    corpus: PathBuf,
    /// The corpus's root directory, instead of its environment variable.
    #[arg(long)]
    root: Option<PathBuf>,
    /// Only models whose name contains this text, or is exactly what
    /// follows a leading `=` (repeatable; any match).
    #[arg(long = "filter")]
    filters: Vec<String>,
    /// Only models whose corpus records that TLC took at most this many
    /// seconds (tlaplus/Examples' `runtime`).
    #[arg(long)]
    max_runtime: Option<u64>,
    /// Where records are kept (default: KRIPKE_ORACLE_CACHE, else
    /// $XDG_CACHE_HOME/kripke/oracle, else ~/.cache/kripke/oracle).
    #[arg(long)]
    cache: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct CheckerArgs {
    /// TLC's tla2tools.jar.
    #[arg(long, env = "KRIPKE_TLC_JAR")]
    tlc_jar: Option<PathBuf>,
    /// The java that runs TLC.
    #[arg(long, default_value = "java")]
    java: PathBuf,
    /// TLC's heap (-Xmx), such as 12g.
    #[arg(long)]
    heap: Option<String>,
    /// Jars beside tla2tools.jar on TLC's class path (CommunityModules),
    /// separated as PATH is.
    #[arg(long, env = "KRIPKE_TLC_CLASS_PATH")]
    tlc_class_path: Option<std::ffi::OsString>,
    /// SANY's library path for TLC (-DTLA-Library), separated as PATH is.
    /// A variable of its own, so that kripke's `KRIPKE_TLA_LIBRARY` does
    /// not change which TLC records are reused.
    #[arg(long, env = "KRIPKE_TLC_LIBRARY")]
    tlc_library: Option<std::ffi::OsString>,
    /// The kripke binary.
    #[arg(long, env = "KRIPKE_BIN", default_value = "target/release/kripke")]
    kripke: PathBuf,
    /// The manyan binary (REFERENCES.md), a second oracle.
    #[arg(long, env = "KRIPKE_MANYAN")]
    manyan: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct SettingsArgs {
    /// Worker threads (part of a record's key).
    #[arg(long, default_value_t = 1)]
    workers: usize,
    /// Seconds before a run is stopped and recorded as a timeout.
    #[arg(long, default_value_t = 600)]
    timeout: u64,
    /// Run checkers under `nice -n LEVEL`.
    #[arg(long)]
    nice: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Name {
    Tlc,
    Kripke,
    Manyan,
    /// The results a corpus records, as a reference only.
    Manifest,
}

impl CheckerArgs {
    fn oracle(&self, name: Name) -> Result<Oracle> {
        // Checkers run in the specification's directory, so files given
        // relative to this one are made absolute; `java` is looked up on
        // PATH as given.
        Ok(match name {
            Name::Tlc => {
                let jar = self
                    .tlc_jar
                    .as_deref()
                    .context("TLC needs --tlc-jar or KRIPKE_TLC_JAR")?;
                Oracle::Tlc {
                    java: self.java.clone(),
                    jar: absolute(jar)?,
                    heap: self.heap.clone(),
                    class_path: self
                        .tlc_class_path
                        .as_deref()
                        .map(|p| std::env::split_paths(p).map(|j| absolute(&j)).collect())
                        .transpose()?
                        .unwrap_or_default(),
                    library: self.tlc_library.clone(),
                }
            }
            Name::Kripke => Oracle::Kripke {
                binary: absolute(&self.kripke)?,
            },
            Name::Manyan => {
                let binary = self
                    .manyan
                    .as_deref()
                    .context("manyan needs --manyan or KRIPKE_MANYAN")?;
                Oracle::Manyan {
                    binary: absolute(binary)?,
                }
            }
            Name::Manifest => {
                bail!("manifest names the results a corpus records: a reference, not a checker")
            }
        })
    }
}

impl SettingsArgs {
    fn settings(&self) -> Result<Settings> {
        if self.workers == 0 {
            bail!("--workers must be at least 1");
        }
        Ok(Settings {
            workers: self.workers,
            timeout: Duration::from_secs(self.timeout),
            nice: self.nice,
        })
    }
}

impl CorpusArgs {
    fn load(&self) -> Result<(Corpus, Vec<Model>, Cache)> {
        let corpus = load(&self.corpus, self.root.as_deref())?;
        let models = corpus
            .models
            .iter()
            .filter(|m| selected(&m.id, &self.filters))
            .filter(|m| {
                self.max_runtime.is_none_or(|max| {
                    m.expected
                        .as_ref()
                        .and_then(|e| e.runtime)
                        .is_some_and(|r| r <= max)
                })
            })
            .cloned()
            .collect();
        let root = match &self.cache {
            Some(dir) => dir.clone(),
            None => Cache::default_root()
                .context("no cache directory: pass --cache or set KRIPKE_ORACLE_CACHE")?,
        };
        Ok((corpus, models, Cache::new(root)))
    }
}

fn absolute(path: &Path) -> Result<PathBuf> {
    path::absolute(path).with_context(|| path.display().to_string())
}

/// A count with thousands separators.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn summary_line(record: &Record, cached: bool) -> String {
    let distinct = record
        .outcome
        .distinct
        .map_or_else(|| "-".to_owned(), grouped);
    let depth = record
        .outcome
        .depth
        .map_or_else(|| "-".to_owned(), |d| d.to_string());
    format!(
        "{:<34} {:<40} {:>15} distinct  depth {:>4}  {:>9.1} s  {}",
        record.model,
        record.outcome.verdict.to_string(),
        distinct,
        depth,
        record.seconds,
        if cached { "recorded" } else { "ran" }
    )
}

fn cmd_models(corpus: &CorpusArgs) -> Result<ExitCode> {
    let (corpus, models, _) = corpus.load()?;
    println!("corpus {} at {}", corpus.name, corpus.root.display());
    for model in &models {
        let spec = model.spec.strip_prefix(&corpus.root).unwrap_or(&model.spec);
        let expected = model.expected.as_ref().map_or_else(String::new, |e| {
            let distinct = e
                .distinct
                .map_or_else(String::new, |d| format!(", {} distinct", grouped(d)));
            format!("  [TLC: {}{distinct}]", e.result)
        });
        println!(
            "{:<34} {:<40} {}{expected}",
            model.id,
            spec.display(),
            model.options.join(" ")
        );
    }
    println!("{} models", models.len());
    Ok(ExitCode::SUCCESS)
}

/// The kinds of models `kripke-oracle random` writes.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum RandomKind {
    /// Constant expressions typed so that most evaluate, 50 a model.
    Expressions,
    /// Constant expressions with subexpressions of other kinds, 4 a model.
    IllTyped,
    /// Specifications with an invariant.
    Specs,
    /// Specifications with fairness and temporal properties.
    Liveness,
    /// Specifications over model values, with `SYMMETRY`.
    Symmetry,
    /// Constant expressions with the CommunityModules' operators, 20 a
    /// model.
    Community,
    /// Specifications of two instances of a module written beside each.
    Instances,
    /// Specifications over nested values changed by `EXCEPT` paths.
    Nested,
}

fn cmd_random(
    kind: RandomKind,
    seeds: (u64, u64),
    only: Option<usize>,
    out: &Path,
    root_env: &str,
) -> Result<ExitCode> {
    let kind = match kind {
        RandomKind::Expressions => random::Kind::Expressions,
        RandomKind::IllTyped => random::Kind::IllTyped,
        RandomKind::Specs => random::Kind::Specs,
        RandomKind::Liveness => random::Kind::Liveness,
        RandomKind::Symmetry => random::Kind::Symmetry,
        RandomKind::Community => random::Kind::Community,
        RandomKind::Instances => random::Kind::Instances,
        RandomKind::Nested => random::Kind::Nested,
    };
    let n = random::write(kind, seeds, only, out, root_env)?;
    println!("{n} models in {}", out.display());
    Ok(ExitCode::SUCCESS)
}

/// The kinds of variants `kripke-oracle variants` writes.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum VariantKind {
    /// Made to fail at half the recorded depth.
    Level,
    /// Deadlock checked where the configuration turned it off.
    Deadlock,
    /// Each integer constant of at least 2 made one less.
    Smaller,
    /// The specification's fairness taken out, where it has properties.
    Unfair,
}

fn cmd_variants(
    corpus: &CorpusArgs,
    out: &Path,
    kind: VariantKind,
    root_env: &str,
) -> Result<ExitCode> {
    let (_, models, _) = corpus.load()?;
    let out = variants::prepare(out)?;
    let mut written = Vec::new();
    for model in &models {
        let w = match kind {
            VariantKind::Level => variants::write_level(model, &out)?,
            VariantKind::Deadlock => variants::write_deadlock(model, &out)?,
            VariantKind::Smaller => variants::write_smaller(model, &out)?,
            VariantKind::Unfair => variants::write_unfair(model, &out)?,
        };
        if let Some(w) = w {
            written.push(w);
        }
    }
    let manifest = out.join("variants.toml");
    fs::write(&manifest, variants::manifest(&written, root_env))
        .with_context(|| format!("writing {}", manifest.display()))?;
    println!(
        "{} variants of {} models in {}",
        written.len(),
        models.len(),
        out.display()
    );
    Ok(ExitCode::SUCCESS)
}

fn cmd_run(
    corpus: &CorpusArgs,
    checkers: &CheckerArgs,
    settings: &SettingsArgs,
    name: Name,
    rerun: bool,
) -> Result<ExitCode> {
    let (corpus, models, cache) = corpus.load()?;
    let oracle = checkers.oracle(name)?;
    let settings = settings.settings()?;
    for model in &models {
        eprint!("{} ...\r", model.id);
        io::stderr().flush().ok();
        let ran = run::run(&oracle, &corpus.name, model, settings, &cache, rerun)
            .with_context(|| format!("model {}", model.id))?;
        println!("{}", summary_line(&ran.record, ran.cached));
        if let Some((dir, why)) = ran.leftover {
            eprintln!(
                "warning: scratch directory {} left behind: {why}",
                dir.display()
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The counterexample of a recorded run, read from its output; `None`,
/// with a warning, when the output cannot be read.
fn steps(cache: &Cache, record: &Record) -> Option<Vec<Step>> {
    let path = cache.log_path(&record.corpus, &record.model, &record.oracle, &record.key);
    match fs::read_to_string(&path) {
        Ok(text) => Some(trace::read(&text)),
        Err(why) => {
            eprintln!(
                "warning: {}: counterexample not compared: {why}",
                path.display()
            );
            None
        }
    }
}

fn cmd_compare(
    corpus: &CorpusArgs,
    checkers: &CheckerArgs,
    settings: &SettingsArgs,
    names: (Name, Name),
    run_missing: bool,
) -> Result<ExitCode> {
    let (corpus, models, cache) = corpus.load()?;
    // `None`: the corpus's recorded results are the reference.
    let reference = match names.0 {
        Name::Manifest => None,
        name => Some(checkers.oracle(name)?),
    };
    let candidate = checkers.oracle(names.1)?;
    let settings = settings.settings()?;
    let (mut same, mut different, mut incomparable, mut missing) = (0, 0, 0, 0);

    for model in &models {
        let fetch = |oracle: &Oracle| -> Result<Option<Record>> {
            Ok(if run_missing {
                Some(run::run(oracle, &corpus.name, model, settings, &cache, false)?.record)
            } else {
                run::lookup(oracle, &corpus.name, model, settings, &cache)?
            })
        };
        let c = fetch(&candidate)?;
        let (comparison, verdict) = match &reference {
            Some(oracle) => {
                let r = fetch(oracle)?;
                match (&r, &c) {
                    (Some(r), Some(c)) => {
                        let compared = compare(&r.outcome, &c.outcome, settings.workers);
                        let compared = match (steps(&cache, r), steps(&cache, c)) {
                            (Some(rs), Some(cs)) => with_traces(
                                compared,
                                &rs,
                                &cs,
                                exact_trace(&r.outcome, settings.workers),
                            ),
                            _ => compared,
                        };
                        (compared, r.outcome.verdict.to_string())
                    }
                    _ => {
                        let absent: Vec<_> = [(oracle, r.is_none()), (&candidate, c.is_none())]
                            .iter()
                            .filter(|(_, none)| *none)
                            .map(|(o, _)| o.name())
                            .collect();
                        println!(
                            "{:<34} missing: no record from {}",
                            model.id,
                            absent.join(" or ")
                        );
                        missing += 1;
                        continue;
                    }
                }
            }
            None => match (&model.expected, &c) {
                (Some(e), Some(c)) => (compare_expected(e, &c.outcome), e.result.to_string()),
                (None, _) => {
                    println!("{:<34} missing: no recorded result", model.id);
                    missing += 1;
                    continue;
                }
                (_, None) => {
                    println!(
                        "{:<34} missing: no record from {}",
                        model.id,
                        candidate.name()
                    );
                    missing += 1;
                    continue;
                }
            },
        };
        match comparison {
            Comparison::Same { notes } => {
                same += 1;
                let notes: Vec<_> = notes.iter().map(ToString::to_string).collect();
                let suffix = if notes.is_empty() {
                    String::new()
                } else {
                    format!("  (note: {})", notes.join("; "))
                };
                println!("{:<34} same: {verdict}{suffix}", model.id);
            }
            Comparison::Different { differences, .. } => {
                different += 1;
                let diffs: Vec<_> = differences.iter().map(ToString::to_string).collect();
                println!("{:<34} DIFFERENT: {}", model.id, diffs.join("; "));
            }
            Comparison::Incomparable(why) => {
                incomparable += 1;
                println!("{:<34} not compared: {why}", model.id);
            }
        }
    }
    println!(
        "{} against {}: {same} same, {different} different, {incomparable} not compared, {missing} missing",
        candidate.name(),
        reference
            .as_ref()
            .map_or("the recorded results", Oracle::name)
    );
    Ok(if different > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match &cli.command {
        Cmd::Models { corpus } => cmd_models(corpus),
        Cmd::Run {
            corpus,
            checkers,
            settings,
            oracle,
            rerun,
        } => cmd_run(corpus, checkers, settings, *oracle, *rerun),
        Cmd::Variants {
            corpus,
            out,
            kind,
            root_env,
        } => cmd_variants(corpus, out, *kind, root_env),
        Cmd::Random {
            kind,
            first,
            last,
            out,
            only,
            root_env,
        } => cmd_random(*kind, (*first, *last), *only, out, root_env),
        Cmd::Compare {
            corpus,
            checkers,
            settings,
            reference,
            candidate,
            run_missing,
        } => cmd_compare(
            corpus,
            checkers,
            settings,
            (*reference, *candidate),
            *run_missing,
        ),
    };
    result.unwrap_or_else(|e| {
        eprintln!("kripke-oracle: {e:#}");
        ExitCode::from(2)
    })
}
