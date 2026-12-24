//! Official outfits of characters and the sections users add beside them.

use std::{
    collections::HashMap,
    fs,
    sync::{Arc, PoisonError, RwLock},
};

use sha2::{Digest, Sha256};

use super::{
    catalog,
    directories::{canonical_character_key, config_value_at, map_at},
    images::{self, ImageSource, NewImage},
    inventory,
    skin_catalog_source::{self, SkinCatalog},
};
use crate::{games::arknights, prelude::*};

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

const IDENTITIES: &str = "characterSkinCatalogIdentityByGame";
const CUSTOM_SECTIONS: &str = "characterSectionsByGame";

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
    let name = value.trim();
    let stem = name.split('.').next().unwrap_or_default().to_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|port| port.len() == 1 && matches!(port.as_bytes()[0], b'1'..=b'9'));
    !name.is_empty()
        && !name.ends_with('.')
        && !reserved
        && !name.chars().any(|c| c < ' ' || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
}

/// The trimmed name, or an error that calls it `label`.
pub fn assert_safe_path_segment(value: &str, label: &str) -> Result<String> {
    ensure!(is_safe_path_segment(value), t!("backend.characters.skins.unsupportedPathCharacters", label = label));
    Ok(value.trim().to_owned())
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
    let name = catalog::normalize_name(character_name);
    config::read(|config| {
        let store = config.value(IDENTITIES)[game_id].as_object();
        let found = store.into_iter().flatten().find(|(key, _)| catalog::normalize_name(key) == name);
        found.and_then(|(_, identity)| identity.as_str()).map(|identity| identity.trim().to_owned()).unwrap_or_default()
    })
}

/// Keeps the catalogue name of a character that gets another one; an empty name forgets it.
pub(crate) fn set_catalog_identity(config: &mut Config, character_name: &str, identity: &str, game_id: &str) {
    let name = catalog::normalize_name(character_name);
    let store = map_at(config, &[IDENTITIES, game_id]);
    store.retain(|key, _| catalog::normalize_name(key) != name);
    if !identity.trim().is_empty() {
        store.insert(character_name.trim().to_owned(), identity.trim().into());
    }
}

/// The outfits of a game, with characters by each of their names.
struct Skins {
    characters: Vec<SkinCharacter>,
    by_name: HashMap<String, usize>,
}

fn bundled_catalog(game_id: &str) -> SkinCatalog {
    let empty = || SkinCatalog { schema_version: 1, game_id: game_id.to_owned(), ..Default::default() };
    let Some(folder) = catalog::resource_folder(game_id) else { return empty() };
    let file = paths::resources_dir().join("games").join(folder).join("character-skins").join("catalog.json");
    if !file.exists() {
        return empty();
    }
    crate::json_store::read(&file).unwrap_or_else(|error| {
        warn!("could not read the outfits of {game_id}: {error:#}");
        empty()
    })
}

impl Skins {
    fn new(catalog: SkinCatalog) -> Self {
        let mut by_name = HashMap::new();
        let mut characters = Vec::new();
        for character in catalog.characters {
            let character_id = character.details.get("characterId").and_then(Value::as_str).unwrap_or_default();
            let trimmed = |name: &String| name.trim().to_owned();
            let found = SkinCharacter {
                character_id: character_id.trim().to_owned(),
                name_zh: trimmed(&character.name_zh),
                name_en: trimmed(&character.name_en),
                aliases: character.aliases.iter().map(trimmed).filter(|alias| !alias.is_empty()).collect(),
                skins: character.skins.into_iter().filter_map(official_section).collect(),
            };
            let names = [&found.name_zh, &found.name_en, &found.character_id].into_iter().chain(&found.aliases);
            for name in names.map(|name| catalog::normalize_name(name)).filter(|name| !name.is_empty()) {
                by_name.entry(name).or_insert(characters.len());
            }
            characters.push(found);
        }
        Self { characters, by_name }
    }

    /// The first character of the catalogue one of the names belongs to.
    fn find(&self, names: &[String]) -> Option<&SkinCharacter> {
        let index = names.iter().filter_map(|name| self.by_name.get(&catalog::normalize_name(name))).min()?;
        self.characters.get(*index)
    }
}

