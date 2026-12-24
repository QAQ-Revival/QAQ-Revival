//! Official outfits of characters and the sections users add beside them.

use super::images::{ImageSource, NewImage};
use crate::prelude::*;

pub const BASE_APPEARANCE_SECTION_ID: &str = "base";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SectionKind {
    /// The character's own look.
    #[default]
    Base,
    OfficialSkin,
    /// Arknights: used by several outfits.
    Shared,
    Custom,
}

/// A look of a character that Mods are sorted under.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppearanceSection {
    pub id: String,
    pub section_id: String,
    pub kind: SectionKind,
    pub official: bool,
    pub name: String,
    pub name_zh: String,
    pub name_en: String,
    pub aliases: Vec<String>,
    pub cover: Option<ImageSource>,
    pub skin_id: Option<String>,
    pub source_page_url: Option<String>,
    pub source_image_url: Option<String>,
    #[serde(rename = "type")]
    pub types: Vec<String>,
    pub gender_variant: Option<String>,
    pub mod_count: usize,
    pub enabled_count: usize,
}

/// A section the user added, as the configuration keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomSection {
    pub id: String,
    pub name: String,
    pub name_en: String,
    /// Whatever was saved, a date text or a number.
    pub created_at: Value,
    pub updated_at: Value,
}

/// A character of the outfit catalogue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinCharacter {
    pub character_id: String,
    pub name_zh: String,
    pub name_en: String,
    pub aliases: Vec<String>,
    pub skins: Vec<AppearanceSection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkinRefresh {
    pub added: usize,
    pub count: usize,
}

/// Whether a name can be a folder on Windows.
pub fn is_safe_path_segment(value: &str) -> bool {
    let _ = value;
    todo!()
}

/// The trimmed name, or an error that calls it `label`.
pub fn assert_safe_path_segment(value: &str, label: &str) -> Result<String> {
    let _ = (value, label);
    todo!()
}

/// Trimmed and cut to the length sections are saved with.
pub fn normalize_section_id(value: &str) -> String {
    value.trim().chars().take(180).collect()
}

pub fn is_custom_section_id(section_id: &str) -> bool {
    normalize_section_id(section_id).starts_with("custom:")
}

/// The catalogue name a renamed character still belongs to, empty when it was not renamed.
pub fn catalog_identity(character_name: &str, game_id: &str) -> String {
    let _ = (character_name, game_id);
    todo!()
}

pub fn skin_catalog_entry(character_name: &str, game_id: &str) -> Option<SkinCharacter> {
    let _ = (character_name, game_id);
    todo!()
}

pub fn official_sections(character_name: &str, game_id: &str) -> Vec<AppearanceSection> {
    skin_catalog_entry(character_name, game_id).map(|entry| entry.skins).unwrap_or_default()
}

pub fn official_skin_count(character_name: &str, game_id: &str) -> usize {
    let _ = (character_name, game_id);
    todo!()
}

pub fn custom_sections(character_name: &str, game_id: &str) -> Vec<CustomSection> {
    let _ = (character_name, game_id);
    todo!()
}

/// Saves the user's sections and returns them as they were kept.
pub fn set_custom_sections(character_name: &str, sections: Vec<CustomSection>, game_id: &str) -> Result<Vec<CustomSection>> {
    let _ = (character_name, sections, game_id);
    todo!()
}

/// Where the cover of a section is.
pub fn section_images_dir(character_name: &str, section_id: &str, game_id: &str) -> Result<PathBuf> {
    let _ = (character_name, section_id, game_id);
    todo!()
}

pub fn section_cover(character_name: &str, section_id: &str, game_id: &str) -> Option<ImageSource> {
    let _ = (character_name, section_id, game_id);
    todo!()
}

/// Replaces the cover of a section. The old one stays when anything fails.
pub fn save_section_cover(character_name: &str, section_id: &str, image: &NewImage, game_id: &str) -> Result<ImageSource> {
    let _ = (character_name, section_id, image, game_id);
    todo!()
}

/// All sections of a character: its own look, official outfits, shared, the user's.
pub fn section_definitions(character_name: &str, game_id: &str) -> Vec<AppearanceSection> {
    let _ = (character_name, game_id);
    todo!()
}

/// One section; an empty id is the character's own look.
pub fn section_definition(character_name: &str, section_id: &str, game_id: &str) -> Option<AppearanceSection> {
    let _ = (character_name, section_id, game_id);
    todo!()
}

/// The section of an official outfit by the outfit's id or its section's.
pub fn section_id_for_skin(character_name: &str, skin_id: &str, game_id: &str) -> Option<String> {
    let _ = (character_name, skin_id, game_id);
    todo!()
}

/// The section when it exists, the character's own look otherwise.
pub fn known_section_id(character_name: &str, section_id: &str, game_id: &str) -> String {
    let _ = (character_name, section_id, game_id);
    todo!()
}

/// Counts Mods, each given by its section and whether it is enabled, into the sections.
pub fn count_sections<'a>(
    definitions: Vec<AppearanceSection>,
    mods: impl IntoIterator<Item = (&'a str, bool)>,
) -> Vec<AppearanceSection> {
    let _ = mods.into_iter().count();
    let _ = definitions;
    todo!()
}

/// Downloads the outfits of a game. Outfits known before are never removed.
pub fn refresh_skin_catalog(game_id: &str) -> Result<SkinRefresh> {
    let _ = game_id;
    todo!()
}
