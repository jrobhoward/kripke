//! `kripke-puzzle`: puzzles solved by model checking.
//!
//! A puzzle's text becomes a TLA+ model whose invariant says the puzzle
//! is not solved; `kripke` refutes it, and the counterexample it gives is
//! the answer (docs/tutorials/).

#![forbid(unsafe_code)]

mod checker;
mod cube;
mod error;
#[cfg(unix)]
mod forward;
mod hanoi;
mod sudoku;

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

use checker::{Checker, Found};
use cube::{Cube, Metric, Turn};
use error::PuzzleError;
use hanoi::Spec;
use sudoku::{Grid, Order, Question};

const USAGE: &str = "\
usage: kripke-puzzle sudoku [options] FILE
       kripke-puzzle cube [options] FILE
       kripke-puzzle cube --count [--size N] [--quarter]
       kripke-puzzle cube --print-spec N
       kripke-puzzle hanoi [options] DISKS

FILE is the puzzle (`-` for standard input); a line starting with `#` is a
comment.

sudoku: 81 cells in rows, a digit each, or `.`, `0` or `_` for an empty
one; spaces, `|`, `-` and `+` are ignored.
  --unique        after solving, look for a second solution
  --order ORDER   which empty cell a step fills (the tutorial compares them):
                  tightest  one with the fewest digits that fit (the default)
                  first     the first by rows: more states on hard puzzles
                  any       any: every order of filling, far more states

cube: a scramble of a solved cube (`R U2 F'`), or the cube as it lies, six
faces each as a letter, a colon and its stickers row by row
(`U: WW WW  D: YY YY  F: GG GG  B: BB BB  L: OO OO  R: RR RR`). The answer
is a shortest sequence of turns.
  --size N        the size of a scrambled cube: 2 (the default) or 3
  --quarter       count quarter turns: a half turn is two steps
  --count         solve nothing: count the positions reachable from a solved
                  cube, and the turns the farthest needs
  --print-spec N  print the specification of a cube of size N and stop

hanoi: the Towers of Hanoi with DISKS disks, solved in the fewest moves.
  --spec SPEC     the specification (the tutorial compares them):
                  seq    tlaplus/Examples' HanoiSeq: three pegs, each a
                         sequence of disks (the default)
                  disks  HanoiDisks: the peg of each disk, any number of pegs
  --pegs P        the pegs (default 3); more than 3 needs --spec disks
  --count         solve nothing: count the states, and the moves the
                  farthest from the start needs
  --moves         list the moves however many (by default up to 31)

All:
  --kripke PATH   the kripke binary (default: KRIPKE_BIN, or kripke on PATH)
  --workers N     kripke's -workers (default: auto)
  --tui           show kripke's terminal view of each search (kripke -tui):
                  its pace, queue, levels and memory, then its result; a key
                  closes it, and the answer follows; without --keep, the
                  run's directory is kept under ~/.cache/kripke-puzzle/
  --keep DIR      write the model to DIR and leave it there
  -h, --help      this text

Exit status: 0 solved, 1 no solution, 2 an error.
";

/// Which puzzle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Puzzle {
    Sudoku,
    Cube,
    Hanoi,
}

/// The command line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Args {
    file: Option<String>,
    kripke: PathBuf,
    workers: String,
    keep: Option<PathBuf>,
    tui: bool,
    unique: bool,
    order: Order,
    size: usize,
    metric: Metric,
    count: bool,
    print_spec: Option<usize>,
    spec: Spec,
    pegs: u32,
    moves: bool,
}

fn size(text: &str) -> Result<usize> {
    match text {
        "2" => Ok(2),
        "3" => Ok(3),
        other => bail!("a cube's size is 2 or 3, not {other}"),
    }
}

