//! Running SANY's XML exporter.

use std::path::{Path, PathBuf};
use std::process::Command;

use kripke_ir::Spec;

use crate::convert::from_xml;
use crate::error::SanyError;

/// How to run SANY: the `java` and the `tla2tools.jar` to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sany {
    /// The `java` program (a path, or a name looked up on `PATH`).
    pub java: PathBuf,
    /// `tla2tools.jar`.
    pub jar: PathBuf,
}

impl Sany {
    /// SANY's XML export of `spec` and every module it depends on, found
    /// beside it, in `include` directories, or among the standard modules.
    /// Runs `java -cp JAR tla2sany.xml.XMLExporter -o -t [-I DIR]... FILE`
    /// in the specification's directory: offline (no schema validation)
    /// and terse.
    ///
    /// # Errors
    ///
    /// [`SanyError::Io`] when `java` cannot be started, and
    /// [`SanyError::Export`] when SANY rejects the specification or fails,
    /// with what it printed.
    pub fn export(&self, spec: &Path, include: &[PathBuf]) -> Result<String, SanyError> {
        let dir = spec
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let file = spec.file_name().unwrap_or(spec.as_os_str());
        let mut command = Command::new(&self.java);
        command
            .current_dir(dir)
            .arg("-cp")
            .arg(&self.jar)
            .arg("tla2sany.xml.XMLExporter")
            .args(["-o", "-t"]);
        for dir in include {
            command.arg("-I").arg(dir);
        }
        command.arg(file);
        let output = command.output().map_err(|source| SanyError::Io {
            path: self.java.clone(),
            source,
        })?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        if !output.status.success() || !stdout.trim_start().starts_with("<?xml") {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(SanyError::Export {
                spec: spec.to_owned(),
                status: output.status.code(),
                output: format!("{stderr}{stdout}").trim().to_owned(),
            });
        }
        Ok(stdout)
    }

    /// Exports `spec` with SANY and converts the export.
    ///
    /// # Errors
    ///
    /// The errors of [`Sany::export`] and of [`from_xml`].
    pub fn load(&self, spec: &Path, include: &[PathBuf]) -> Result<Spec, SanyError> {
        from_xml(&self.export(spec, include)?)
    }
}
