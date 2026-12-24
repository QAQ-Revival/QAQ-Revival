//! Backups repair programs left beside the scripts of a Mod.
//!
//! They are copied to the store when they are listed. Restoring writes them to an archive and
//! shows it; the Mod itself is not changed.

use crate::prelude::*;

/// The backups one repair made of a Mod.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IniBackup {
    pub stamp: String,
    pub label: String,
    pub file_count: usize,
}

/// An archive that was written for the user.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportedArchive {
    pub file: PathBuf,
    pub count: usize,
}

/// A file for [`export_archive`], by the hash the store returned for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub relative_path: String,
    pub hash: String,
}

/// The backups of a Mod of the current game, the newest first.
pub fn list_ini_backups(_character_name: &str, _mod_name: &str) -> Result<Vec<IniBackup>> {
    todo!()
}

pub fn restore_ini_backup(_character_name: &str, _mod_name: &str, _stamp: &str) -> Result<ExportedArchive> {
    todo!()
}

/// Writes files kept in the store to `data\Manager\Recovery` and shows the archive in Explorer.
pub fn export_archive(_entries: &[ArchiveEntry]) -> Result<ExportedArchive> {
    todo!()
}
