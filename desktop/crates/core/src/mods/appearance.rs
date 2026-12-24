//! The outfit a Mod is sorted under.

use icu_normalizer::ComposingNormalizerBorrowed;

use super::metadata::{self, Metadata};
use crate::{
    characters::{
        cleanup::contains_chinese,
        directories::{self, CharacterEntry, ResolvedMod},
        skins::{self, AppearanceSection, BASE_APPEARANCE_SECTION_ID, SectionKind},
    },
    games::{
        arknights::appearance::{AppearanceScope, inspect_appearances},
        definitions::ARKNIGHTS,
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
pub fn stored_section_id(metadata: &Metadata) -> String {
    skins::normalize_section_id(saved(metadata, "appearanceSectionId"))
}

/// A text of the manager's own block, or of the top level, where older versions kept it.
fn saved<'a>(metadata: &'a Metadata, field: &str) -> &'a str {
    let own = metadata.manager().and_then(|manager| manager.get(field)).and_then(Value::as_str);
    own.filter(|text| !text.is_empty()).unwrap_or_else(|| metadata.text(field)).trim()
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
pub fn resolve_section_id(query: &SectionQuery) -> String {
    let SectionQuery { game_id, character_name, .. } = *query;
    if let Some(section_id) = query.requested.and_then(|target| requested_section_id(character_name, target, game_id)) {
        return section_id;
    }
    let read;
    let metadata = match query.metadata {
        Some(metadata) => metadata,
        None => {
            read = metadata::read_mod_metadata(query.mod_dir);
            &read
        }
    };
    let known;
    let definitions = match query.definitions {
        Some(definitions) => definitions,
        None => {
            known = skins::section_definitions(character_name, game_id);
            &known
        }
    };
    if !query.ignore_stored
        && let Some(section_id) = stored_section(metadata, definitions, game_id)
    {
        return section_id;
    }
    if game_id == ARKNIGHTS && !query.mod_dir.as_os_str().is_empty() {
        return match query.resource_section {
            Some(section_id) => section_id.to_owned(),
            None => resource_section(character_name, query.mod_dir, game_id)
                .map_or_else(|| BASE_APPEARANCE_SECTION_ID.to_owned(), |scope| scope.scope.section_id),
        };
    }
    let names = std::iter::once(query.mod_name.to_owned()).chain(metadata.tags());
    infer_section_id(names, definitions).unwrap_or(BASE_APPEARANCE_SECTION_ID).to_owned()
}

fn requested_section_id(character_name: &str, target: &AppearanceTarget, game_id: &str) -> Option<String> {
    let base = || BASE_APPEARANCE_SECTION_ID.to_owned();
    let section_id = skins::normalize_section_id(&target.section_id);
    if !section_id.is_empty() {
        if let Some(section) = skins::section_definition(character_name, &section_id, game_id) {
            return Some(section.section_id);
        }
        let skin_id = section_id.strip_prefix("skin:").unwrap_or(&section_id);
        return Some(skins::section_id_for_skin(character_name, skin_id, game_id).unwrap_or_else(base));
    }
    let skin_id = target.skin_id.trim();
    (!skin_id.is_empty()).then(|| skins::section_id_for_skin(character_name, skin_id, game_id).unwrap_or_else(base))
}

/// The saved section when it still exists and was not a guess that may be better now.
fn stored_section(metadata: &Metadata, definitions: &[AppearanceSection], game_id: &str) -> Option<String> {
    let section_id = stored_section_id(metadata);
    let source = saved(metadata, "classificationSource");
    let sorted_by_resources = game_id == ARKNIGHTS && ["auto", "arknights-resources"].contains(&source);
    let guessed = section_id == BASE_APPEARANCE_SECTION_ID && source == "base-fallback";
    if !section_id.is_empty()
        && !guessed
        && !sorted_by_resources
        && definitions.iter().any(|section| section.section_id == section_id)
    {
        return Some(section_id);
    }
    let skin_id = saved(metadata, "characterSkinId");
    if skin_id.is_empty() || sorted_by_resources {
        return None;
    }
    let skin = definitions.iter().find(|section| {
        section.kind == SectionKind::OfficialSkin
            && (section.skin_id.as_deref() == Some(skin_id)
                || section.id == skin_id
                || section.section_id == skin_id
                || section.section_id.strip_prefix("skin:") == Some(skin_id))
    });
    skin.map(|section| section.section_id.clone())
}

fn resource_section(character_name: &str, mod_dir: &Path, game_id: &str) -> Option<AppearanceScope> {
    let sections = skins::official_sections(character_name, game_id);
    match inspect_appearances(&[mod_dir.to_owned()], &sections) {
        Ok(scopes) => scopes.into_iter().next(),
        Err(error) => {
            warn!("resources of {}: {error:#}", mod_dir.display());
            None
        }
    }
}

/// Letters and digits only, so that `Snow-White (HD)` is found in `snow_white hd v2`.
fn compact(text: &str) -> String {
    const IGNORED: &str = "_-－–—·•.'\"`()[]{}【】（）<>《》:：|\\/";
    let folded = ComposingNormalizerBorrowed::new_nfkc().normalize(text).trim().to_lowercase();
    folded.chars().filter(|letter| !letter.is_whitespace() && !IGNORED.contains(*letter)).collect()
}

/// The one official outfit these names mention. Several, or none, say nothing.
fn infer_section_id(names: impl Iterator<Item = String>, definitions: &[AppearanceSection]) -> Option<&str> {
    let names: Vec<String> = names.map(|name| compact(&name)).filter(|name| !name.is_empty()).collect();
    // Shorter names are part of too many others.
    let is_useful = |alias: &str, compact: &str| compact.chars().count() >= if contains_chinese(alias) { 2 } else { 4 };
    let is_mentioned = |section: &&AppearanceSection| {
        [&section.name_zh, &section.name_en].into_iter().chain(&section.aliases).any(|alias| {
            let compact = compact(alias);
            is_useful(alias, &compact) && names.iter().any(|name| name.contains(&compact))
        })
    };
    let mut found = definitions
        .iter()
        .filter(|section| section.kind == SectionKind::OfficialSkin)
        .filter(is_mentioned)
        .map(|section| section.section_id.as_str());
    let first = found.next()?;
    found.all(|section_id| section_id == first).then_some(first)
}

/// Saves a Mod's section. `source` says who decided: `user`, `name-match`, `explicit-install`, …
pub fn write_section_metadata(
    mod_dir: &Path,
    character_name: &str,
    section_id: &str,
    game_id: &str,
    source: &str,
) -> Result<AssignedAppearance> {
    ensure!(mod_dir.exists(), t!("backend.ipc.mods.modFolderNotFound"));
    let section_id = skins::known_section_id(character_name, section_id, game_id);
    let skin_id = skins::section_definition(character_name, &section_id, game_id)
        .filter(|section| section.kind == SectionKind::OfficialSkin)
        .and_then(|section| section.skin_id)
        .filter(|id| !id.is_empty());
    let mut manager = metadata::read_mod_metadata(mod_dir).manager().cloned().unwrap_or_default();
    manager.insert("appearanceSectionId".into(), json!(section_id));
    manager.insert("classificationSource".into(), json!(source.chars().take(40).collect::<String>()));
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    manager.insert("appearanceAssignedAt".into(), json!(now));
    if game_id == ARKNIGHTS
        && let Some(scope) = resource_section(character_name, mod_dir, game_id)
    {
        manager.insert("arknightsScope".into(), json!(scope));
    }
    match &skin_id {
        Some(skin_id) => manager.insert("characterSkinId".into(), json!(skin_id)),
        None => manager.shift_remove("characterSkinId"),
    };
    metadata::update_metadata(mod_dir, json!({ "qaqm": manager }))?;
    Ok(AssignedAppearance { section_id, skin_id })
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
pub fn assign_installed_mod(installed: &InstalledMod) -> Result<AssignedAppearance> {
    let section_id = resolve_section_id(&SectionQuery {
        game_id: installed.game_id,
        character_name: installed.character_name,
        mod_name: installed.mod_name,
        mod_dir: installed.mod_dir,
        metadata: None,
        requested: installed.requested,
        ignore_stored: installed.ignore_stored,
        definitions: None,
        resource_section: None,
    });
    let asked = installed.requested.is_some_and(|target| !target.is_empty());
    let source = if !asked && section_id == BASE_APPEARANCE_SECTION_ID { "base-fallback" } else { installed.source };
    write_section_metadata(installed.mod_dir, installed.character_name, &section_id, installed.game_id, source)
}

/// An existing Mod of the current loader, enabled or not, that lies in its character's folder.
pub fn resolve_existing_mod_directory(
    character_name: &str,
    mod_name: &str,
    game_id: &str,
) -> Result<Option<ResolvedMod>> {
    let mod_name = skins::assert_safe_path_segment(mod_name, &t!("backend.validation.modName"))?;
    let found = directories::resolve_existing_mod(character_name, &mod_name, game_id)?;
    Ok(found.filter(|found| paths::is_inside(&found.mod_path, &found.character_path)))
}

/// The folder of a character that must exist. Its `display_name` is the name to go on with.
pub fn resolve_character(character_name: &str, game_id: &str) -> Result<CharacterEntry> {
    let label = t!("backend.validation.characterName");
    let name = skins::assert_safe_path_segment(character_name, &label)?;
    let mut entry = directories::resolve_character_folder(&name, game_id)
        .filter(|entry| entry.root.exists())
        .ok_or_else(|| Error::msg(t!("backend.ipc.characters.characterMissing")))?;
    entry.display_name = skins::assert_safe_path_segment(&entry.display_name, &label)?;
    Ok(entry)
}

/// The Mods of a character in the current loader's library.
pub fn character_mod_records(character_name: &str, game_id: &str) -> Vec<ModRecord> {
    let Some(folder) = directories::resolve_character_path(character_name, game_id) else { return Vec::new() };
    directories::mod_folders(&folder, game_id)
        .into_iter()
        .map(|folder| ModRecord { mod_name: folder.mod_name, mod_dir: folder.path })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(id: &str, name_zh: &str, name_en: &str) -> AppearanceSection {
        AppearanceSection {
            id: id.into(),
            section_id: format!("skin:{id}"),
            skin_id: Some(id.into()),
            kind: SectionKind::OfficialSkin,
            name_zh: name_zh.into(),
            name_en: name_en.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_name_means_an_outfit_only_when_it_mentions_exactly_one() {
        let sections = [section("snow", "雪白", "Snow-White"), section("sun", "晴", "Sun"), section("night", "夜宴", "Night Party")];
        let infer = |names: &[&str]| infer_section_id(names.iter().map(|name| (*name).to_owned()), &sections).map(str::to_owned);
        assert_eq!(infer(&["snow_white（ＨＤ） v2"]).as_deref(), Some("skin:snow"));
        assert_eq!(infer(&["Pack", "夜宴"]).as_deref(), Some("skin:night"));
        assert_eq!(infer(&["雪白 夜宴"]), None);
        assert_eq!(infer(&["晴 Sun"]), None, "names this short are part of too many others");
    }

    #[test]
    fn a_saved_section_counts_unless_it_is_gone_or_was_a_guess() {
        let sections = [section("snow", "雪白", "Snow-White"), AppearanceSection { section_id: "base".into(), ..Default::default() }];
        let stored = |manager: Value, game: &str| {
            let fields = json!({ "qaqm": manager }).as_object().unwrap().clone();
            stored_section(&Metadata(fields), &sections, game)
        };
        let saved = json!({ "appearanceSectionId": " skin:snow ", "classificationSource": "auto" });
        assert_eq!(stored(saved.clone(), "endfield").as_deref(), Some("skin:snow"));
        assert_eq!(stored(saved, ARKNIGHTS), None, "the resources of an Arknights Mod are looked at again");
        assert_eq!(stored(json!({ "appearanceSectionId": "custom:gone" }), "endfield"), None);
        assert_eq!(stored(json!({ "appearanceSectionId": "base", "classificationSource": "base-fallback" }), "endfield"), None);
        assert_eq!(stored(json!({ "characterSkinId": "snow" }), "endfield").as_deref(), Some("skin:snow"));
    }
}
