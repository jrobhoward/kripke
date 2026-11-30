//! TLC's command line, as kripke reads it.
//!
//! Options keep TLC's spelling and meaning (one dash; `-deadlock` turns
//! deadlock checking off), so scripts written for `java -jar tla2tools.jar`
//! run unchanged with `kripke` in its place. Defaults left unset here are
//! decided by the checker, as TLC's are (`-checkpoint` 30 minutes, `-depth`
//! 100 in simulation).

use std::ffi::OsString;
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::path::PathBuf;
use std::str::FromStr;

use kripke_check::{DotOptions, DumpOptions};

use crate::error::CliError;

/// The usage text printed by `-help`.
pub const USAGE: &str = "\
usage: kripke [options] SPEC[.tla]

Options (TLC's spelling and meaning):
  -config FILE        model configuration (default: SPEC.cfg)
  -workers N|auto     worker threads (default: 1)
  -deadlock           do not check for deadlock
  -checkpoint MIN     minutes between checkpoints (0: none)
  -metadir DIR        where checkpoints and spilled states go
  -recover DIR        resume the run checkpointed in DIR
  -simulate [num=N]   random simulation instead of exhaustive search
  -depth N            longest trace in simulation
  -fp N               fingerprint seed
  -fpmem F            share of physical memory, in (0, 1), for the set of
                      seen states before it goes to -metadir (default: 0.25)
  -seed N             random seed for simulation
  -dump [dot[,colorize][,actionlabels][,constrained]] FILE
                      write every state found to FILE.dump, or with dot the
                      state graph to FILE.dot in GraphViz's dot language
  -dumpTrace tla FILE write a counterexample found as a TLA+ module to FILE,
                      relative to the specification's directory (repeatable;
                      TLC's json is refused: TLC 2026.02.28 fails writing it)
  -continue           report every state that violates an invariant and go
                      on, rather than stop at the first
  -maxSetSize N       accepted; kripke's limit is 2^31 - 1 elements (see
                      docs/DESIGN.md, Differences from TLC)
  -inv EXPR           also check the state predicate EXPR as an invariant
                      (repeatable), after the configuration's
  -postCondition M!OP check OP of module M, which the specification then
                      extends, after the search, before the configuration's
                      POSTCONDITION
  -view               print a counterexample's states through VIEW
  -difftrace          print of a counterexample's states after the first only
                      the variables that changed (refused with ALIAS)
  -userFile FILE      write what Print and PrintT print to FILE instead
  -aril N             adjust the seed of a simulation's traces by N
  -fpbits N           accepted (0 to 30); no effect on kripke's set of states
  -gzip               accepted; no effect
  -lncheck MODE       accepted (default, final, seqfinal or off); kripke
                      checks liveness after the search, as TLC's final
  -teSpecOutDir DIR   accepted; kripke writes no trace-exploration module
  -noGenerateSpecTE   accepted; kripke writes no trace-exploration module
  -nowarning          print no warnings
  -help               this text
  -version            the version

Options of kripke's own:
  -result FILE        write the run's result as JSON to FILE
  -queuemem MB        megabytes of a level's waiting states kept in memory
                      before the rest go to -metadir (default: 1024)
  -reach P,~Q,...     reachability goals (not TLC's): state predicates the
                      specification defines, ~ negating one; each reported
                      with its shortest behavior or as not reached, the
                      search stopping once all are reached
  -xml FILE           read SANY's XML export from FILE, instead of kripke's
                      own front end or SANY
  -tui                a terminal view of the search and its result, with the
                      full output in kripke.out in the run's directory (see
                      -metadir); needs a terminal

Environment: KRIPKE_TLA_LIBRARY names directories of further modules,
separated as in PATH; KRIPKE_SANY_JAR names tla2tools.jar, to read modules
through SANY rather than kripke's own parser, and KRIPKE_JAVA the java to
run it with (default: java); NO_COLOR, set to anything, draws -tui without
colors.
";

/// How many worker threads to search with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Workers {
    /// This many.
    Count(NonZeroUsize),
    /// One per core.
    Auto,
}