/// Reads the arguments after the puzzle's name; `None` for `--help`.
fn parse_args(puzzle: Puzzle, args: &[String], kripke_bin: Option<String>) -> Result<Option<Args>> {
    let mut out = Args {
        file: None,
        kripke: PathBuf::from(kripke_bin.unwrap_or_else(|| "kripke".to_owned())),
        workers: "auto".to_owned(),
        keep: None,
        tui: false,
        unique: false,
        order: Order::Tightest,
        size: 2,
        metric: Metric::Face,
        count: false,
        print_spec: None,
        spec: Spec::Seq,
        pegs: 3,
        moves: false,
    };
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = || {
            rest.next()
                .cloned()
                .with_context(|| format!("{arg} needs a value"))
        };
        match (puzzle, arg.as_str()) {
            (_, "-h" | "--help") => return Ok(None),
            (_, "--kripke") => out.kripke = PathBuf::from(value()?),
            (_, "--workers") => out.workers = value()?,
            (_, "--keep") => out.keep = Some(PathBuf::from(value()?)),
            (_, "--tui") => out.tui = true,
            (Puzzle::Sudoku, "--unique") => out.unique = true,
            (Puzzle::Sudoku, "--order") => {
                let name = value()?;
                out.order = Order::named(&name)
                    .with_context(|| format!("--order {name}: tightest, first or any"))?;
            }
            (Puzzle::Cube, "--size") => out.size = size(&value()?)?,
            (Puzzle::Cube, "--quarter") => out.metric = Metric::Quarter,
            (Puzzle::Cube | Puzzle::Hanoi, "--count") => out.count = true,
            (Puzzle::Hanoi, "--spec") => {
                let name = value()?;
                out.spec =
                    Spec::named(&name).with_context(|| format!("--spec {name}: seq or disks"))?;
            }
            (Puzzle::Hanoi, "--pegs") => {
                let text = value()?;
                out.pegs = text
                    .parse()
                    .ok()
                    .filter(|p| (3..=10).contains(p))
                    .with_context(|| format!("--pegs {text}: 3 to 10"))?;
            }
            (Puzzle::Hanoi, "--moves") => out.moves = true,
            (Puzzle::Cube, "--print-spec") => out.print_spec = Some(size(&value()?)?),
            (_, "-") => out.file = Some(arg.clone()),
            (_, option) if option.starts_with('-') => bail!("unknown option {option}"),
            _ if out.file.is_some() => bail!("one FILE, not two"),
            _ => out.file = Some(arg.clone()),
        }
    }
    let needs_file = puzzle == Puzzle::Hanoi || !(out.count || out.print_spec.is_some());
    if needs_file && out.file.is_none() {
        bail!(if puzzle == Puzzle::Hanoi {
            "no number of DISKS given"
        } else {
            "no FILE given"
        });
    }
    if out.pegs != 3 && out.spec == Spec::Seq {
        bail!(
            "HanoiSeq has three pegs; --pegs {} needs --spec disks",
            out.pegs
        );
    }
    if !needs_file && out.file.is_some() {
        bail!("--count and --print-spec take no FILE");
    }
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

impl Args {
    fn checker(&self) -> Checker {
        Checker {
            kripke: self.kripke.clone(),
            workers: self.workers.clone(),
            tui: self.tui,
        }
    }

    /// Runs `work` in `--keep`'s directory, or in one removed afterwards.
    fn in_dir<T>(&self, work: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
        match &self.keep {
            Some(dir) => work(dir),
            None => {
                let scratch = tempfile::tempdir()?;
                work(scratch.path())
            }
        }
    }
}

/// One question to kripke about `given`, in `dir`.
fn ask_sudoku(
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

/// Solves the Sudoku: what to print, and whether it has a solution.
fn sudoku(args: &Args) -> Result<(String, bool)> {
    let file = args.file.as_deref().context("no FILE given")?;
    let given = Grid::parse(&read(file)?)?;
    let checker = args.checker();
    args.in_dir(|dir| {
        let mut out = String::new();
        let found = ask_sudoku(&checker, dir, &given, args.order, Question::Solve)?;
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
            let again = ask_sudoku(&checker, dir, &given, args.order, Question::Other(solved))?;
            match solution(&again)? {
                None => writeln!(out, "It is the only solution ({}).", states(&again))?,
                Some(other) => {
                    writeln!(out, "A second solution ({}):\n\n{other}", states(&again))?;
                }
            }
        }
        if let Some(dir) = &args.keep {
            writeln!(out, "The model is in {}.", dir.display())?;
        }
        Ok((out, true))
    })
}

