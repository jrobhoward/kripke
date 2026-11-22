//! TLC model configuration files (`.cfg`).
//!
//! A configuration names the specification (`SPECIFICATION`, or `INIT` and
//! `NEXT`), gives values to constants (`CONSTANTS A = A`, `N = 3`,
//! `Op <- Other`), and lists what to check: `INVARIANT`, `PROPERTY`,
//! `CONSTRAINT`, `ACTION_CONSTRAINT`, `SYMMETRY`, `VIEW`, `ALIAS`,
//! `CHECK_DEADLOCK`. This crate parses the text into those parts, following
//! TLC's own reader (`tlc2.tool.impl.ModelConfig`); checking that the names
//! exist, and refusing entries the checker does not support, is the
//! checker's job.
//!
//! ```
//! let config = kripke_cfg::parse("SPECIFICATION Spec\nINVARIANT TypeOK Safe\n")?;
//! assert_eq!(config.specification.map(|n| n.text).as_deref(), Some("Spec"));
//! assert_eq!(config.invariants.len(), 2);
//! # Ok::<(), kripke_cfg::CfgError>(())
//! ```

#![forbid(unsafe_code)]

mod config;
mod error;
mod lexer;
mod parser;

use std::fs;
use std::path::Path;

pub use config::{CfgValue, Config, ConstantEntry, Name, Pos};
pub use error::CfgError;
pub use parser::parse;

/// Reads and parses a configuration file.
///
/// # Errors
///
/// [`CfgError::Io`] when the file cannot be read, and otherwise the errors
/// of [`parse`].
pub fn read(path: &Path) -> Result<Config, CfgError> {
    let text = fs::read_to_string(path).map_err(|source| CfgError::Io {
        path: path.to_owned(),
        source,
    })?;
    parse(&text)
}
