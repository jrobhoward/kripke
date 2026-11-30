//! Models made to fail from models that pass, so that counterexamples and
//! their rebuilding are compared as often as passing searches are
//! (docs/ROADMAP.md, C2).
//!
//! A level variant extends a passing model with the invariant
//! `TLCGet("level") < d`, `d` half its recorded depth: the search stops
//! partway, at the first state of depth `d` in breadth-first order, with one
//! shortest counterexample, which the comparison then reads step by step.
//! A deadlock variant checks a passing model whose configuration turns
//! deadlock checking off (`CHECK_DEADLOCK FALSE`) with it on: where the
//! model can deadlock, both stop at the first deadlocked state in
//! breadth-first order, with its shortest counterexample.
//!
//! A smaller variant gives each constant that the configuration sets to an
//! integer of at least 2 one less: a state space neither checker has
//! been compared on.
//!
//! Each variant lives in a directory of its own, the original's files
//! linked into it beside the wrapper (for a level variant) and its
//! configuration, so that the wrapper extends the original as a module
//! beside it.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::OracleError;
use crate::examples::ExpectedResult;
use crate::manifest::Model;

/// The name of the invariant a level variant adds.
pub const INVARIANT: &str = "C2Level";

/// The depth at which a model of recorded depth `depth` is made to fail:
/// half of it, and at least 2, so that the counterexample has a step.
#[must_use]
pub fn fail_at(depth: u64) -> u64 {
    (depth / 2).max(2)
}

/// The module name of the wrapper of a configuration named `stem`.
#[must_use]
pub fn wrapper_name(stem: &str) -> String {
    let safe: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("C2_{safe}")
}

/// The wrapper module: `module`'s, with the invariant that fails at depth
/// `at`.
#[must_use]
pub fn wrapper(name: &str, module: &str, at: u64) -> String {
    format!(
        "---- MODULE {name} ----\n\
         \\* {module} with an invariant that fails at depth {at} (docs/ROADMAP.md, C2).\n\
         EXTENDS {module}, TLC\n\
         {INVARIANT} == TLCGet(\"level\") < {at}\n\
         ====\n"
    )
}

/// The wrapper's configuration: the original's, with the invariant.
#[must_use]
pub fn config(original: &str) -> String {
    format!("{original}\nINVARIANT {INVARIANT}\n")
}

/// The deadlock variant's configuration: `original` with deadlock
/// checking turned on, `None` when no `CHECK_DEADLOCK FALSE` turns it off
/// outside a comment.
#[must_use]
pub fn deadlock_config(original: &str) -> Option<String> {
    const KEY: &str = "CHECK_DEADLOCK";
    let mut from = 0;
    while let Some(found) = original[from..].find(KEY) {
        let at = from + found;
        from = at + KEY.len();
        let line_start = original[..at].rfind('\n').map_or(0, |i| i + 1);
        let commented = original[line_start..at].contains("\\*")
            || original[..at].matches("(*").count() > original[..at].matches("*)").count();
        let rest = &original[from..];
        let value = rest.trim_start();
        if commented || !value.starts_with("FALSE") {
            continue;
        }
        let value_at = from + (rest.len() - value.len());
        let mut changed = original.to_owned();
        changed.replace_range(value_at..value_at + "FALSE".len(), "TRUE");
        return Some(changed);
    }
    None
}

