//! The outfit a Mod is sorted under.

use super::metadata::Metadata;
use crate::{
    characters::{
        directories::{CharacterEntry, ResolvedMod},
        skins::AppearanceSection,
    },
    prelude::*,
};

/// An outfit asked for by an import or a move.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppearanceTarget {
    pub section_id: String,
    pub skin_id: String,
}

impl AppearanceTarget {
    pub fn is_empty(&self) -> bool {
        self.section_id.is_empty() && self.skin_id.is_empty()
    }
}

/// Where a Mod was put.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssignedAppearance {
    pub section_id: String,
    pub skin_id: Option<String>,
}

/// A Mod of a character by name and folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModRecord {
    pub mod_name: String,
    pub mod_dir: PathBuf,
}

/// The section saved with a Mod, empty when none is.
pub fn stored_section_id(_metadata: &Metadata) -> String {
    todo!()
}

/// What [`resolve_section_id`] looks at.
#[derive(Clone, Copy)]
pub struct SectionQuery<'a> {
    pub game_id: &'a str,
    pub character_name: &'a str,
    pub mod_name: &'a str,
    pub mod_dir: &'a Path,
    /// Read from the Mod when missing.
    pub metadata: Option<&'a Metadata>,
    pub requested: Option<&'a AppearanceTarget>,
    /// Sort the Mod again, whatever was saved with it.
    pub ignore_stored: bool,
    /// The character's sections, when the caller has them.
    pub definitions: Option<&'a [AppearanceSection]>,
    /// The section the resources of an Arknights Mod belong to, when the caller knows it.
    pub resource_section: Option<&'a str>,
}

/// The section of a Mod: the one asked for, the one saved, or the one its name and tags mean.
pub fn resolve_section_id(_query: &SectionQuery) -> String {
    todo!()
}

/// Saves a Mod's section. `source` says who decided: `user`, `name-match`, `explicit-install`, …
pub fn write_section_metadata(
    _mod_dir: &Path,
    _character_name: &str,
    _section_id: &str,
    _game_id: &str,
    _source: &str,
) -> Result<AssignedAppearance> {
    todo!()
}

/// A Mod that was just installed or moved.
#[derive(Clone, Copy)]
pub struct InstalledMod<'a> {
    pub game_id: &'a str,
    pub character_name: &'a str,
    pub mod_name: &'a str,
    pub mod_dir: &'a Path,
    pub requested: Option<&'a AppearanceTarget>,
    /// Who decided, saved with the section unless the Mod could not be told apart.
    pub source: &'a str,
    pub ignore_stored: bool,
}

/// Decides the section of an installed Mod and saves it.
pub fn assign_installed_mod(_installed: &InstalledMod) -> Result<AssignedAppearance> {
    todo!()
}

/// An existing Mod of the current loader, enabled or not, that lies in its character's folder.
pub fn resolve_existing_mod_directory(
    _character_name: &str,
    _mod_name: &str,
    _game_id: &str,
) -> Result<Option<ResolvedMod>> {
    todo!()
}

/// The folder of a character that must exist. Its `display_name` is the name to go on with.
pub fn resolve_character(_character_name: &str, _game_id: &str) -> Result<CharacterEntry> {
    todo!()
}

/// The Mods of a character in the current loader's library.
pub fn character_mod_records(_character_name: &str, _game_id: &str) -> Vec<ModRecord> {
    todo!()
}