fn official_section(skin: skin_catalog_source::CatalogSkin) -> Option<AppearanceSection> {
    let id = skin.id.trim().to_owned();
    if id.is_empty() {
        return None;
    }
    let optional = |field: &str| Some(skin.text(field).to_owned()).filter(|text| !text.is_empty());
    let types = match skin.details.get("type") {
        Some(Value::Array(types)) => types.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        Some(Value::String(kind)) => vec![kind.clone()],
        _ => Vec::new(),
    };
    let section_id = if skin.section_id.is_empty() { format!("skin:{id}") } else { normalize_section_id(&skin.section_id) };
    let (name_zh, name_en) = (skin.name_zh.trim().to_owned(), skin.name_en.trim().to_owned());
    let name = [&name_zh, &name_en].into_iter().find(|name| !name.is_empty()).unwrap_or(&id).clone();
    Some(AppearanceSection {
        section_id,
        kind: SectionKind::OfficialSkin,
        official: true,
        name,
        cover: ImageSource::remote(skin.image(), &[skin.text("fallbackImageUrl")]),
        skin_id: Some(id.clone()),
        source_page_url: optional("sourcePageUrl"),
        source_image_url: optional("sourceImageUrl").or_else(|| optional("imageSourceUrl")),
        types,
        gender_variant: optional("genderVariant"),
        aliases: skin.aliases.iter().map(|alias| alias.trim().to_owned()).filter(|alias| !alias.is_empty()).collect(),
        id,
        name_zh,
        name_en,
        ..Default::default()
    })
}

static SKINS: RwLock<Option<HashMap<String, Arc<Skins>>>> = RwLock::new(None);

fn skins(game_id: &str) -> Arc<Skins> {
    if let Some(skins) = SKINS.read().unwrap_or_else(PoisonError::into_inner).as_ref().and_then(|cache| cache.get(game_id)) {
        return skins.clone();
    }
    // Loading holds the lock: a catalogue read before an update must not be kept after it.
    let mut cache = SKINS.write().unwrap_or_else(PoisonError::into_inner);
    let load = || Arc::new(Skins::new(skin_catalog_source::merge(game_id, bundled_catalog(game_id))));
    cache.get_or_insert_default().entry(game_id.to_owned()).or_insert_with(load).clone()
}

pub(super) fn forget_catalog(game_id: &str) {
    if let Some(cache) = SKINS.write().unwrap_or_else(PoisonError::into_inner).as_mut() {
        cache.remove(game_id);
    }
}

/// Downloads the outfits of a game. Outfits known before are never removed.
pub fn refresh_skin_catalog(game_id: &str) -> Result<SkinRefresh> {
    skin_catalog_source::refresh(game_id, bundled_catalog(game_id), &catalog::character_config(game_id))
}

pub fn skin_catalog_entry(character_name: &str, game_id: &str) -> Option<SkinCharacter> {
    skins(game_id).find(&catalog::alias_candidates(character_name, game_id, None)).cloned()
}

pub fn official_sections(character_name: &str, game_id: &str) -> Vec<AppearanceSection> {
    skin_catalog_entry(character_name, game_id).map(|entry| entry.skins).unwrap_or_default()
}

pub fn official_skin_count(character_name: &str, game_id: &str) -> usize {
    let names = catalog::alias_candidates(character_name, game_id, None);
    skins(game_id).find(&names).map_or(0, |character| character.skins.len())
}

/// Sections as they were saved: without a name, with another kind of id or twice they are left out.
fn normalize_custom_sections(sections: impl IntoIterator<Item = CustomSection>) -> Vec<CustomSection> {
    let mut kept: Vec<CustomSection> = Vec::new();
    for section in sections {
        let id = normalize_section_id(&section.id);
        let name: String = section.name.trim().chars().take(60).collect();
        if !is_custom_section_id(&id) || name.is_empty() || kept.iter().any(|other| other.id == id) {
            continue;
        }
        kept.push(CustomSection {
            id,
            name,
            name_en: section.name_en.trim().chars().take(80).collect(),
            created_at: section.created_at,
            updated_at: section.updated_at,
        });
    }
    kept
}