/// The smaller variant's configuration: `original` with each constant
/// given an integer of at least 2 (`N = 3`) given one less, outside
/// comments; `None` when there is none.
#[must_use]
pub fn smaller_config(original: &str) -> Option<String> {
    // Identifiers, `=` and numbers outside comments, with their places.
    let chars: Vec<(usize, char)> = original.char_indices().collect();
    let mut tokens: Vec<(usize, usize, &str)> = Vec::new();
    let (mut i, mut depth) = (0, 0usize);
    while i < chars.len() {
        let (at, c) = chars[i];
        let next = chars.get(i + 1).map(|&(_, c)| c);
        match (c, next) {
            ('(', Some('*')) => {
                depth += 1;
                i += 2;
            }
            ('*', Some(')')) if depth > 0 => {
                depth -= 1;
                i += 2;
            }
            _ if depth > 0 => i += 1,
            ('\\', Some('*')) => {
                while i < chars.len() && chars[i].1 != '\n' {
                    i += 1;
                }
            }
            _ if c.is_ascii_alphanumeric() || c == '_' => {
                let start = i;
                while i < chars.len() && (chars[i].1.is_ascii_alphanumeric() || chars[i].1 == '_') {
                    i += 1;
                }
                let end = chars.get(i).map_or(original.len(), |&(at, _)| at);
                tokens.push((at, end, &original[chars[start].0..end]));
            }
            _ if c.is_whitespace() => i += 1,
            _ => {
                tokens.push((at, at + c.len_utf8(), &original[at..at + c.len_utf8()]));
                i += 1;
            }
        }
    }
    let mut changes = Vec::new();
    for w in tokens.windows(3) {
        let [(_, _, name), (_, _, "="), (start, end, value)] = w else {
            continue;
        };
        let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
        if let (true, Ok(n)) = (is_name, value.parse::<u64>())
            && n >= 2
        {
            changes.push((*start, *end, n - 1));
        }
    }
    if changes.is_empty() {
        return None;
    }
    let mut changed = original.to_owned();
    for (start, end, n) in changes.into_iter().rev() {
        changed.replace_range(start..end, &n.to_string());
    }
    Some(changed)
}

/// A variant written: its directory (relative to the output), the module
/// it checks, its configuration's name, and the Java properties TLC needs
/// for the original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// The variant's directory, relative to where variants are written.
    pub dir: String,
    /// The module it checks: the wrapper of a level variant, the original
    /// of a deadlock variant.
    pub spec: String,
    /// Its configuration's name.
    pub name: String,
    /// The original model's Java properties for TLC.
    pub tlc_properties: Vec<String>,
}

/// The level variant of `model` written into `out/<model id>`, when the
/// model passes, its recorded depth is at least 4 and its configuration is
/// beside its module; `None` otherwise.
///
/// # Errors
///
/// [`OracleError::Io`] when a file cannot be read, written or linked.
pub fn write_level(model: &Model, out: &Path) -> Result<Option<Written>, OracleError> {
    let Some(expected) = &model.expected else {
        return Ok(None);
    };
    let (ExpectedResult::Pass, Some(depth)) = (expected.result, expected.depth) else {
        return Ok(None);
    };
    let (Some(dir), Some(stem), Some(module)) = (
        model.spec.parent(),
        model.config.file_stem().and_then(|s| s.to_str()),
        model.spec.file_stem().and_then(|s| s.to_str()),
    ) else {
        return Ok(None);
    };
    if depth < 4 || model.config.parent() != Some(dir) {
        return Ok(None);
    }
    let name = wrapper_name(stem);
    let target = link_dir(dir, &out.join(&model.id))?;
    let original = fs::read_to_string(&model.config).map_err(OracleError::io(&model.config))?;
    let tla = target.join(format!("{name}.tla"));
    fs::write(&tla, wrapper(&name, module, fail_at(depth))).map_err(OracleError::io(&tla))?;
    let cfg = target.join(format!("{name}.cfg"));
    fs::write(&cfg, config(&original)).map_err(OracleError::io(&cfg))?;
    Ok(Some(Written {
        dir: model.id.clone(),
        spec: name.clone(),
        name,
        tlc_properties: model.tlc_properties.clone(),
    }))
}

/// The deadlock variant of `model` written into `out/<model id>`, when the
/// model passes, its configuration is beside its module and turns
/// deadlock checking off; `None` otherwise.
///
/// # Errors
///
/// [`OracleError::Io`] when a file cannot be read, written or linked.
pub fn write_deadlock(model: &Model, out: &Path) -> Result<Option<Written>, OracleError> {
    write_changed(model, out, "C2D", deadlock_config)
}