/// The turns a counterexample takes, checked by making them: `None` when
/// the search ended without solving the cube.
fn turns_of(found: &Found, start: &Cube) -> Result<Option<Vec<Turn>>> {
    match found.verdict.as_str() {
        "invariant_violated" | "invariant_violated_initial" => {
            let mut cube = start.clone();
            let mut turns = Vec::new();
            for action in found.actions() {
                let turn = Turn::of_action(action)
                    .ok_or_else(|| PuzzleError::NotASolution(format!("no turn {action}")))?;
                cube = cube.turned(turn);
                turns.push(turn);
            }
            if !cube.is_solved() {
                return Err(PuzzleError::NotASolution(format!("it ends in\n{cube}")).into());
            }
            Ok(Some(turns))
        }
        "pass" => Ok(None),
        other => bail!("kripke's verdict is {other}"),
    }
}

/// Checks `cube`'s model in `dir`, to solve it or to count its positions.
fn ask_cube(
    checker: &Checker,
    dir: &Path,
    cube: &Cube,
    metric: Metric,
    solve: bool,
) -> Result<Found> {
    let spec = cube::spec(cube.n);
    checker.check(
        dir,
        cube::MODULE,
        &[
            (&format!("{}.tla", cube::spec_name(cube.n)), &spec),
            (&format!("{}.tla", cube::MODULE), &cube::module(cube)),
            (
                &format!("{}.cfg", cube::MODULE),
                &cube::config(metric, solve),
            ),
        ],
    )
}

/// Solves the cube, or counts its positions: what to print, and whether
/// it worked.
fn cube(args: &Args) -> Result<(String, bool)> {
    if let Some(n) = args.print_spec {
        return Ok((cube::spec(n), true));
    }
    let unit = match args.metric {
        Metric::Face => "turn",
        Metric::Quarter => "quarter turn",
    };
    let checker = args.checker();
    let mut out = String::new();
    if args.count {
        let found = args
            .in_dir(|dir| ask_cube(&checker, dir, &Cube::solved(args.size), args.metric, false))?;
        if found.verdict != "pass" {
            bail!("kripke's verdict is {}", found.verdict);
        }
        writeln!(
            out,
            "{} positions; the farthest from solved needs {} {unit}s ({:.2} s).",
            found.distinct,
            found.depth.saturating_sub(1),
            found.seconds
        )?;
        return Ok((out, true));
    }
    let file = args.file.as_deref().context("no FILE given")?;
    let start = Cube::parse(&read(file)?, args.size)?;
    let found = args.in_dir(|dir| ask_cube(&checker, dir, &start, args.metric, true))?;
    let Some(turns) = turns_of(&found, &start)? else {
        writeln!(
            out,
            "No solution: not a position of a cube ({}).",
            states(&found)
        )?;
        return Ok((out, false));
    };
    if turns.is_empty() {
        writeln!(out, "Already solved.")?;
    } else {
        let words: Vec<String> = turns.iter().map(Turn::to_string).collect();
        let s = if turns.len() == 1 { "" } else { "s" };
        writeln!(
            out,
            "Solved in {} {unit}{s}, the fewest ({}).\n\n{}",
            turns.len(),
            states(&found),
            words.join(" ")
        )?;
    }
    if let Some(dir) = &args.keep {
        writeln!(out, "The model is in {}.", dir.display())?;
    }
    Ok((out, true))
}

/// A number with its thousands apart: `14,348,907`.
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

/// The most moves listed without `--moves`.
const MOVES_LISTED: usize = 31;