pub fn custom_sections(character_name: &str, game_id: &str) -> Vec<CustomSection> {
    let saved = config_value_at(&[CUSTOM_SECTIONS, game_id], character_name, game_id);
    let saved = match saved {
        Ok((_, value)) => value.unwrap_or_default(),
        Err(error) => {
            warn!("sections of {character_name}: {error:#}");
            return Vec::new();
        }
    };
    let sections = saved.as_array().into_iter().flatten().filter_map(|section| CustomSection::deserialize(section).ok());
    normalize_custom_sections(sections)
}

/// Saves the user's sections and returns them as they were kept.
pub fn set_custom_sections(character_name: &str, sections: Vec<CustomSection>, game_id: &str) -> Result<Vec<CustomSection>> {
    let name = canonical_character_key(character_name, game_id);
    let sections = normalize_custom_sections(sections);
    config::update(|config| {
        let store = map_at(config, &[CUSTOM_SECTIONS, game_id]);
        if sections.is_empty() {
            store.shift_remove(&name);
        } else {
            store.insert(name, sections.iter().map(saved_section).collect());
        }
        Ok(())
    })?;
    Ok(sections)
}

/// The form the configuration keeps a section in.
fn saved_section(section: &CustomSection) -> Value {
    json!({
        "id": section.id,
        "sectionId": section.id,
        "kind": "custom",
        "official": false,
        "name": section.name,
        "nameZh": section.name,
        "nameEn": section.name_en,
        "createdAt": section.created_at,
        "updatedAt": section.updated_at,
    })
}

/// Where the cover of a section is.
pub fn section_images_dir(character_name: &str, section_id: &str, game_id: &str) -> Result<PathBuf> {
    let name = assert_safe_path_segment(character_name, &t!("backend.characters.skins.characterNameLabel"))?;
    let digest = Sha256::digest(normalize_section_id(section_id));
    let key: String = digest.iter().take(12).map(|byte| format!("{byte:02x}")).collect();
    Ok(images::character_images_dir(&name, game_id)?.join("sections").join(key))
}

pub fn section_cover(character_name: &str, section_id: &str, game_id: &str) -> Option<ImageSource> {
    let folder = section_images_dir(character_name, section_id, game_id).ok()?;
    ImageSource::file(images::find_cover_in_dir(&folder)?)
}

/// Replaces the cover of a section. The old one stays when anything fails.
pub fn save_section_cover(character_name: &str, section_id: &str, image: &NewImage, game_id: &str) -> Result<ImageSource> {
    let extension = image.extension().filter(|extension| {
        [".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp"].contains(&extension.as_ref())
    });
    match image {
        NewImage::File(path) => ensure!(path.exists(), t!("backend.characters.skins.coverImageNotFound")),
        NewImage::Bytes { bytes, .. } => ensure!(!bytes.is_empty(), t!("backend.characters.skins.coverImageIsEmpty")),
    }
    let extension = extension.with_context(|| t!("backend.characters.skins.unsupportedCoverImageFormat"))?;
    let folder = section_images_dir(character_name, section_id, game_id)?;
    replace_cover(&folder, &extension, image)?;
    section_cover(character_name, section_id, game_id)
        .with_context(|| t!("backend.characters.skins.coverImageCouldNotBePrepared"))
}