/// How to explore the state space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Every reachable state, breadth first.
    Exhaustive,
    /// Random behaviors from the initial states.
    Simulate {
        /// How many behaviors (`num=`); without it, until stopped.
        traces: Option<NonZeroU64>,
    },
}

/// What to check and how: everything a `kripke SPEC` command line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckArgs {
    /// The specification, as given (with or without `.tla`).
    pub spec: PathBuf,
    /// `-config`.
    pub config: Option<PathBuf>,
    /// `-workers`.
    pub workers: Workers,
    /// False with `-deadlock`.
    pub check_deadlock: bool,
    /// `-checkpoint`, in minutes; 0 means none.
    pub checkpoint_minutes: Option<u32>,
    /// `-metadir`.
    pub metadir: Option<PathBuf>,
    /// `-recover`.
    pub recover: Option<PathBuf>,
    /// `-simulate`.
    pub mode: Mode,
    /// `-depth`.
    pub depth: Option<NonZeroU32>,
    /// `-fp`.
    pub fp: Option<u32>,
    /// `-fpmem`, in millionths of physical memory.
    pub fpmem: Option<u32>,
    /// `-queuemem`, in megabytes.
    pub queuemem: Option<u32>,
    /// `-seed`.
    pub seed: Option<i64>,
    /// `-result`: where to write the JSON result.
    pub result: Option<PathBuf>,
    /// `-xml`: SANY's export to read instead of kripke's own front end or
    /// SANY.
    pub xml: Option<PathBuf>,
    /// `-tui`: show the search in the terminal view.
    pub tui: bool,
    /// `-nowarning`: print none of TLC's warnings.
    pub no_warning: bool,
    /// `-reach P,~Q`: reachability goals (not TLC's).
    pub reach: Vec<String>,
    /// `-dump`: what to write and where.
    pub dump: Option<DumpOptions>,
    /// `-dumpTrace tla FILE`: where to write a counterexample as a module.
    pub dump_trace: Vec<PathBuf>,
    /// `-continue`: go on after an invariant's violation.
    pub continue_after: bool,
    /// `-maxSetSize`, as given (kripke's own limit stays).
    pub max_set_size: Option<NonZeroU64>,
    /// `-inv EXPR`: further invariants, as written.
    pub invariants: Vec<String>,
    /// `-postCondition M!OP`: the module and the operator.
    pub postcondition: Option<(String, String)>,
    /// `-view`: a counterexample's states printed through `VIEW`.
    pub view: bool,
    /// `-difftrace`: of a counterexample's states after the first, only
    /// the variables that changed.
    pub difftrace: bool,
    /// `-userFile FILE`: where `Print` and `PrintT` write instead.
    pub user_file: Option<PathBuf>,
    /// `-aril`: TLC's adjustment of a simulation's seed.
    pub aril: Option<i64>,
}

/// What a command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Check a specification (boxed: it is far larger than the others).
    Check(Box<CheckArgs>),
    /// Print the usage text.
    Help,
    /// Print the version.
    Version,
}

/// Options seen so far, before the specification is known.
#[derive(Debug)]
struct Options {
    config: Option<PathBuf>,
    workers: Workers,
    check_deadlock: bool,
    checkpoint_minutes: Option<u32>,
    metadir: Option<PathBuf>,
    recover: Option<PathBuf>,
    mode: Mode,
    depth: Option<NonZeroU32>,
    fp: Option<u32>,
    fpmem: Option<u32>,
    queuemem: Option<u32>,
    seed: Option<i64>,
    result: Option<PathBuf>,
    xml: Option<PathBuf>,
    tui: bool,
    no_warning: bool,
    reach: Vec<String>,
    dump: Option<DumpOptions>,
    dump_trace: Vec<PathBuf>,
    continue_after: bool,
    max_set_size: Option<NonZeroU64>,
    invariants: Vec<String>,
    postcondition: Option<(String, String)>,
    view: bool,
    difftrace: bool,
    user_file: Option<PathBuf>,
    aril: Option<i64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            config: None,
            workers: Workers::Count(NonZeroUsize::MIN),
            check_deadlock: true,
            checkpoint_minutes: None,
            metadir: None,
            recover: None,
            mode: Mode::Exhaustive,
            depth: None,
            fp: None,
            fpmem: None,
            queuemem: None,
            seed: None,
            result: None,
            xml: None,
            tui: false,
            no_warning: false,
            reach: Vec::new(),
            dump: None,
            dump_trace: Vec::new(),
            continue_after: false,
            max_set_size: None,
            invariants: Vec::new(),
            postcondition: None,
            view: false,
            difftrace: false,
            user_file: None,
            aril: None,
        }
    }
}