/// Solves the towers, or counts their states: what to print, and whether
/// it worked.
fn hanoi(args: &Args) -> Result<(String, bool)> {
    let text = args.file.as_deref().context("no number of DISKS given")?;
    let disks: u32 = text
        .parse()
        .ok()
        .filter(|d| (1..=30).contains(d))
        .with_context(|| format!("DISKS is a number from 1 to 30, not {text}"))?;
    let puzzle = hanoi::Puzzle {
        disks,
        pegs: args.pegs,
    };
    let checker = args.checker();
    let files = puzzle.model(args.spec, !args.count);
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    let found = args.in_dir(|dir| checker.check(dir, args.spec.module(), &files))?;
    let mut out = String::new();
    let known = |n: Option<u64>| n.map_or_else(|| "unknown".to_owned(), grouped);
    if args.count {
        if found.verdict != "pass" {
            bail!("kripke's verdict is {}", found.verdict);
        }
        writeln!(
            out,
            "{} states ({} pegs to the power of {} disks: {}); the farthest from the start \
             needs {} moves ({:.2} s).",
            grouped(found.distinct),
            puzzle.pegs,
            puzzle.disks,
            known(puzzle.states()),
            grouped(found.depth.saturating_sub(1)),
            found.seconds
        )?;
        return Ok((out, puzzle.states() == Some(found.distinct)));
    }
    if found.verdict != "invariant_violated" {
        bail!("kripke's verdict is {}", found.verdict);
    }
    let states = found
        .trace
        .iter()
        .map(|step| hanoi::state(args.spec, step))
        .collect::<Result<Vec<_>, _>>()?;
    let moves = hanoi::moves(puzzle, &states)?;
    let fewest = puzzle.fewest_moves();
    let formula = if puzzle.pegs == 3 {
        format!("2^{} - 1", puzzle.disks)
    } else {
        "the Frame-Stewart number".to_owned()
    };
    let s = if moves.len() == 1 { "" } else { "s" };
    writeln!(
        out,
        "Solved in {} move{s}, the fewest ({formula} = {}; {} states, {:.2} s).",
        grouped(moves.len() as u64),
        known(fewest),
        grouped(found.distinct),
        found.seconds
    )?;
    if args.moves || moves.len() <= MOVES_LISTED {
        out.push('\n');
        for m in &moves {
            writeln!(out, "{m}")?;
        }
    }
    if let Some(dir) = &args.keep {
        writeln!(out, "The model is in {}.", dir.display())?;
    }
    Ok((out, fewest == Some(moves.len() as u64)))
}

/// A new directory for a run of `puzzle` with the view, kept:
/// `kripke-puzzle/<puzzle>-<seconds since 1970>-<process>` under the user's
/// cache (`XDG_CACHE_HOME`, or `.cache` in `HOME`).
fn run_dir(
    puzzle: &str,
    cache: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Result<PathBuf> {
    let base = match (cache, home) {
        (Some(c), _) if !c.is_empty() => PathBuf::from(c),
        (_, Some(h)) if !h.is_empty() => PathBuf::from(h).join(".cache"),
        _ => bail!("no directory for the run (XDG_CACHE_HOME or HOME), and no --keep DIR"),
    };
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let dir = base
        .join("kripke-puzzle")
        .join(format!("{puzzle}-{secs}-{}", std::process::id()));
    fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
    Ok(dir)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let kripke_bin = env::var("KRIPKE_BIN").ok();
    let run = match args.split_first() {
        Some((help, _)) if help == "-h" || help == "--help" => Ok((USAGE.to_owned(), true)),
        Some((name, rest)) => {
            let puzzle = match name.as_str() {
                "sudoku" => Ok(Puzzle::Sudoku),
                "cube" => Ok(Puzzle::Cube),
                "hanoi" => Ok(Puzzle::Hanoi),
                other => Err(anyhow::anyhow!("unknown puzzle {other}")),
            };
            puzzle.and_then(|puzzle| match parse_args(puzzle, rest, kripke_bin)? {
                None => Ok((USAGE.to_owned(), true)),
                Some(mut args) => {
                    // The view's summary names kripke.out in the run's
                    // directory, so a run with it keeps one.
                    if args.tui && args.keep.is_none() && args.print_spec.is_none() {
                        args.keep = Some(run_dir(
                            name,
                            env::var_os("XDG_CACHE_HOME"),
                            env::var_os("HOME"),
                        )?);
                    }
                    match puzzle {
                        Puzzle::Sudoku => sudoku(&args),
                        Puzzle::Cube => cube(&args),
                        Puzzle::Hanoi => hanoi(&args),
                    }
                }
            })
        }
        None => Err(anyhow::anyhow!(
            "no puzzle named (sudoku, cube or hanoi; --help)"
        )),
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
            // Stopped by a signal kripke was sent too: ended as it would
            // have ended this process, the scratch directory removed first.
            #[cfg(unix)]
            if let Some(error::Interrupted(signal)) = e.downcast_ref() {
                forward::end_as(*signal);
            }
            eprintln!("kripke-puzzle: {e:#}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod main_tests;
