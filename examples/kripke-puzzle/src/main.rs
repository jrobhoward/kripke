//! `kripke-puzzle`: puzzles solved by model checking.
//!
//! A puzzle's text becomes a TLA+ model whose invariant says the puzzle
//! is not solved; `kripke` refutes it, and the counterexample it gives is
//! the answer (docs/tutorials/).

#![forbid(unsafe_code)]

mod checker;
mod error;
mod sudoku;

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

use checker::{Checker, Found};
use sudoku::{Grid, Order, Question};

const USAGE: &str = "\
usage: kripke-puzzle sudoku [options] FILE

Solves the Sudoku in FILE (`-` for standard input): 81 cells in rows, a
digit each, or `.`, `0` or `_` for an empty one; spaces, `|`, `-`, `+` and
lines starting with `#` are ignored.

Options:
  --unique        after solving, look for a second solution
  --order ORDER   which empty cell a step fills (the tutorial compares them):
                  tightest  one with the fewest digits that fit (the default)
                  first     the first by rows: more states on hard puzzles
                  any       any: every order of filling, far more states
  --kripke PATH   the kripke binary (default: KRIPKE_BIN, or kripke on PATH)
  --workers N     kripke's -workers (default: auto)
  --keep DIR      write the model to DIR and leave it there
  -h, --help      this text

Exit status: 0 solved, 1 no solution, 2 an error.
";

/// The command line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Args {
    file: String,
    unique: bool,
    order: Order,
    kripke: PathBuf,
    workers: String,
    keep: Option<PathBuf>,
}

/// Reads the arguments after `sudoku`; `None` for `--help`.
fn parse_args(args: &[String], kripke_bin: Option<String>) -> Result<Option<Args>> {
    let mut out = Args {
        file: String::new(),
        unique: false,
        order: Order::Tightest,
        kripke: PathBuf::from(kripke_bin.unwrap_or_else(|| "kripke".to_owned())),
        workers: "auto".to_owned(),
        keep: None,
    };
    let mut file = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = || {
            rest.next()
                .cloned()
                .with_context(|| format!("{arg} needs a value"))
        };
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--unique" => out.unique = true,
            "--order" => {
                let name = value()?;
                out.order = Order::named(&name)
                    .with_context(|| format!("--order {name}: tightest, first or any"))?;
            }
            "--kripke" => out.kripke = PathBuf::from(value()?),
            "--workers" => out.workers = value()?,
            "--keep" => out.keep = Some(PathBuf::from(value()?)),
            "-" => file = Some(arg.clone()),
            option if option.starts_with('-') => bail!("unknown option {option}"),
            _ if file.is_some() => bail!("one FILE, not two"),
            _ => file = Some(arg.clone()),
        }
    }
    out.file = file.context("no FILE given")?;
    Ok(Some(out))
}

fn read(file: &str) -> Result<String> {
    if file == "-" {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text)?;
        Ok(text)
    } else {
        fs::read_to_string(file).with_context(|| file.to_owned())
    }
}

fn states(found: &Found) -> String {
    let s = if found.distinct == 1 { "" } else { "s" };
    format!("{} state{s}, {:.2} s", found.distinct, found.seconds)
}

/// One question to kripke about `given`, in `dir`.
fn ask(
    checker: &Checker,
    dir: &Path,
    given: &Grid,
    order: Order,
    question: Question,
) -> Result<Found> {
    let module = sudoku::module(given, question);
    let config = sudoku::config(order, question);
    checker.check(
        dir,
        sudoku::MODULE,
        &[
            ("Sudoku.tla", sudoku::SPEC),
            (&format!("{}.tla", sudoku::MODULE), &module),
            (&format!("{}.cfg", sudoku::MODULE), &config),
        ],
    )
}

/// The full grid a counterexample ends in; `None` when the search ended
/// without one.
fn solution(found: &Found) -> Result<Option<Grid>> {
    match found.verdict.as_str() {
        "invariant_violated" | "invariant_violated_initial" => {
            let json = found.last("grid").context("the trace has no grid")?;
            let grid = Grid::from_json(json)?;
            // The model's own rules made it; checked again here, so that an
            // answer printed is one this program vouches for.
            if !grid.is_full() || grid.conflict().is_some() {
                bail!("kripke's counterexample does not end in a solved grid:\n{grid}");
            }
            Ok(Some(grid))
        }
        "pass" => Ok(None),
        other => bail!("kripke's verdict is {other}"),
    }
}

/// Solves the puzzle: what to print, and whether it has a solution.
fn sudoku(args: &Args) -> Result<(String, bool)> {
    let given = Grid::parse(&read(&args.file)?)?;
    let checker = Checker {
        kripke: args.kripke.clone(),
        workers: args.workers.clone(),
    };
    let scratch;
    let dir = match &args.keep {
        Some(dir) => dir.as_path(),
        None => {
            scratch = tempfile::tempdir()?;
            scratch.path()
        }
    };

    let mut out = String::new();
    let found = ask(&checker, dir, &given, args.order, Question::Solve)?;
    let Some(solved) = solution(&found)? else {
        writeln!(out, "No solution ({}).", states(&found))?;
        return Ok((out, false));
    };
    writeln!(
        out,
        "Solved: {} empty cells, {}.\n\n{solved}",
        given.empty(),
        states(&found)
    )?;
    if args.unique {
        let again = ask(&checker, dir, &given, args.order, Question::Other(solved))?;
        match solution(&again)? {
            None => writeln!(out, "It is the only solution ({}).", states(&again))?,
            Some(other) => writeln!(out, "A second solution ({}):\n\n{other}", states(&again))?,
        }
    }
    if let Some(dir) = &args.keep {
        writeln!(out, "The model is in {}.", dir.display())?;
    }
    Ok((out, true))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let parsed = match args.split_first() {
        Some((puzzle, rest)) if puzzle == "sudoku" => parse_args(rest, env::var("KRIPKE_BIN").ok()),
        Some((help, _)) if help == "-h" || help == "--help" => Ok(None),
        Some((other, _)) => Err(anyhow::anyhow!("unknown puzzle {other}")),
        None => Err(anyhow::anyhow!("no puzzle named")),
    };
    let run = match parsed {
        Ok(Some(args)) => sudoku(&args),
        Ok(None) => Ok((USAGE.to_owned(), true)),
        Err(e) => Err(e),
    };
    match run {
        Ok((text, solved)) => {
            // A reader that stops early (`| head`) is not an error.
            let _ = io::stdout().write_all(text.as_bytes());
            if solved {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("kripke-puzzle: {e:#}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod main_tests;
