//! The checkers a model can be run with, and the command line for each.
//!
//! Every oracle here prints TLC's messages, so one reader
//! ([`crate::tlc_output`]) serves them all. Each runs with its working
//! directory in the specification's directory, a scratch `-metadir`, and
//! `-noGenerateSpecTE`, so nothing is written into the corpus.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::OracleError;
use crate::hash;
use crate::manifest::Model;

/// A program with its arguments and working directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    /// The program.
    pub program: OsString,
    /// Its arguments.
    pub args: Vec<OsString>,
    /// Its working directory.
    pub cwd: PathBuf,
}

impl Invocation {
    /// The same invocation under `nice -n level`.
    #[must_use]
    pub fn niced(self, level: i32) -> Self {
        let mut args = vec![
            OsString::from("-n"),
            OsString::from(level.to_string()),
            self.program,
        ];
        args.extend(self.args);
        Self {
            program: OsString::from("nice"),
            args,
            cwd: self.cwd,
        }
    }

    /// The command line as one string, for logs.
    #[must_use]
    pub fn display(&self) -> String {
        std::iter::once(&self.program)
            .chain(&self.args)
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// A checker to run models with.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Oracle {
    /// TLC, from `tla2tools.jar`.
    Tlc {
        /// The `java` to run it with.
        java: PathBuf,
        /// `tla2tools.jar`.
        jar: PathBuf,
        /// `-Xmx`, such as `12g`; Java's default when `None`.
        heap: Option<String>,
        /// Jars on the class path beside `jar` (CommunityModules), as the
        /// tlaplus/Examples CI gives TLC.
        class_path: Vec<PathBuf>,
        /// SANY's library path (`-DTLA-Library`, the TLAPS modules).
        library: Option<OsString>,
    },
    /// A kripke binary.
    Kripke {
        /// The binary.
        binary: PathBuf,
    },
    /// A manyan binary (REFERENCES.md): TLC's messages, its own parser;
    /// it takes `-workers`, `-deadlock` and `-config` alone, so the other
    /// options a model gives are not passed.
    Manyan {
        /// The binary.
        binary: PathBuf,
    },
}

impl Oracle {
    /// The oracle's name in records and reports.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Tlc { .. } => "tlc",
            Self::Kripke { .. } => "kripke",
            Self::Manyan { .. } => "manyan",
        }
    }

    /// What identifies this build of the oracle: the SHA-256 of its jar or
    /// binary. A different build gets different records.
    ///
    /// # Errors
    ///
    /// [`OracleError::Io`] when the file cannot be read.
    pub fn identity(&self) -> Result<String, OracleError> {
        match self {
            // The jar alone, as before, when nothing is beside it.
            Self::Tlc {
                jar,
                class_path,
                library,
                ..
            } if class_path.is_empty() && library.is_none() => hash::file(jar),
            Self::Tlc {
                jar,
                class_path,
                library,
                ..
            } => {
                let mut digests = vec![hash::file(jar)?];
                for extra in class_path {
                    digests.push(hash::file(extra)?);
                }
                let library = library.as_ref().map(|l| l.to_string_lossy().into_owned());
                Ok(hash::parts(
                    digests
                        .iter()
                        .map(String::as_bytes)
                        .chain(library.as_ref().map(String::as_bytes)),
                ))
            }
            Self::Kripke { binary } | Self::Manyan { binary } => hash::file(binary),
        }
    }

    /// The command that checks `model` with `workers` threads, keeping its
    /// files in `metadir`.
    #[must_use]
    pub fn invocation(&self, model: &Model, workers: usize, metadir: &Path) -> Invocation {
        let cwd = model
            .workdir
            .clone()
            .unwrap_or_else(|| model.spec.parent().map(Path::to_owned).unwrap_or_default());
        let spec = if model.workdir.is_some() {
            model.spec.clone().into_os_string()
        } else {
            model
                .spec
                .file_name()
                .map(OsString::from)
                .unwrap_or_default()
        };
        if let Self::Manyan { binary } = self {
            let mut args = vec![
                OsString::from("-workers"),
                OsString::from(workers.to_string()),
            ];
            if model.options.iter().any(|o| o == "-deadlock") {
                args.push(OsString::from("-deadlock"));
            }
            args.extend([
                OsString::from("-config"),
                model.config.clone().into_os_string(),
                spec.clone(),
            ]);
            return Invocation {
                program: binary.clone().into_os_string(),
                args,
                cwd,
            };
        }
        let (program, mut args): (OsString, Vec<OsString>) = match self {
            Self::Tlc {
                java,
                jar,
                heap,
                class_path,
                library,
            } => {
                let mut args = vec![OsString::from("-XX:+UseParallelGC")];
                if let Some(heap) = heap {
                    args.push(OsString::from(format!("-Xmx{heap}")));
                }
                args.extend(model.tlc_properties.iter().map(OsString::from));
                if let Some(library) = library {
                    let mut d = OsString::from("-DTLA-Library=");
                    d.push(library);
                    args.push(d);
                }
                if class_path.is_empty() {
                    args.push(OsString::from("-jar"));
                    args.push(jar.clone().into_os_string());
                } else {
                    let all = std::iter::once(jar).chain(class_path);
                    let joined = std::env::join_paths(all).unwrap_or_default();
                    args.extend([OsString::from("-cp"), joined, OsString::from("tlc2.TLC")]);
                }
                (java.clone().into_os_string(), args)
            }
            Self::Kripke { binary } | Self::Manyan { binary } => {
                (binary.clone().into_os_string(), Vec::new())
            }
        };
        args.extend(
            [
                OsString::from("-workers"),
                OsString::from(workers.to_string()),
                OsString::from("-noGenerateSpecTE"),
                OsString::from("-metadir"),
                metadir.as_os_str().to_owned(),
            ]
            .into_iter()
            .chain(model.options.iter().map(OsString::from))
            .chain([
                OsString::from("-config"),
                model.config.clone().into_os_string(),
                spec,
            ]),
        );
        Invocation { program, args, cwd }
    }
}

#[cfg(test)]
#[path = "oracle_tests.rs"]
mod oracle_tests;
