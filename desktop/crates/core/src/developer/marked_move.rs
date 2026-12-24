//! Moves marked Mods out of the library and back, checking every copied file.

use super::marked::MarkedMod;
use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MovedMod {
    pub name: String,
    pub src: PathBuf,
    pub dst: PathBuf,
}

/// The last move, `marked-mods-move-record.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MoveRecord {
    pub moved_at: String,
    pub dest_folder: PathBuf,
    pub moves: Vec<MovedMod>,
}

#[derive(Clone, Debug)]
pub struct MoveOutcome {
    pub entry: MarkedMod,
    /// Where it was and where it is now, or why it did not move.
    pub result: Result<MovedMod, String>,
}

#[derive(Clone, Debug)]
pub struct RestoreOutcome {
    pub name: String,
    /// True when the Mod was in its place already.
    pub result: Result<bool, String>,
}

/// Lists the entries in `marked-mods-export.json` and returns its path.
pub fn export_marked_mods(_entries: &[MarkedMod]) -> Result<PathBuf> {
    todo!()
}

pub fn select_destination_folder() -> Option<PathBuf> {
    todo!()
}

/// Moves each Mod to `<destination>\<character>\<folder>` and saves the record.
pub fn move_mods(_entries: Vec<MarkedMod>, _destination: &Path) -> Result<Vec<MoveOutcome>> {
    todo!()
}

pub fn restore_mods(_moves: &[MovedMod]) -> Vec<RestoreOutcome> {
    todo!()
}

pub fn move_record() -> Result<Option<MoveRecord>> {
    todo!()
}

/// The SHA-256 of a file in lower-case hexadecimal.
pub fn hash_file_for_integrity(_file: &Path) -> Result<String> {
    todo!()
}

/// Moves a folder. Across volumes it is copied, compared file by file, and the source goes to
/// the recycle bin only when the copy is identical.
pub fn move_directory_with_integrity_check(_source: &Path, _target: &Path) -> Result<()> {
    todo!()
}