/// Reads a command line (without the program name).
///
/// # Errors
///
/// [`CliError`] for an unknown option, a missing or invalid value, a
/// missing or second specification, or options that conflict.
pub fn parse<I>(args: I) -> Result<Command, CliError>
where
    I: IntoIterator<Item = OsString>,
{
    let args = args
        .into_iter()
        .map(|a| {
            a.into_string()
                .map_err(|a| CliError::NotUtf8(a.to_string_lossy().into_owned()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut rest = args.into_iter().peekable();
    let mut options = Options::default();
    let mut spec = None;

    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "-h" | "-help" | "--help" => return Ok(Command::Help),
            "-version" | "--version" => return Ok(Command::Version),
            "-simulate" => {
                let spec_arg = rest.next_if(|next| is_simulate_spec(next));
                options.mode = Mode::Simulate {
                    traces: spec_arg
                        .as_deref()
                        .map(simulate_traces)
                        .transpose()?
                        .flatten(),
                };
            }
            option if option.starts_with('-') => apply(&mut options, option, &mut rest)?,
            _ if spec.is_some() => return Err(CliError::ExtraArgument(arg)),
            _ => spec = Some(PathBuf::from(arg)),
        }
    }

    let spec = spec.ok_or(CliError::MissingSpec)?;
    if options.recover.is_some() && matches!(options.mode, Mode::Simulate { .. }) {
        return Err(CliError::Conflict("-recover", "-simulate"));
    }
    if options.continue_after && matches!(options.mode, Mode::Simulate { .. }) {
        return Err(CliError::Conflict("-continue", "-simulate"));
    }
    if options.dump.is_some() && matches!(options.mode, Mode::Simulate { .. }) {
        return Err(CliError::Conflict("-dump", "-simulate"));
    }
    if options.dump.is_some() && options.recover.is_some() {
        return Err(CliError::Conflict("-dump", "-recover"));
    }
    Ok(Command::Check(Box::new(CheckArgs {
        spec,
        config: options.config,
        workers: options.workers,
        check_deadlock: options.check_deadlock,
        checkpoint_minutes: options.checkpoint_minutes,
        metadir: options.metadir,
        recover: options.recover,
        mode: options.mode,
        depth: options.depth,
        fp: options.fp,
        fpmem: options.fpmem,
        queuemem: options.queuemem,
        seed: options.seed,
        result: options.result,
        xml: options.xml,
        tui: options.tui,
        no_warning: options.no_warning,
        reach: options.reach,
        dump: options.dump,
        dump_trace: options.dump_trace,
        continue_after: options.continue_after,
        max_set_size: options.max_set_size,
        invariants: options.invariants,
        postcondition: options.postcondition,
        view: options.view,
        difftrace: options.difftrace,
        user_file: options.user_file,
        aril: options.aril,
    })))
}

/// Applies one option that is neither help, version nor `-simulate`,
/// taking its value from `rest` when it has one.
fn apply(
    options: &mut Options,
    option: &str,
    rest: &mut impl Iterator<Item = String>,
) -> Result<(), CliError> {
    match option {
        "-deadlock" => options.check_deadlock = false,
        "-noGenerateSpecTE" => {}
        "-nowarning" => options.no_warning = true,
        "-tui" if cfg!(feature = "tui") => options.tui = true,
        "-tui" => return Err(CliError::NotBuilt("-tui", "tui")),
        "-config" => options.config = Some(PathBuf::from(value(rest, "-config")?)),
        "-metadir" => options.metadir = Some(PathBuf::from(value(rest, "-metadir")?)),
        "-recover" => options.recover = Some(PathBuf::from(value(rest, "-recover")?)),
        "-result" => options.result = Some(PathBuf::from(value(rest, "-result")?)),
        "-reach" => options.reach.extend(
            value(rest, "-reach")?
                .split(',')
                .map(str::trim)
                .filter(|g| !g.is_empty())
                .map(str::to_owned),
        ),
        "-xml" => options.xml = Some(PathBuf::from(value(rest, "-xml")?)),
        "-continue" => options.continue_after = true,
        "-view" => options.view = true,
        "-difftrace" => options.difftrace = true,
        "-userFile" => options.user_file = Some(PathBuf::from(value(rest, "-userFile")?)),
        "-aril" => {
            options.aril = Some(number("-aril", &value(rest, "-aril")?, "a 64-bit integer")?);
        }
        // TLC's nesting of its fingerprint sets: no effect on kripke's.
        "-fpbits" => {
            let bits: u32 = number("-fpbits", &value(rest, "-fpbits")?, "a number from 0 to 30")?;
            if bits > 30 {
                return Err(CliError::InvalidValue {
                    option: "-fpbits",
                    value: bits.to_string(),
                    expected: "a number from 0 to 30",
                });
            }
        }
        // When TLC checks liveness: during the search and after it
        // (`default`), or after it only (`final`, `seqfinal`, `off`).
        // kripke checks it after the search whichever is given (DESIGN.md,
        // "Liveness").
        "-lncheck" => {
            let mode = value(rest, "-lncheck")?;
            if !matches!(
                mode.to_lowercase().as_str(),
                "default" | "final" | "seqfinal" | "off"
            ) {
                return Err(CliError::InvalidValue {
                    option: "-lncheck",
                    value: mode,
                    expected: "default, final, seqfinal or off",
                });
            }
        }
        // TLC's compression of its own files, and where it writes the
        // trace-exploration module kripke does not write: no effect.
        "-gzip" => {}
        "-teSpecOutDir" => {
            value(rest, "-teSpecOutDir")?;
        }
        "-terse" | "-dfid" | "-generate" | "-loadTrace" | "-cleanup" | "-tool" | "-coverage"
        | "-debugger" => return Err(refused(option)),
        "-dump" => options.dump = Some(dump(rest)?),
        "-dumpTrace" => {
            let format = value(rest, "-dumpTrace")?;
            let file = value(rest, "-dumpTrace")?;
            if format != "tla" {
                return Err(CliError::InvalidValue {
                    option: "-dumpTrace",
                    value: format,
                    expected: "tla (TLC 2026.02.28 fails writing json itself)",
                });
            }
            options.dump_trace.push(PathBuf::from(file));
        }
        "-maxSetSize" => {
            options.max_set_size = Some(number(
                "-maxSetSize",
                &value(rest, "-maxSetSize")?,
                "a positive number",
            )?);
        }
        "-inv" => options.invariants.push(value(rest, "-inv")?),
        "-postCondition" => {
            let given = value(rest, "-postCondition")?;
            let (module, op) = given
                .split_once('!')
                .filter(|(m, o)| !m.is_empty() && !o.is_empty())
                .ok_or_else(|| CliError::InvalidValue {
                    option: "-postCondition",
                    value: given.clone(),
                    expected: "Module!Operator",
                })?;
            options.postcondition = Some((module.to_owned(), op.to_owned()));
        }
        "-workers" => options.workers = workers(&value(rest, "-workers")?)?,
        "-checkpoint" => {
            options.checkpoint_minutes = Some(number(
                "-checkpoint",
                &value(rest, "-checkpoint")?,
                "minutes, 0 or more",
            )?);
        }
        "-depth" => {
            options.depth = Some(number(
                "-depth",
                &value(rest, "-depth")?,
                "a positive number",
            )?)
        }
        "-fp" => options.fp = Some(number("-fp", &value(rest, "-fp")?, "a number, 0 or more")?),
        "-fpmem" => options.fpmem = Some(fraction("-fpmem", &value(rest, "-fpmem")?)?),
        "-queuemem" => {
            options.queuemem = Some(number(
                "-queuemem",
                &value(rest, "-queuemem")?,
                "megabytes, 0 or more",
            )?);
        }
        "-seed" => {
            options.seed = Some(number("-seed", &value(rest, "-seed")?, "a 64-bit integer")?)
        }
        _ => return Err(CliError::UnknownOption(option.to_owned())),
    }
    Ok(())
}

/// The next argument, as the value of `option`.
fn value(
    rest: &mut impl Iterator<Item = String>,
    option: &'static str,
) -> Result<String, CliError> {
    rest.next().ok_or(CliError::MissingValue(option))
}

fn number<T: FromStr>(
    option: &'static str,
    value: &str,
    expected: &'static str,
) -> Result<T, CliError> {
    value.parse().map_err(|_| CliError::InvalidValue {
        option,
        value: value.to_owned(),
        expected,
    })
}

/// TLC's options kripke refuses by name, each with the reason.
fn refused(option: &str) -> CliError {
    let (option, why) = match option {
        "-terse" => (
            "-terse",
            "TLC prints a set it has not listed as written (SUBSET S, [S -> T]), and kripke lists some of those TLC does not",
        ),
        "-dfid" => (
            "-dfid",
            "depth-first iterative deepening is not implemented",
        ),
        "-generate" => (
            "-generate",
            "TLC's generation of random behaviors is not implemented",
        ),
        "-loadTrace" => (
            "-loadTrace",
            "a trace read from a file as a constraint is not implemented",
        ),
        "-cleanup" => (
            "-cleanup",
            "TLC empties its directory of runs; kripke's -metadir is one run's directory",
        ),
        "-tool" => ("-tool", "TLC's message codes are not implemented"),
        "-coverage" => (
            "-coverage",
            "counts of each subexpression's evaluations are not implemented",
        ),
        _ => ("-debugger", "TLC's debugger server is not implemented"),
    };
    CliError::Refused { option, why }
}

/// A share in (0, 1), in millionths.
fn fraction(option: &'static str, value: &str) -> Result<u32, CliError> {
    let invalid = || CliError::InvalidValue {
        option,
        value: value.to_owned(),
        expected: "a number between 0 and 1",
    };
    let x: f64 = value.parse().map_err(|_| invalid())?;
    if !(x > 0.0 && x < 1.0) {
        return Err(invalid());
    }
    Ok(((x * 1e6).round() as u32).clamp(1, 999_999))
}

fn workers(value: &str) -> Result<Workers, CliError> {
    if value == "auto" {
        return Ok(Workers::Auto);
    }
    number("-workers", value, "a positive number or auto").map(Workers::Count)
}

/// `-dump`'s value: a file, or `dot` with its choices and then a file, as
/// TLC reads them.
fn dump(rest: &mut impl Iterator<Item = String>) -> Result<DumpOptions, CliError> {
    let first = value(rest, "-dump")?;
    if first != "dot" && !first.starts_with("dot,") {
        return Ok(DumpOptions {
            path: PathBuf::from(first),
            dot: None,
        });
    }
    let mut dot = DotOptions::default();
    for choice in first.split(',').skip(1) {
        match choice {
            "colorize" => dot.colorize = true,
            "actionlabels" => dot.action_labels = true,
            "constrained" => dot.constrained = true,
            _ => {
                return Err(CliError::InvalidValue {
                    option: "-dump",
                    value: choice.to_owned(),
                    expected: "dot, then colorize, actionlabels or constrained",
                });
            }
        }
    }
    Ok(DumpOptions {
        path: PathBuf::from(value(rest, "-dump")?),
        dot: Some(dot),
    })
}

/// Whether the argument after `-simulate` is its `key=value` list rather
/// than the next option or the specification.
fn is_simulate_spec(arg: &str) -> bool {
    !arg.starts_with('-') && arg.contains('=')
}

/// The `num=` of a `-simulate` list such as `num=3000000`. Other keys
/// (TLC's `file=`, `stats=`) are refused until kripke supports them.
fn simulate_traces(list: &str) -> Result<Option<NonZeroU64>, CliError> {
    let mut traces = None;
    for item in list.split(',') {
        match item.split_once('=') {
            Some(("num", n)) => {
                traces = Some(number("-simulate", n, "num=N with N a positive number")?)
            }
            _ => {
                return Err(CliError::InvalidValue {
                    option: "-simulate",
                    value: item.to_owned(),
                    expected: "num=N (file= and stats= are not supported yet)",
                });
            }
        }
    }
    Ok(traces)
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod cli_tests;
