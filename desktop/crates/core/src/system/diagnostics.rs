//! The diagnostic package: the logs and settings of the manager and the loaders and the component
//! manifests, with personal data taken out before anything is written. Nothing from a Mod folder,
//! a save state or the database goes in.

use crate::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedDiagnostics {
    pub path: PathBuf,
    pub file_count: usize,
    pub bytes: u64,
}

/// Asks where to save the package and writes it. Nothing when the dialog was closed.
pub fn export() -> Result<Option<ExportedDiagnostics>> {
    todo!()
}
