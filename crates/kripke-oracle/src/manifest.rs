//! Corpus manifests: which models a corpus has and how each is run.
//!
//! A manifest is a TOML file naming the corpus, the environment variable
//! that gives its root directory, and groups of configurations that share
//! a specification and options:
//!
//! ```toml
//! name = "mine"
//! root_env = "KRIPKE_CORPUS_MINE"
//!
//! [[group]]
//! dir = "models"
//! spec = "Lock.tla"
//! configs = ["Lock_*"]
//! exclude = ["Lock_Crashes", "Lock_Links"]
//!
//! [[group]]
//! dir = "models"
//! spec = "Lock.tla"
//! configs = ["Lock_Crashes", "Lock_Links"]
//! options = ["-deadlock"]
//! ```
//!
//! Patterns match a configuration file's name without `.cfg`. The model's
//! name is that, after the group's `prefix` if it has one (`prefix =
//! "old."` for configurations whose names another directory also uses);
//! a model name may appear once in a corpus.
//!
//! A manifest with `format = "tlaplus-examples"` and no groups takes its
//! models from the checkout's own manifests instead ([`crate::examples`]),
//! each with the result TLC recorded there.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::OracleError;
use crate::examples::{self, Expected};
use crate::glob::matches;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ManifestFile {
    pub(crate) name: String,
    pub(crate) root_env: String,
    /// `tlaplus-examples`: the models are those of the checkout's own
    /// manifests.
    #[serde(default)]
    pub(crate) format: Option<String>,
    #[serde(rename = "group", default)]
    pub(crate) groups: Vec<GroupFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroupFile {
    pub(crate) dir: String,
    pub(crate) spec: String,
    pub(crate) configs: Vec<String>,
    #[serde(default)]
    pub(crate) exclude: Vec<String>,
    #[serde(default)]
    pub(crate) options: Vec<String>,
    #[serde(default)]
    pub(crate) prefix: String,
    /// Java system properties TLC is started with ([`Model::tlc_properties`]).
    #[serde(default)]
    pub(crate) tlc_properties: Vec<String>,
}

/// One model: a specification, a configuration and the options both
/// oracles run it with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// The configuration's file name without `.cfg`, after the group's
    /// prefix.
    pub id: String,
    /// The specification file.
    pub spec: PathBuf,
    /// The configuration file.
    pub config: PathBuf,
    /// TLC options besides `-workers`, `-config` and `-metadir`.
    pub options: Vec<String>,
    /// Java system properties TLC is started with, as the corpus's CI
    /// starts it (`-Dtlc2.tool.impl.Tool.cdot=true` for a module that
    /// uses action composition); the other checkers have none.
    pub tlc_properties: Vec<String>,
    /// What TLC found, where the corpus records it (`tlaplus-examples`).
    pub expected: Option<Expected>,
    /// The directory a checker runs in, the specification named by its
    /// whole path: tlaplus/Examples' root, as its CI runs TLC, so that a
    /// file a specification reads (`ndJsonDeserialize`) is found where
    /// it says. Otherwise the specification's own directory.
    pub workdir: Option<PathBuf>,
}

/// A corpus with its models resolved against its root.
#[derive(Debug, Clone)]
pub struct Corpus {
    /// The corpus's name, as the manifest gives it.
    pub name: String,
    /// The directory the manifest's paths are relative to.
    pub root: PathBuf,
    /// Its models, group by group, each group's in name order.
    pub models: Vec<Model>,
}

pub(crate) fn parse_manifest(text: &str, path: &Path) -> Result<ManifestFile, OracleError> {
    toml::from_str(text).map_err(|e| OracleError::Manifest {
        path: path.to_owned(),
        message: e.to_string(),
    })
}

/// The names among `names` that match a pattern of `configs` and none of
/// `exclude`, in the order given.
pub(crate) fn select<'a>(
    names: &'a [String],
    configs: &[String],
    exclude: &[String],
) -> Vec<&'a String> {
    names
        .iter()
        .filter(|name| configs.iter().any(|p| matches(p, name)))
        .filter(|name| !exclude.iter().any(|p| matches(p, name)))
        .collect()
}

/// Loads a manifest and resolves its models. The root is `root` when
/// given, and otherwise the manifest's environment variable.
///
/// # Errors
///
/// [`OracleError::Io`] when the manifest or a group's directory cannot be
/// read, [`OracleError::Manifest`] for a malformed manifest or a group
/// whose specification does not exist, [`OracleError::RootUnset`] without
/// a root, and [`OracleError::DuplicateModel`] when two groups take the
/// same configuration.
pub fn load(manifest: &Path, root: Option<&Path>) -> Result<Corpus, OracleError> {
    let text = fs::read_to_string(manifest).map_err(OracleError::io(manifest))?;
    let file = parse_manifest(&text, manifest)?;
    let root = match root {
        Some(root) => root.to_owned(),
        None => env::var_os(&file.root_env)
            .map(PathBuf::from)
            .ok_or_else(|| OracleError::RootUnset {
                corpus: file.name.clone(),
                env: file.root_env.clone(),
            })?,
    };

    let mut seen = BTreeSet::new();
    let mut models = Vec::new();
    match file.format.as_deref() {
        None => {}
        Some("tlaplus-examples") if file.groups.is_empty() => {
            for model in examples::models(&root)? {
                if !seen.insert(model.id.clone()) {
                    return Err(OracleError::DuplicateModel {
                        corpus: file.name.clone(),
                        model: model.id,
                    });
                }
                models.push(model);
            }
        }
        Some(other) => {
            return Err(OracleError::Manifest {
                path: manifest.to_owned(),
                message: format!("format {other} (with groups, or unknown)"),
            });
        }
    }
    for group in &file.groups {
        let dir = root.join(&group.dir);
        let spec = dir.join(&group.spec);
        if !spec.is_file() {
            return Err(OracleError::Manifest {
                path: manifest.to_owned(),
                message: format!("specification {} does not exist", spec.display()),
            });
        }
        let names = config_names(&dir)?;
        for name in select(&names, &group.configs, &group.exclude) {
            let id = format!("{}{name}", group.prefix);
            if !seen.insert(id.clone()) {
                return Err(OracleError::DuplicateModel {
                    corpus: file.name.clone(),
                    model: id,
                });
            }
            models.push(Model {
                id,
                spec: spec.clone(),
                config: dir.join(format!("{name}.cfg")),
                options: group.options.clone(),
                tlc_properties: group.tlc_properties.clone(),
                expected: None,
                workdir: None,
            });
        }
    }
    Ok(Corpus {
        name: file.name,
        root,
        models,
    })
}

/// The names of the `.cfg` files in `dir`, without the extension, sorted.
fn config_names(dir: &Path) -> Result<Vec<String>, OracleError> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).map_err(OracleError::io(dir))? {
        let path = entry.map_err(OracleError::io(dir))?.path();
        if path.extension().is_some_and(|e| e == "cfg")
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            names.push(stem.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// Whether model `id` is among `filters`: all of them when there are none;
/// otherwise each filter is text the name contains, or with a leading `=`
/// the whole name (`=ewd998.EWD998` without `ewd998.EWD998Chan`).
#[must_use]
pub fn selected(id: &str, filters: &[String]) -> bool {
    filters.is_empty()
        || filters.iter().any(|f| match f.strip_prefix('=') {
            Some(exact) => id == exact,
            None => id.contains(f.as_str()),
        })
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod manifest_tests;
