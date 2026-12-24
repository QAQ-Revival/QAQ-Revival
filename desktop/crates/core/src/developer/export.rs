//! A Mod packed into a file that plays as a video, and logs saved for a report.

use crate::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedMod {
    pub output_path: PathBuf,
    pub size: u64,
}

/// Asks where to save and packs the Mod. Nothing when the user closed the dialog.
pub fn export_encrypted_mod(_mod_path: &Path, _mod_name: &str) -> Result<Option<ExportedMod>> {
    todo!()
}

/// Writes a log below `logs\<category>` and returns its path.
pub fn save_log(_category: &str, _mod_name: &str, _content: &str) -> Result<PathBuf> {
    todo!()
}

pub fn open_logs_folder() -> Result<()> {
    todo!()
}