/// The smaller variant of `model` written into `out/<model id>`, when the
/// model passes, its configuration is beside its module and gives a
/// constant an integer of at least 2; `None` otherwise.
///
/// # Errors
///
/// [`OracleError::Io`] when a file cannot be read, written or linked.
pub fn write_smaller(model: &Model, out: &Path) -> Result<Option<Written>, OracleError> {
    write_changed(model, out, "C2S", smaller_config)
}

/// The variant of a passing `model` whose configuration `change` changes,
/// written into `out/<model id>` with a configuration named `prefix_...`.
fn write_changed(
    model: &Model,
    out: &Path,
    prefix: &str,
    change: fn(&str) -> Option<String>,
) -> Result<Option<Written>, OracleError> {
    let Some(expected) = &model.expected else {
        return Ok(None);
    };
    let (Some(dir), Some(stem), Some(module)) = (
        model.spec.parent(),
        model.config.file_stem().and_then(|s| s.to_str()),
        model.spec.file_stem().and_then(|s| s.to_str()),
    ) else {
        return Ok(None);
    };
    if expected.result != ExpectedResult::Pass || model.config.parent() != Some(dir) {
        return Ok(None);
    }
    let original = fs::read_to_string(&model.config).map_err(OracleError::io(&model.config))?;
    let Some(changed) = change(&original) else {
        return Ok(None);
    };
    let target = link_dir(dir, &out.join(&model.id))?;
    let name = format!("{prefix}_{}", &wrapper_name(stem)[3..]);
    let cfg = target.join(format!("{name}.cfg"));
    fs::write(&cfg, changed).map_err(OracleError::io(&cfg))?;
    Ok(Some(Written {
        dir: model.id.clone(),
        spec: module.to_owned(),
        name,
        tlc_properties: model.tlc_properties.clone(),
    }))
}

/// `target`, made, with a link to each file of `dir`.
fn link_dir(dir: &Path, target: &Path) -> Result<PathBuf, OracleError> {
    fs::create_dir_all(target).map_err(OracleError::io(target))?;
    for entry in fs::read_dir(dir).map_err(OracleError::io(dir))? {
        let entry = entry.map_err(OracleError::io(dir))?;
        let link = target.join(entry.file_name());
        if !link.exists() {
            symlink(&entry.path(), &link)?;
        }
    }
    Ok(target.to_owned())
}

#[cfg(unix)]
fn symlink(from: &Path, to: &Path) -> Result<(), OracleError> {
    std::os::unix::fs::symlink(from, to).map_err(OracleError::io(to))
}

#[cfg(not(unix))]
fn symlink(from: &Path, to: &Path) -> Result<(), OracleError> {
    // Copied where links are not to hand: the files are small.
    if from.is_dir() {
        return Ok(());
    }
    fs::copy(from, to).map(|_| ()).map_err(OracleError::io(to))
}

/// The corpus manifest of the variants written into `out`, its root the
/// environment variable `root_env`.
#[must_use]
pub fn manifest(written: &[Written], root_env: &str) -> String {
    let mut text = format!(
        "# Variants of passing models (docs/ROADMAP.md, C2), written by\n\
         # `kripke-oracle variants`.\n\
         name = \"variants\"\nroot_env = \"{root_env}\"\n"
    );
    for w in written {
        let props: Vec<String> = w.tlc_properties.iter().map(|p| format!("{p:?}")).collect();
        text.push_str(&format!(
            "\n[[group]]\ndir = {dir:?}\nspec = \"{spec}.tla\"\nconfigs = [\"{name}\"]\nprefix = \"{dir}.\"\n",
            dir = w.dir,
            spec = w.spec,
            name = w.name
        ));
        if !props.is_empty() {
            text.push_str(&format!("tlc_properties = [{}]\n", props.join(", ")));
        }
    }
    text
}

/// Where the variants of a run go: `out`, made if it is not there.
///
/// # Errors
///
/// [`OracleError::Io`] when the directory cannot be made.
pub fn prepare(out: &Path) -> Result<PathBuf, OracleError> {
    fs::create_dir_all(out).map_err(OracleError::io(out))?;
    Ok(out.to_owned())
}

#[cfg(test)]
#[path = "variants_tests.rs"]
mod variants_tests;
