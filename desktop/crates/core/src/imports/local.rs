//! Importing one source as one Mod, or as one integrated pack.

use super::{ImportResult, InstalledMod};
use crate::prelude::*;

/// One source to install. Leave what is not known at its default.
#[derive(Clone, Default)]
pub struct LocalImport {
    pub character_name: String,
    pub source: PathBuf,
    /// The Mod's name; the file name when empty.
    pub mod_name: String,
    pub loader: String,
    /// The game in use when empty.
    pub game_id: String,
    pub appearance_section_id: Option<String>,
    pub character_skin_id: Option<String>,
    pub disguised: Option<bool>,
    /// Picks another name when the Mod's own is taken, instead of failing.
    pub rename_duplicate: bool,
    /// The source is expected to hold a whole library. It is installed as one Mod if it does not.
    pub integrated: bool,
    pub cancel: task::CancelToken,
}

/// Installs the source and remembers the page it was downloaded from.
pub fn import(_options: &LocalImport) -> Result<ImportResult> {
    todo!()
}

/// A free name for a new Mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailableName {
    pub name: String,
    pub path: PathBuf,
    /// The wanted name, when that one is taken.
    pub duplicate_of: Option<String>,
}

/// The wanted name, or that name with the first free number behind it.
pub fn available_name(_character_folder: &Path, _preferred: &str) -> Result<AvailableName> {
    todo!()
}

/// Installs every folder of `source` as a Mod of the character. Returns each folder with the Mod
/// it became.
pub fn install_multiple(
    _source: &Path,
    _character_folder: &Path,
    _game_id: &str,
    _character_name: &str,
    _loader: &str,
    _cancel: &task::CancelToken,
) -> Result<Vec<(PathBuf, InstalledMod)>> {
    todo!()
}
