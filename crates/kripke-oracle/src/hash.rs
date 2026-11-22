//! SHA-256 digests of files and of a model's inputs, as hex.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::error::OracleError;
use crate::manifest::Model;

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            // Writing to a String cannot fail.
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// The digest of a file's contents.
pub(crate) fn file(path: &Path) -> Result<String, OracleError> {
    let bytes = fs::read(path).map_err(OracleError::io(path))?;
    Ok(hex(&Sha256::digest(&bytes)))
}

/// The digest of strings, each length-prefixed so that their boundaries
/// count.
pub(crate) fn parts<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    hex(&hasher.finalize())
}

/// The digest of what a model's result depends on: its configuration and
/// every `.tla` file in its specification's directory (a module may extend
/// or instantiate its neighbours), by name and contents, in name order.
pub(crate) fn inputs(model: &Model) -> Result<String, OracleError> {
    let mut files = vec![(
        String::from("cfg"),
        fs::read(&model.config).map_err(OracleError::io(&model.config))?,
    )];
    let dir = model.spec.parent().unwrap_or(Path::new("."));
    let mut modules = Vec::new();
    for entry in fs::read_dir(dir).map_err(OracleError::io(dir))? {
        let path = entry.map_err(OracleError::io(dir))?.path();
        if path.extension().is_some_and(|e| e == "tla")
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
        {
            modules.push((
                name.to_owned(),
                fs::read(&path).map_err(OracleError::io(&path))?,
            ));
        }
    }
    modules.sort();
    files.extend(modules);
    Ok(parts(files.iter().flat_map(|(name, bytes)| {
        [name.as_bytes(), bytes.as_slice()]
    })))
}

#[cfg(test)]
#[path = "hash_tests.rs"]
mod hash_tests;
