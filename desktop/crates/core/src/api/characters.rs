//! The character list and everything done to a character as a whole.

use crate::prelude::*;

pub use crate::characters::{
    catalog_source::CatalogRefresh,
    cleanup::{CleanupResult, LooseItem, LooseReason, LooseScan, MisplacedItem, MisplacedScan},
    context_menu::{
        CharacterCategory, CharacterMenuAction, CharacterMenuEntry, CharacterMenuOptions, character_menu,
    },
    directories::{CharacterParts, CharacterSummary, LoaderCounts, ModCounts},
    images::{ImageSource, NewImage},
    organization::{ImportPreview, ImportSummary},
    skins::{AppearanceSection, SectionKind, SkinRefresh},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Characters {
    pub characters: Vec<CharacterSummary>,
    pub hidden_count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedCover {
    pub name: String,
    pub cover: Option<ImageSource>,
    /// Other names of the character.
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenChange {
    pub game_id: String,
    pub hidden: bool,
    /// Mods that were switched off with the character.
    pub disabled_count: usize,
}

/// An update of the character list and of the outfits. Either may fail alone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogUpdate {
    pub game_id: String,
    pub characters: Option<CatalogRefresh>,
    pub skins: Option<SkinRefresh>,
    /// Folders created for new characters.
    pub added: usize,
    /// What happened to both, for the user.
    pub message: String,
}

/// Everything on the page that puts a library in order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrganizationPreview {
    pub legacy_import: ImportPreview,
    pub loose_root_folders: LooseScan,
    pub misplaced_mod_folders: MisplacedScan,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyMigration {
    pub summary: ImportSummary,
    /// What is left to do.
    pub preview: ImportPreview,
}

/// A Mod in the current game's folder, for the publishing pages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMod {
    pub character_name: String,
    pub mod_name: String,
    pub folder_name: String,
    /// The Mod's number on the market.
    pub mod_id: Option<u64>,
}

/// The characters of the current game with their Mods counted. Always reads the disk.
pub fn get_characters() -> Result<Characters> {
    todo!()
}

/// [`get_characters`] after forgetting the hotkeys read before.
pub fn refresh_characters() -> Result<Characters> {
    todo!()
}

/// Downloads the character list and the outfits of a game, the current one for `None`.
pub fn update_character_catalog(game_id: Option<&str>) -> Result<CatalogUpdate> {
    let _ = game_id;
    todo!()
}

pub fn get_hidden_characters(game_id: Option<&str>) -> Result<Vec<NamedCover>> {
    let _ = game_id;
    todo!()
}

/// Hiding a character switches its Mods off.
pub fn set_character_hidden(character_name: &str, hidden: bool, game_id: Option<&str>) -> Result<HiddenChange> {
    let _ = (character_name, hidden, game_id);
    todo!()
}

/// Every character a game has, with or without a folder.
pub fn get_default_characters(game_id: Option<&str>) -> Result<Vec<NamedCover>> {
    let _ = game_id;
    todo!()
}

pub fn save_character_order(order: Vec<String>) -> Result<()> {
    let _ = order;
    todo!()
}

pub fn save_mod_order(character_name: &str, order: Vec<String>) -> Result<()> {
    let _ = (character_name, order);
    todo!()
}

pub fn add_character(name: &str, cover: Option<NewImage>) -> Result<()> {
    let _ = (name, cover);
    todo!()
}

/// Moves a character's folder with all its Mods to the Recycle Bin.
pub fn delete_character(character_name: &str) -> Result<()> {
    let _ = character_name;
    todo!()
}

pub fn rename_character(old_name: &str, new_name: &str) -> Result<()> {
    let _ = (old_name, new_name);
    todo!()
}

/// The picture the user gave a character.
pub fn get_character_cover(character_name: &str) -> Result<Option<ImageSource>> {
    let _ = character_name;
    todo!()
}

pub fn set_character_cover(character_name: &str, image: NewImage) -> Result<ImageSource> {
    let _ = (character_name, image);
    todo!()
}

pub fn preview_character_organization() -> Result<OrganizationPreview> {
    todo!()
}

pub fn scan_legacy_import() -> Result<ImportPreview> {
    todo!()
}

/// Carries out the plan `token` stands for.
pub fn migrate_legacy_import(token: &str) -> Result<LegacyMigration> {
    let _ = token;
    todo!()
}

pub fn scan_loose_root_folders() -> Result<LooseScan> {
    todo!()
}

/// All loose items, or those with the given ids.
pub fn quarantine_loose_root_folders(selected: Option<&[String]>) -> Result<CleanupResult> {
    let _ = selected;
    todo!()
}

/// All misplaced Mods, or those with the given ids.
pub fn move_misplaced_mod_folders(selected: Option<&[String]>) -> Result<CleanupResult> {
    let _ = selected;
    todo!()
}

/// The Mods of some characters, of all when none are named.
pub fn dev_list_local_mods(characters: &[String]) -> Result<Vec<LocalMod>> {
    let _ = characters;
    todo!()
}
