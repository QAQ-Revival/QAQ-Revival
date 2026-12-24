//! Mods a developer marked, kept in `markedMods` by game, character and Mod.

use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MarkedMod {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_name: Option<String>,
    pub character_name: String,
    pub game_id: String,
    pub path: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marked_at: Option<String>,
}

/// A Mod that [`migrate`] moved out of the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MigratedMod {
    pub game_id: String,
    pub character_name: String,
    pub mod_name: String,
    pub original_path: PathBuf,
    pub current_path: PathBuf,
}

/// How one Mod of a migration went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Migration {
    pub mod_name: String,
    pub destination: Option<PathBuf>,
    pub error: Option<String>,
}

/// Sent when marks changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkedModsChanged {
    pub game_id: String,
    pub character_name: String,
    /// Set by the overlay, which marks one Mod at a time.
    pub mod_name: Option<String>,
}

pub static MARKED_MODS_CHANGED: Topic<MarkedModsChanged> = Topic::new();

/// The marked Mods of a game that have a path, in the order they were marked.
pub fn marked_mods(_game_id: &str) -> Vec<MarkedMod> {
    todo!()
}

/// True when the name is a marked Mod's key, name or original name.
pub fn is_mod_marked(_game_id: &str, _character_name: &str, _mod_name: &str) -> bool {
    todo!()
}

/// Marks a Mod now standing at `path` and tells the windows. `mod_name` goes out with the event when `from_overlay`.
pub fn mark(_game_id: &str, _character_name: &str, _mod_name: &str, _path: &Path, _from_overlay: bool) -> Result<()> {
    todo!()
}

pub fn unmark(_game_id: &str, _character_name: &str, _mod_name: &str, _from_overlay: bool) -> Result<()> {
    todo!()
}

/// Asks for the folder [`migrate`] moves to and remembers it.
pub fn select_migration_folder() -> Result<Option<PathBuf>> {
    todo!()
}

/// Moves the marked Mods of a game into a folder and forgets the marks.
pub fn migrate(_game_id: &str, _destination: &Path) -> Result<Vec<Migration>> {
    todo!()
}

/// Moves migrated Mods back, of one game or of all.
pub fn migrate_back(_game_id: Option<&str>) -> Result<Vec<Migration>> {
    todo!()
}

pub fn migrated_mods(_game_id: Option<&str>) -> Vec<MigratedMod> {
    todo!()
}
