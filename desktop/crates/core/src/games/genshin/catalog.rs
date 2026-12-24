//! Characters and outfits from genshin-db, and where the game may be installed.

use super::GAME_ID;
use crate::prelude::*;

pub const EXECUTABLES: [&str; 2] = ["YuanShen.exe", "GenshinImpact.exe"];

/// The Chinese and the English list, in the order [`parse_characters`] takes them.
pub const CHARACTER_SOURCES: [&str; 2] = [
    "https://genshin-db-api.vercel.app/api/v5/characters?query=names&matchCategories=true&verboseCategories=true&resultLanguage=ChineseSimplified",
    "https://genshin-db-api.vercel.app/api/v5/characters?query=names&matchCategories=true&verboseCategories=true&resultLanguage=English",
];
pub const OUTFIT_SOURCES: [&str; 2] = [
    "https://genshin-db-api.vercel.app/api/v5/outfits?query=names&matchCategories=true&verboseCategories=true&resultLanguage=ChineseSimplified",
    "https://genshin-db-api.vercel.app/api/v5/outfits?query=names&matchCategories=true&verboseCategories=true&resultLanguage=English",
];

/// One playable character of the source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Character {
    pub name: String,
    pub en: String,
    pub aliases: Vec<String>,
    pub image: Option<String>,
}

/// The outfits of one character, as `skins/<game>.json` keeps them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterOutfits {
    pub name_zh: String,
    pub name_en: String,
    pub aliases: Vec<String>,
    pub skins: Vec<Outfit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outfit {
    pub id: String,
    pub section_id: String,
    pub source_fashion_id: String,
    pub name_zh: String,
    pub name_en: String,
    pub aliases: Vec<String>,
    pub release_version: String,
    #[serde(rename = "type")]
    pub kind: Vec<String>,
    pub image: String,
    pub source_image_url: String,
    pub source_page_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutfitCatalog {
    pub schema_version: u32,
    pub game_id: String,
    pub characters: Vec<CharacterOutfits>,
    pub source: OutfitSource,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutfitSource {
    pub name: String,
    pub url: String,
    pub urls: Vec<String>,
    pub license: String,
}

/// Reads the two answers of [`CHARACTER_SOURCES`].
pub fn parse_characters(_chinese: &Value, _english: &Value) -> Result<Vec<Character>> {
    todo!()
}

/// Reads the two answers of [`OUTFIT_SOURCES`].
pub fn parse_outfits(_chinese: &Value, _english: &Value) -> Result<OutfitCatalog> {
    let _ = GAME_ID;
    todo!()
}

/// Where the game may be, likeliest first. `registry` reads a value of a key such as
/// `HKCU\SOFTWARE\miHoYo\…`; `folders` are places to look in before all others.
pub fn game_path_candidates(_registry: impl Fn(&str, &str) -> Option<String>, _folders: &[PathBuf]) -> Vec<PathBuf> {
    todo!()
}
