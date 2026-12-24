//! The characters a game has, with every name each of them goes by.

use std::{collections::HashMap, sync::Arc};

use super::{catalog_source, directories::CharacterEntry};
use crate::prelude::*;

/// `character-config.json` of a game merged with the list from its online source.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharacterConfig {
    pub default_characters: Vec<String>,
    /// By lower-case name.
    pub manual_mappings: HashMap<String, ManualMapping>,
    pub character_name_map: CharacterNameMap,
    /// Portrait URLs by display name.
    pub character_images: HashMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManualMapping {
    pub display_name: String,
    pub canonical_en_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharacterNameMap {
    pub pairs: Vec<NamePair>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NamePair {
    pub zh: String,
    pub en: String,
    pub jasm_name: String,
    pub aliases: Vec<String>,
}

/// What the catalogue knows about a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingEntry {
    pub display_name: String,
    pub canonical_en_name: String,
    pub jasm_name: Option<String>,
    pub aliases: Vec<String>,
}

/// The folder of a game below `resources/games`.
pub fn resource_folder(game_id: &str) -> Option<&'static str> {
    catalog_source::resource_folder(game_id)
}

/// The same `Arc` until an update of the list changes something.
pub fn character_config(game_id: &str) -> Arc<CharacterConfig> {
    let _ = game_id;
    todo!()
}

pub fn default_characters(game_id: &str) -> Vec<String> {
    character_config(game_id).default_characters.clone()
}

/// The form names are compared in: trimmed and in lower case.
pub fn normalize_name(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Looks a character up by any of its names.
pub fn mapping_entry(name: &str, game_id: &str) -> Option<MappingEntry> {
    let _ = (name, game_id);
    todo!()
}

/// The name the manager shows for a character, the given one when the catalogue does not know it.
pub fn display_name(name: &str, game_id: &str) -> String {
    mapping_entry(name, game_id).map_or_else(|| name.to_owned(), |entry| entry.display_name)
}

/// Every name of a character, the given one first. `known` adds the names of its folder.
pub fn alias_candidates(character_name: &str, game_id: &str, known: Option<&CharacterEntry>) -> Vec<String> {
    let _ = (character_name, game_id, known);
    todo!()
}