fn replace_cover(folder: &Path, extension: &str, image: &NewImage) -> Result<()> {
    fs::create_dir_all(folder)?;
    let operation = uuid::Uuid::new_v4();
    let target = folder.join(format!("_cover{extension}"));
    let temporary = folder.join(format!("._cover-{operation}{extension}"));
    let prepared = image.write_to(&temporary).and_then(|()| {
        ensure!(fs::metadata(&temporary)?.len() > 0, t!("backend.characters.skins.coverImageCouldNotBePrepared"));
        Ok(())
    });
    let mut backups = Vec::new();
    let replaced = prepared.and_then(|()| {
        for entry in inventory::read_folder(folder)? {
            if entry.path.file_stem().is_some_and(|stem| stem == "_cover") {
                let backup = folder.join(format!(".{}.backup-{operation}", entry.name));
                fs::rename(&entry.path, &backup)?;
                backups.push((entry.path, backup));
            }
        }
        Ok(fs::rename(&temporary, &target)?)
    });
    if replaced.is_err() {
        let _ = fs::remove_file(&temporary);
        for (original, backup) in backups.iter().rev() {
            let _ = fs::rename(backup, original);
        }
    } else {
        for (_, backup) in &backups {
            let _ = fs::remove_file(backup);
        }
    }
    replaced
}

/// All sections of a character: its own look, official outfits, shared, the user's.
pub fn section_definitions(character_name: &str, game_id: &str) -> Vec<AppearanceSection> {
    let mut sections = vec![AppearanceSection {
        id: BASE_APPEARANCE_SECTION_ID.into(),
        section_id: BASE_APPEARANCE_SECTION_ID.into(),
        kind: SectionKind::Base,
        official: true,
        name: "原角色".into(),
        name_zh: "原角色".into(),
        name_en: "Original".into(),
        cover: images::character_cover(character_name, game_id),
        ..Default::default()
    }];
    sections.extend(official_sections(character_name, game_id));
    if game_id == arknights::GAME {
        let name = t!("arknights.sharedSection");
        sections.push(AppearanceSection {
            id: arknights::appearance::SHARED_SECTION.into(),
            section_id: arknights::appearance::SHARED_SECTION.into(),
            kind: SectionKind::Shared,
            official: true,
            name: name.clone(),
            name_zh: name,
            name_en: "Shared / Multiple outfits".into(),
            ..Default::default()
        });
    }
    sections.extend(custom_sections(character_name, game_id).into_iter().map(|section| AppearanceSection {
        cover: section_cover(character_name, &section.id, game_id),
        section_id: section.id.clone(),
        id: section.id,
        kind: SectionKind::Custom,
        name_zh: section.name.clone(),
        name: section.name,
        name_en: section.name_en,
        ..Default::default()
    }));
    sections
}

/// One section; an empty id is the character's own look.
pub fn section_definition(character_name: &str, section_id: &str, game_id: &str) -> Option<AppearanceSection> {
    let id = normalize_section_id(section_id);
    let id = if id.is_empty() { BASE_APPEARANCE_SECTION_ID } else { &id };
    section_definitions(character_name, game_id).into_iter().find(|section| section.section_id == id)
}

/// The section of an official outfit by the outfit's id or its section's.
pub fn section_id_for_skin(character_name: &str, skin_id: &str, game_id: &str) -> Option<String> {
    let id = skin_id.trim();
    let section = format!("skin:{id}");
    official_sections(character_name, game_id)
        .into_iter()
        .find(|skin| !id.is_empty() && (skin.id == id || skin.section_id == id || skin.section_id == section))
        .map(|skin| skin.section_id)
}

/// The section when it exists, the character's own look otherwise.
pub fn known_section_id(character_name: &str, section_id: &str, game_id: &str) -> String {
    section_definition(character_name, section_id, game_id)
        .map_or_else(|| BASE_APPEARANCE_SECTION_ID.to_owned(), |section| section.section_id)
}

