//! The choices made in the review of an import.

use super::{ImportItem, ImportMode, ImportRequest, PreparedImport};
use crate::prelude::*;

impl ImportItem {
    /// Reads a scanned folder another way.
    pub fn set_mode(&mut self, _mode: ImportMode) {
        todo!()
    }

    /// Ticks one source. It can appear in several readings of a folder and is the same in all.
    pub fn set_selected(&mut self, _path: &Path, _selected: bool) {
        todo!()
    }

    /// What this item stands for with the current choices.
    pub fn planned(&self) -> Vec<ImportItem> {
        todo!()
    }

    /// `zip`, `folder`, `pkg` and so on.
    pub fn type_label(&self) -> String {
        todo!()
    }
}

/// The items to prepare. A loader chosen for a whole download applies to every Mod in it.
pub fn expand(_items: &[ImportItem]) -> Vec<ImportItem> {
    todo!()
}

/// A character a Mod can be matched to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CharacterTerms {
    pub name: String,
    pub search_terms: Vec<String>,
}

/// The character a Mod's name starts with, or else contains, or [`OTHER_CHARACTER`](super::OTHER_CHARACTER).
pub fn match_character(_mod_name: &str, _characters: &[CharacterTerms]) -> String {
    todo!()
}

/// A row of the review after the analysis.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewItem {
    pub selected: bool,
    /// The name of the chosen file.
    pub name: String,
    pub type_label: String,
    pub display_path: String,
    pub prepared: PreparedImport,
    /// The names for the current mode and for installing it as one Mod.
    pub mod_name: String,
    pub single_name: String,
    pub character_name: String,
    pub loader: String,
    pub mode: ImportMode,
    pub plan_root: Option<PathBuf>,
}

impl ReviewItem {
    /// Joins an item with the outcome of its analysis. `character` picks the character by name.
    pub fn new(_item: &ImportItem, _prepared: PreparedImport, _character: impl FnOnce(&str) -> String) -> Self {
        todo!()
    }

    pub fn set_mode(&mut self, _mode: ImportMode) {
        todo!()
    }

    /// The steps this row adds to the progress of the install.
    pub fn steps(&self) -> usize {
        todo!()
    }

    pub fn request(&self) -> ImportRequest {
        todo!()
    }
}
