//! The [tlaplus/Examples](https://github.com/tlaplus/Examples) corpus: its
//! models and the results TLC gave, read from each specification's
//! `manifest.json` (ROADMAP X1).
//!
//! A manifest lists a specification's modules, and for each its models:
//! the configuration, how TLC ran it (`mode`), and what it found
//! (`result`, and for some `distinctStates`, `totalStates` and
//! `stateDepth`). Only exhaustive searches are models here: `generate` and
//! `simulate` models, random runs, are left out, and `symbolic` models
//! are Apalache's. A model is named after its specification's directory and
//! its configuration's path there: `DieHard.DieHard`,
//! `CarTalkPuzzle.Model_1.MC`.

use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::error::OracleError;
use crate::manifest::Model;

/// What TLC found, as a manifest records it: the kind of result, without
/// a violated property's name, and the counts where given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expected {
    /// The kind of result.
    pub result: ExpectedResult,
    /// Distinct states.
    pub distinct: Option<u64>,
    /// States generated (`totalStates`).
    pub generated: Option<u64>,
    /// Search depth (`stateDepth`).
    pub depth: Option<u64>,
    /// How long TLC took, in seconds (`runtime`, `HH:MM:SS`; not when
    /// `unknown`).
    pub runtime: Option<u64>,
}

/// A manifest's `result`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExpectedResult {
    /// `success`.
    Pass,
    /// `safety failure`: an invariant or action property violated.
    SafetyViolation,
    /// `deadlock failure`.
    Deadlock,
    /// `assumption failure`.
    AssumptionFalse,
    /// `liveness failure`.
    LivenessViolation,
}

impl std::fmt::Display for ExpectedResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Pass => "pass",
            Self::SafetyViolation => "safety violation",
            Self::Deadlock => "deadlock",
            Self::AssumptionFalse => "assumption false",
            Self::LivenessViolation => "liveness violation",
        })
    }
}

impl ExpectedResult {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "success" => Self::Pass,
            "safety failure" => Self::SafetyViolation,
            "deadlock failure" => Self::Deadlock,
            "assumption failure" => Self::AssumptionFalse,
            "liveness failure" => Self::LivenessViolation,
            _ => return None,
        })
    }
}

#[derive(Debug, Deserialize)]
struct SpecManifest {
    modules: Vec<ModuleEntry>,
}

#[derive(Debug, Deserialize)]
struct ModuleEntry {
    path: String,
    /// What the module uses that TLC's CI enables (`action composition`).
    #[serde(default)]
    features: Vec<String>,
    models: Vec<ModelEntry>,
}

/// The Java properties tlaplus/Examples' CI gives TLC for a module's
/// features (its `.github/scripts/tla_utils.py`, `get_tlc_feature_flags`).
fn tlc_properties(features: &[String]) -> Vec<String> {
    features
        .iter()
        .filter(|f| f.as_str() == "action composition")
        .map(|_| "-Dtlc2.tool.impl.Tool.cdot=true".to_owned())
        .collect()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelEntry {
    path: String,
    mode: serde_json::Value,
    result: String,
    runtime: Option<String>,
    distinct_states: Option<u64>,
    total_states: Option<u64>,
    state_depth: Option<u64>,
}

/// The exhaustive-search models of the checkout at `root`, with what TLC
/// found where the manifest knows it (`unknown` results have none), in
/// order of specification directory, then as each manifest lists them.
///
/// # Errors
///
/// [`OracleError::Io`] when a directory or manifest cannot be read, and
/// [`OracleError::Manifest`] for a manifest that is not as the schema
/// says.
pub fn models(root: &Path) -> Result<Vec<Model>, OracleError> {
    let specs = root.join("specifications");
    let mut dirs: Vec<_> = fs::read_dir(&specs)
        .map_err(OracleError::io(&specs))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join("manifest.json").is_file())
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for dir in dirs {
        let path = dir.join("manifest.json");
        let text = fs::read_to_string(&path).map_err(OracleError::io(&path))?;
        out.extend(parse(&text, &path, root, &dir)?);
    }
    Ok(out)
}

/// A manifest's `runtime`, `HH:MM:SS`, in seconds; `None` otherwise
/// (`unknown`).
fn seconds(text: &str) -> Option<u64> {
    let parts: Vec<u64> = text
        .split(':')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    match parts.as_slice() {
        [h, m, s] => Some(h * 3600 + m * 60 + s),
        _ => None,
    }
}

/// The models of one specification's manifest, `text` read from `path`
/// in directory `dir` of the checkout at `root`.
pub(crate) fn parse(
    text: &str,
    path: &Path,
    root: &Path,
    dir: &Path,
) -> Result<Vec<Model>, OracleError> {
    let manifest: SpecManifest = serde_json::from_str(text).map_err(|e| OracleError::Manifest {
        path: path.to_owned(),
        message: e.to_string(),
    })?;
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut out = Vec::new();
    for module in manifest.modules {
        for model in module.models {
            if model.mode.as_str() != Some("exhaustive search") {
                continue;
            }
            let config = root.join(&model.path);
            // The configuration's path in the specification's directory,
            // without `.cfg`, `/` as `.`: two models may share a name in
            // different subdirectories (`Model_1/MC.cfg`).
            let within = config
                .strip_prefix(dir)
                .unwrap_or(&config)
                .with_extension("")
                .to_string_lossy()
                .replace(['/', '\\'], ".");
            out.push(Model {
                id: format!("{name}.{within}"),
                spec: root.join(&module.path),
                config,
                options: Vec::new(),
                tlc_properties: tlc_properties(&module.features),
                workdir: Some(root.to_owned()),
                expected: ExpectedResult::parse(&model.result).map(|result| Expected {
                    result,
                    distinct: model.distinct_states,
                    generated: model.total_states,
                    depth: model.state_depth,
                    runtime: model.runtime.as_deref().and_then(seconds),
                }),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "examples_tests.rs"]
mod examples_tests;
