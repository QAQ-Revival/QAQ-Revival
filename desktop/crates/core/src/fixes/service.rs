//! Repair programs installed through the manager, and the ones the user points to.

use super::independent_fixer::FixerAnswer;
use crate::prelude::*;

/// A repair program that was just installed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstalledFixer {
    pub game_id: String,
    pub folder: PathBuf,
    pub program: PathBuf,
    pub sha256: String,
    pub file_name: String,
    pub file_count: usize,
    /// The text for results: the game's name with what was installed.
    pub name: String,
}

/// Copies a repair program from a folder, an archive or an EXE below the user's settings and
/// makes it the one in use. The previous one stays when anything goes wrong.
pub fn install_managed(_source: &Path, _game_id: &str) -> Result<InstalledFixer> {
    todo!()
}

/// The program the game's Mods are repaired with. The game in use when `game_id` is empty.
pub fn program(_game_id: &str) -> Result<Option<PathBuf>> {
    todo!()
}

pub fn open(_game_id: &str) -> FixerAnswer {
    todo!()
}

pub fn select(_game_id: &str) -> FixerAnswer {
    todo!()
}