/// Counts Mods, each given by its section and whether it is enabled, into the sections. One of
/// an unknown section counts as the character's own look.
pub fn count_sections<'a>(
    mut definitions: Vec<AppearanceSection>,
    mods: impl IntoIterator<Item = (&'a str, bool)>,
) -> Vec<AppearanceSection> {
    let places: HashMap<String, usize> =
        definitions.iter().enumerate().map(|(place, section)| (section.section_id.clone(), place)).collect();
    for (section_id, enabled) in mods {
        let place = places.get(section_id).or_else(|| places.get(BASE_APPEARANCE_SECTION_ID));
        if let Some(section) = place.and_then(|place| definitions.get_mut(*place)) {
            section.mod_count += 1;
            section.enabled_count += usize::from(enabled);
        }
    }
    definitions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_windows_cannot_keep_are_refused() {
        for name in ["", "  ", ".", "..", "a/b", "a:b", "角色?", "name.", "con", "LPT1.txt", "a\u{1}"] {
            assert!(!is_safe_path_segment(name), "{name:?}");
        }
        for name in [" 角色 ", "零号·安比", "COM0", "console", "11号", ".hidden", "a.b"] {
            assert!(is_safe_path_segment(name), "{name:?}");
        }
        assert_eq!(assert_safe_path_segment(" 角色 ", "名称").unwrap(), "角色");
        assert!(assert_safe_path_segment("a/b", "名称").unwrap_err().to_string().starts_with("名称"));
    }

    #[test]
    fn saved_sections_are_cleaned_and_keep_the_form_of_the_configuration() {
        let saved = json!([
            { "id": "custom:1", "sectionId": "custom:1", "kind": "custom", "name": " 泳装 ", "nameZh": "泳装", "createdAt": "2026-01-01", "updatedAt": null },
            { "id": "custom:1", "name": "twice" }, { "id": "skin:1", "name": "official" }, { "id": "custom:2", "name": " " }
        ]);
        let sections = saved.as_array().unwrap().iter().map(|section| CustomSection::deserialize(section).unwrap());
        let kept = normalize_custom_sections(sections);
        assert_eq!(kept.len(), 1);
        let expected = json!({ "id": "custom:1", "sectionId": "custom:1", "kind": "custom", "official": false, "name": "泳装",
            "nameZh": "泳装", "nameEn": "", "createdAt": "2026-01-01", "updatedAt": null });
        assert_eq!(saved_section(&kept[0]), expected);
    }

    #[test]
    fn a_new_cover_replaces_the_old_one_whatever_its_kind_and_a_failure_keeps_it() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("_cover.png"), "old").unwrap();
        let new = |bytes: &[u8]| NewImage::Bytes { mime: "image/jpeg".into(), bytes: bytes.to_vec() };
        assert!(replace_cover(folder.path(), ".jpg", &new(b"")).is_err());
        assert_eq!(images::find_cover_in_dir(folder.path()).unwrap().file_name().unwrap(), "_cover.png");
        replace_cover(folder.path(), ".jpg", &new(b"new")).unwrap();
        let files: Vec<_> = inventory::read_folder(folder.path()).unwrap().into_iter().map(|entry| entry.name).collect();
        assert_eq!(files, ["_cover.jpg"]);
    }

    #[test]
    fn mods_of_unknown_sections_count_as_the_characters_own_look() {
        let section = |id: &str| AppearanceSection { section_id: id.into(), ..Default::default() };
        let counted = count_sections(vec![section("base"), section("skin:a")], [("skin:a", true), ("gone", true), ("base", false)]);
        assert_eq!(counted.iter().map(|section| (section.mod_count, section.enabled_count)).collect::<Vec<_>>(), [(2, 1), (1, 1)]);
    }

    #[test]
    fn a_character_is_found_by_the_first_entry_any_of_its_names_belongs_to() {
        let catalog: SkinCatalog = serde_json::from_value(json!({ "gameId": "zzz", "characters": [
            { "nameZh": "安比", "nameEn": "Anby", "skins": [{ "id": "a", "sectionId": "skin:a", "nameZh": "新装", "type": "Paid",
                "image": "https://enka.network/ui/a.png" }] },
            { "nameZh": "零号·安比", "nameEn": "SSAnby", "aliases": ["安比"], "skins": [] }
        ] }))
        .unwrap();
        let skins = Skins::new(catalog);
        let entry = skins.find(&["SSAnby".into(), " anby".into()]).unwrap();
        assert_eq!((entry.name_zh.as_str(), entry.skins[0].types.as_slice()), ("安比", ["Paid".to_owned()].as_slice()));
        assert!(matches!(entry.skins[0].cover, Some(ImageSource::Remote { .. })));
        assert!(skins.find(&["nobody".into()]).is_none());
    }
}
