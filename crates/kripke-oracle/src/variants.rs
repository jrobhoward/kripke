//! Models made to fail from models that pass, so that counterexamples and
//! their rebuilding are compared as often as passing searches are
//! (docs/ROADMAP.md, C2).
//!
//! A level variant extends a passing model with the invariant
//! `TLCGet("level") < d`, `d` half its recorded depth: the search stops
//! partway, at the first state of depth `d` in breadth-first order, with one
//! shortest counterexample, which the comparison then reads step by step.
//! Each variant lives in a directory of its own, the original's files
//! linked into it beside the wrapper and its configuration, so that the
//! wrapper extends the original as a module beside it.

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

/// A variant written: its directory (relative to the output), its
/// wrapper's name, and the Java properties TLC needs for the original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// The variant's directory, relative to where variants are written.
    pub dir: String,
    /// The wrapper's module and configuration name.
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
    let target = out.join(&model.id);
    fs::create_dir_all(&target).map_err(OracleError::io(&target))?;
    for entry in fs::read_dir(dir).map_err(OracleError::io(dir))? {
        let entry = entry.map_err(OracleError::io(dir))?;
        let link = target.join(entry.file_name());
        if !link.exists() {
            symlink(&entry.path(), &link)?;
        }
    }
    let original = fs::read_to_string(&model.config).map_err(OracleError::io(&model.config))?;
    let tla = target.join(format!("{name}.tla"));
    fs::write(&tla, wrapper(&name, module, fail_at(depth))).map_err(OracleError::io(&tla))?;
    let cfg = target.join(format!("{name}.cfg"));
    fs::write(&cfg, config(&original)).map_err(OracleError::io(&cfg))?;
    Ok(Some(Written {
        dir: model.id.clone(),
        name,
        tlc_properties: model.tlc_properties.clone(),
    }))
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
        "# Level variants of passing models (docs/ROADMAP.md, C2), written by\n\
         # `kripke-oracle variants`.\n\
         name = \"variants\"\nroot_env = \"{root_env}\"\n"
    );
    for w in written {
        let props: Vec<String> = w.tlc_properties.iter().map(|p| format!("{p:?}")).collect();
        text.push_str(&format!(
            "\n[[group]]\ndir = {dir:?}\nspec = \"{name}.tla\"\nconfigs = [\"{name}\"]\nprefix = \"{dir}.\"\n",
            dir = w.dir,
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
