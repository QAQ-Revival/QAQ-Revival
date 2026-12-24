//! Where a character's Mods are, and the list of characters.
//!
//! Several folders may stand for one character, named by any of its aliases. Arknights keeps
//! its library by category, item, part and version: there a character is an operator or a
//! category, and a Mod is a version whose name is the path below the character.

use super::{
    images::ImageSource,
    inventory::{Listing, Listings, ModFolder},
};
use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModCounts {
    pub mod_count: usize,
    pub enabled_count: usize,
}

/// A character's Mods in one of the game's loaders.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderCounts {
    pub loader: String,
    #[serde(flatten)]
    pub counts: ModCounts,
}

/// A character that has a folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharacterEntry {
    pub display_name: String,
    pub disk_name: String,
    pub canonical_en_name: Option<String>,
    /// The catalogue knows this character.
    pub mapped: bool,
    pub root: PathBuf,
    /// Mods of all loaders together once `mods::loaders::with_counts` went over the list.
    pub counts: ModCounts,
    /// Everything in the folder, Mods included.
    pub file_count: usize,
    pub has_info_json: bool,
    /// Empty while the game has a single loader.
    pub loaders: Vec<LoaderCounts>,
}

/// The characters of a library with what lies in their folders.
#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub entries: Vec<CharacterEntry>,
    pub listings: Listings,
}

/// A row of the character list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterSummary {
    pub name: String,
    #[serde(flatten)]
    pub counts: ModCounts,
    pub cover: Option<ImageSource>,
    pub loaders: Vec<LoaderCounts>,
    /// Official outfits besides the default one.
    pub skin_count: usize,
    /// Every name the character is known by.
    pub search_terms: Vec<String>,
    /// Arknights operators only.
    pub parts: Option<CharacterParts>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterParts {
    pub part_count: usize,
    pub enabled_part_count: usize,
    /// Keys of the parts the game itself has.
    pub original_parts: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct CharacterList {
    pub characters: Vec<CharacterSummary>,
    /// Every folder that was found, hidden characters included.
    pub entries: Vec<CharacterEntry>,
}

/// Where an import goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallTarget {
    pub character_name: String,
    /// Nothing while the game has no Mod folder.
    pub character_path: Option<PathBuf>,
}

/// An existing Mod found by its character and name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedMod {
    pub character_path: PathBuf,
    pub mod_path: PathBuf,
    pub folder_name: String,
    pub enabled: bool,
}

/// A character's value in one of the configuration's maps by character name.
#[derive(Clone, Debug, PartialEq)]
pub struct StoreEntry {
    /// The key it is saved under, or the canonical one when there is no value.
    pub key: String,
    pub value: Option<Value>,
    pub canonical_key: String,
}

/// The Mods in a character's folder.
pub fn mod_folders(character_path: &Path, game_id: &str) -> Vec<ModFolder> {
    let _ = (character_path, game_id);
    todo!()
}

/// The folder of a Mod by its name, which may carry the `DISABLED_` prefix.
pub fn mod_folder_path(character_path: &Path, name: &str, game_id: &str) -> PathBuf {
    let _ = (character_path, name, game_id);
    todo!()
}

/// The whole library. Callers at the same time share one reading; a finished one is never reused.
pub fn read_character_inventory(mods_path: &Path, game_id: &str) -> Result<Inventory> {
    let _ = (mods_path, game_id);
    todo!()
}

/// The entries of [`read_character_inventory`], none when the folder cannot be read.
pub fn list_character_directories(mods_path: &Path, game_id: &str) -> Vec<CharacterEntry> {
    let _ = (mods_path, game_id);
    todo!()
}

/// Reads the library and describes every visible character, in the order of the list.
pub fn read_character_list(mods_path: &Path, game_id: &str) -> Result<CharacterList> {
    let _ = (mods_path, game_id);
    todo!()
}

/// The user's own order first, then by the number of Mods, then by name.
pub fn sort_character_entries(entries: Vec<CharacterEntry>, game_id: &str) -> Vec<CharacterEntry> {
    let _ = (entries, game_id);
    todo!()
}

/// Finds a character's folder by any of its names.
pub fn resolve_character_entry(character_name: &str, game_id: &str) -> Option<CharacterEntry> {
    let _ = (character_name, game_id);
    todo!()
}

/// Like [`resolve_character_entry`] with the counts left at zero.
pub fn resolve_character_folder(character_name: &str, game_id: &str) -> Option<CharacterEntry> {
    let _ = (character_name, game_id);
    todo!()
}

pub fn resolve_character_path(character_name: &str, game_id: &str) -> Option<PathBuf> {
    resolve_character_folder(character_name, game_id).map(|entry| entry.root)
}

/// The folder an import of this character goes to, created when missing. Fails for a hidden
/// character. An Arknights package goes beside the library; what it holds decides its place.
pub fn resolve_install_target(character_name: &str, game_id: &str) -> Result<InstallTarget> {
    let _ = (character_name, game_id);
    todo!()
}

/// [`resolve_install_target`] without creating anything, also for hidden characters.
pub fn preview_install_target(character_name: &str, game_id: &str) -> Result<InstallTarget> {
    let _ = (character_name, game_id);
    todo!()
}

/// The folder of a Mod, or the one it would have when enabled if there is none.
pub fn resolve_character_mod_path(character_name: &str, mod_name: &str, game_id: &str) -> Result<Option<PathBuf>> {
    let _ = (character_name, mod_name, game_id);
    todo!()
}

/// An existing Mod of the primary loader, enabled or not.
pub fn resolve_existing_mod(character_name: &str, mod_name: &str, game_id: &str) -> Result<Option<ResolvedMod>> {
    let _ = (character_name, mod_name, game_id);
    todo!()
}

/// The name a character is saved under in the configuration.
pub fn canonical_character_key(character_name: &str, game_id: &str) -> String {
    let _ = (character_name, game_id);
    todo!()
}

/// Finds a character in a map by character name, under any of its names.
pub fn store_entry(store: &Value, character_name: &str, game_id: &str) -> StoreEntry {
    let _ = (store, character_name, game_id);
    todo!()
}

/// A character's value in the configuration map `field`, such as `pinnedMods` or `modOrders`,
/// with the key to save it under. A value saved under another name moves to the canonical one.
pub fn config_value(field: &str, character_name: &str, game_id: &str) -> Result<(String, Option<Value>)> {
    let _ = (field, character_name, game_id);
    todo!()
}

/// Keys of a Mod in caches by `character/Mod`, one for each name of the character.
pub fn character_mod_cache_keys(character_name: &str, mod_name: &str, game_id: &str) -> Vec<String> {
    let _ = (character_name, mod_name, game_id);
    todo!()
}

/// Remembers when a character was last used and returns its canonical name.
pub fn track_character_usage(character_name: &str, game_id: &str) -> Result<String> {
    let _ = (character_name, game_id);
    todo!()
}

/// Creates a folder for every character of the game that has none and is not hidden. Returns
/// how many were created.
pub fn ensure_default_character_folders(mods_path: &Path, game_id: &str) -> Result<usize> {
    let _ = (mods_path, game_id);
    todo!()
}

impl Listing {
    pub fn counts(&self) -> ModCounts {
        ModCounts {
            mod_count: self.mods.len(),
            enabled_count: self.mods.iter().filter(|folder| folder.enabled).count(),
        }
    }
}
