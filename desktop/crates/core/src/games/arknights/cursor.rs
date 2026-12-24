//! The game's cursor pictures, replaced so that the system's cursor shows.

use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorMode {
    Game,
    System,
    Missing,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CursorStatus {
    pub game_path: PathBuf,
    pub mode: CursorMode,
    pub enabled: bool,
    pub supported: bool,
    pub game_running: bool,
    pub resource_count: usize,
    pub backup_directory: String,
    /// How many files the last change touched.
    pub changed_files: usize,
}

pub fn status() -> Result<CursorStatus> {
    todo!()
}

/// `game_path` is the one the page showed; the change is refused when it is another by now.
pub fn set_enabled(_enabled: bool, _game_path: &Path) -> Result<CursorStatus> {
    todo!()
}
