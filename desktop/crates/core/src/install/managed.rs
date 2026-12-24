//! Loader packages and repair programs that arrive like a Mod.

use super::paths::InstallContentType;
use crate::prelude::*;

/// Where a package that is not a Mod goes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManagedTarget {
    pub content_type: InstallContentType,
    /// What the file name says it is. The user can choose something else.
    pub suggested: InstallContentType,
    pub game_id: String,
    pub importer: String,
    pub path: Option<PathBuf>,
    pub label: String,
    /// Why it cannot be installed now.
    pub error: Option<String>,
}

/// The target for a package of this type. `game_id` and `importer` may be empty.
pub fn describe_target(_content_type: InstallContentType, _game_id: &str, _importer: &str) -> ManagedTarget {
    todo!()
}

/// The target a file or folder suggests by its name, or nothing for an ordinary Mod.
pub fn scan(_source: &Path) -> Option<ManagedTarget> {
    todo!()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManagedInstallRequest {
    pub source: PathBuf,
    pub content_type: InstallContentType,
    pub game_id: String,
    pub importer: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManagedInstallResult {
    pub content_type: InstallContentType,
    pub game_id: String,
    pub importer: String,
    pub target_path: PathBuf,
    pub mod_name: String,
    /// The program of a repair tool.
    pub file_name: String,
    pub copied_files: usize,
}

/// Installs a loader package or a repair program.
pub fn install(_request: &ManagedInstallRequest) -> Result<ManagedInstallResult> {
    todo!()
}
