//! Packages that hold a whole `Mods` folder.

use super::{ImportResult, IntegratedCounts};
use crate::prelude::*;

/// Whether the folder has folders of characters with Mods in them. With `known_characters` only
/// folders named after a character of the game count.
pub fn is_likely_mods_root(_folder: &Path, _known_characters: bool, _game_id: &str) -> bool {
    todo!()
}

/// The library inside `source`: the folder itself, or a `Mods` folder up to `max_depth` below.
pub fn find_mods_folder(_source: &Path, _max_depth: usize) -> Option<PathBuf> {
    todo!()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IntegratedPackage {
    pub mods_folder: PathBuf,
    pub counts: IntegratedCounts,
    pub characters: Vec<String>,
}

/// What an integrated pack holds, or nothing when `source` is none.
pub fn inspect(_source: &Path) -> Option<IntegratedPackage> {
    todo!()
}

#[derive(Clone, Debug, Default)]
pub struct IntegratedProgress {
    pub current: usize,
    pub total: usize,
    pub mod_name: String,
}

#[derive(Clone, Default)]
pub struct IntegratedOptions {
    pub game_id: String,
    pub loader: String,
    /// The appearance the user chose applies to the Mods of this character only.
    pub character_name: String,
    pub appearance_section_id: Option<String>,
    pub character_skin_id: Option<String>,
    pub cancel: task::CancelToken,
}

/// Installs the library inside `source` into the current one. Nothing when there is none. Every
/// destination is checked before the first Mod is copied.
pub fn install(
    _source: &Path,
    _options: &IntegratedOptions,
    _progress: &dyn Fn(IntegratedProgress),
) -> Result<Option<ImportResult>> {
    todo!()
}
