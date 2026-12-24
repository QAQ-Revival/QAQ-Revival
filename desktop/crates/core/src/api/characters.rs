//! The character list and everything done to a character as a whole.

use std::fs;

use crate::{
    characters::{
        catalog, catalog_source, cleanup,
        directories::{self, CharacterList},
        editing, hidden, images,
        inventory::{EntryKind, read_folder},
        libraries, organization, shelves, skins,
    },
    desktop::notifications::{ALL_CHARACTERS, ModsChanged, notify_character_list_changed},
    games::{arknights, settings},
    mods::hotkeys::invalidate_hotkeys_for_game,
    prelude::*,
};

pub use crate::characters::{
    catalog_source::CatalogRefresh,
    cleanup::{CleanupResult, LooseItem, LooseReason, LooseScan, MisplacedItem, MisplacedScan},
    context_menu::{CharacterFiling, CharacterMenuAction, CharacterMenuEntry, CharacterMenuOptions, character_menu},
    directories::{CharacterParts, CharacterSummary, LoaderCounts, ModCounts},
    images::{COVERS_CHANGED, ImageSource, NewImage},
    organization::{ImportPreview, ImportSummary},
    shelves::{CHARACTERS as CHARACTERS_TAB, LibraryShelves, LibraryTab, Place},
    skins::{AppearanceSection, SectionKind, SkinRefresh},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Characters {
    pub characters: Vec<CharacterSummary>,
    /// The tabs of the library. Nothing for Arknights, which has categories of its own.
    pub library: Option<LibraryShelves>,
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
    operation_log::run("get-characters", (), read_characters)
}

fn read_characters() -> Result<Characters> {
    let game_id = settings::active_game_id();
    let mods_path = settings::existing_mods_path(&game_id)?;
    if game_id == arknights::GAME {
        arknights::service::ready()?;
    }
    if let Err(error) = libraries::open(&mods_path, &game_id) {
        warn!("the library could not be prepared: {error:#}");
    }
    let CharacterList { characters, library, .. } = directories::read_character_list(&mods_path, &game_id)?;
    Ok(Characters { characters, library, hidden_count: hidden::hidden_characters(&game_id).len() })
}

/// [`get_characters`] after forgetting the hotkeys read before.
pub fn refresh_characters() -> Result<Characters> {
    operation_log::run("character:refresh", (), || {
        invalidate_hotkeys_for_game(&settings::active_game_id());
        read_characters()
    })
}

/// Downloads the character list and the outfits of a game, the current one for `None`.
pub fn update_character_catalog(game_id: Option<&str>) -> Result<CatalogUpdate> {
    operation_log::run("character:update-catalog", game_id, || {
        let game_id = game_id.map_or_else(settings::active_game_id, str::to_owned);
        invalidate_hotkeys_for_game(&game_id);
        let characters = catalog_source::refresh(&game_id, true);
        // The outfits are matched with the new list.
        let skins = skins::refresh_skin_catalog(&game_id);
        let message = [
            match &characters {
                Ok(_) => t!("backend.ipc.characters.catalogUpdated"),
                Err(error) => format!("{error:#}"),
            },
            match &skins {
                Ok(found) => t!("backend.ipc.characters.appearancesUpdated", added = found.added, count = found.count),
                Err(error) => format!("{error:#}"),
            },
        ]
        .join("；");
        ensure!(characters.is_ok() || skins.is_ok(), message);
        let mods_path = settings::mods_path(&game_id).filter(|folder| characters.is_ok() && folder.exists());
        let added = match mods_path {
            Some(folder) => directories::ensure_default_character_folders(&folder, &game_id).map_err(|error| {
                Error::msg(t!("backend.ipc.characters.defaultFoldersFailed", reason = format!("{error:#}")))
            })?,
            None => 0,
        };
        notify_character_list_changed(ModsChanged::of(game_id.as_str(), ALL_CHARACTERS));
        Ok(CatalogUpdate { game_id, characters: characters.ok(), skins: skins.ok(), added, message })
    })
}

fn covers(names: Vec<String>, game_id: &str) -> Vec<NamedCover> {
    let covers = images::CoverLookup::new(game_id, None);
    names
        .into_iter()
        .map(|name| {
            let mut aliases = catalog::alias_candidates(&name, game_id, None);
            let folder = || directories::resolve_character_path(&name, game_id);
            let cover = covers.cover(&catalog::display_name(&name, game_id), &aliases, folder);
            aliases.retain(|alias| *alias != name);
            NamedCover { name, cover, aliases }
        })
        .collect()
}

/// The hidden characters of a game, the current one for `None`.
pub fn get_hidden_characters(game_id: Option<&str>) -> Result<Vec<NamedCover>> {
    operation_log::run("character:list-hidden", game_id, || {
        let game_id = settings::settings_game(game_id)?.id();
        Ok(covers(hidden::hidden_characters(&game_id), &game_id))
    })
}

/// Hiding a character switches its Mods off.
pub fn set_character_hidden(character_name: &str, hidden: bool, game_id: Option<&str>) -> Result<HiddenChange> {
    operation_log::run("character:set-hidden", json!({ "characterName": character_name, "gameId": game_id }), || {
        let game_id = settings::settings_game(game_id)?.id();
        let disabled_count = editing::set_character_hidden(&game_id, character_name, hidden)?;
        Ok(HiddenChange { game_id, hidden, disabled_count })
    })
}

/// Every character a game has, with or without a folder.
pub fn get_default_characters(game_id: Option<&str>) -> Result<Vec<NamedCover>> {
    operation_log::run("get-default-characters", json!({ "gameId": game_id }), || {
        let game_id = game_id.map_or_else(settings::active_game_id, str::to_owned);
        Ok(covers(catalog::default_characters(&game_id), &game_id))
    })
}

pub fn save_character_order(order: Vec<String>) -> Result<()> {
    operation_log::run("save-character-order", (), || {
        settings::set_character_order(&settings::active_game_id(), &order)
    })
}

pub fn save_mod_order(character_name: &str, order: Vec<String>) -> Result<()> {
    operation_log::run("save-mod-order", json!({ "characterName": character_name }), || {
        let name = directories::canonical_character_key(character_name, &settings::active_game_id());
        config::update(|config| {
            directories::map_at(config, &["modOrders"]).insert(name, json!(order));
            Ok(())
        })
    })
}

/// Without a place the name decides under which tab the folder goes.
pub fn add_character(name: &str, cover: Option<NewImage>, place: Option<Place>) -> Result<()> {
    operation_log::run("add-character", json!({ "name": name, "place": place }), || {
        editing::add_character(&settings::active_game_id(), name, cover.as_ref(), place.as_ref())
    })
}

/// Puts a folder under another tab or kind of a sorted library.
pub fn set_character_place(name: &str, place: &Place) -> Result<()> {
    operation_log::run("character:set-place", json!({ "characterName": name, "place": place }), || {
        editing::set_character_place(&settings::active_game_id(), name, place)
    })
}

/// Moves a character's folder with all its Mods to the Recycle Bin.
pub fn delete_character(character_name: &str) -> Result<()> {
    operation_log::run("delete-character", character_name, || {
        editing::delete_character(&settings::active_game_id(), character_name)
    })
}

pub fn rename_character(old_name: &str, new_name: &str) -> Result<()> {
    operation_log::run("rename-character", json!({ "oldName": old_name, "newName": new_name }), || {
        editing::rename_character(&settings::active_game_id(), old_name, new_name)
    })
}

/// The picture the user gave a character.
pub fn get_character_cover(character_name: &str) -> Result<Option<ImageSource>> {
    operation_log::run("get-character-cover", character_name, || {
        let file = images::find_character_cover_file(character_name, &settings::active_game_id(), None);
        Ok(file.and_then(ImageSource::file))
    })
}

pub fn set_character_cover(character_name: &str, image: NewImage) -> Result<ImageSource> {
    operation_log::run("set-character-cover", json!({ "characterName": character_name }), || {
        images::save_character_cover(character_name, &settings::active_game_id(), &image)
    })
}

fn active_library() -> Result<(PathBuf, String)> {
    let game_id = settings::active_game_id();
    libraries::settled();
    Ok((settings::existing_mods_path(&game_id)?, game_id))
}

pub fn preview_character_organization() -> Result<OrganizationPreview> {
    operation_log::run("character:organize-preview", (), || {
        let (mods_path, game_id) = active_library()?;
        Ok(OrganizationPreview {
            legacy_import: organization::preview_organization(&mods_path, &game_id),
            loose_root_folders: cleanup::scan_loose_folders(&mods_path, &game_id)?,
            misplaced_mod_folders: cleanup::scan_misplaced_mods(&mods_path, &game_id)?,
        })
    })
}

pub fn scan_legacy_import() -> Result<ImportPreview> {
    operation_log::run("legacy-import:scan", (), || {
        let (mods_path, game_id) = active_library()?;
        Ok(organization::preview_organization(&mods_path, &game_id))
    })
}

/// Carries out the plan `token` stands for.
pub fn migrate_legacy_import(token: &str) -> Result<LegacyMigration> {
    operation_log::run("legacy-import:migrate", (), || {
        let (mods_path, game_id) = active_library()?;
        let summary = organization::migrate(&mods_path, &game_id, token)?;
        Ok(LegacyMigration { summary, preview: organization::preview_organization(&mods_path, &game_id) })
    })
}

pub fn scan_loose_root_folders() -> Result<LooseScan> {
    operation_log::run("mods-root:scan-loose-folders", (), || {
        let (mods_path, game_id) = active_library()?;
        cleanup::scan_loose_folders(&mods_path, &game_id)
    })
}

/// All loose items, or those with the given ids.
pub fn quarantine_loose_root_folders(selected: Option<&[String]>) -> Result<CleanupResult> {
    operation_log::run("mods-root:quarantine-loose-folders", (), || {
        cleanup::quarantine_loose_folders(&settings::active_game_id(), selected)
    })
}

/// All misplaced Mods, or those with the given ids.
pub fn move_misplaced_mod_folders(selected: Option<&[String]>) -> Result<CleanupResult> {
    operation_log::run("mods-root:move-misplaced-folders", (), || {
        cleanup::move_misplaced_mods(&settings::active_game_id(), selected)
    })
}

/// The Mods of some characters, of all when none are named.
pub fn dev_list_local_mods(characters: &[String]) -> Result<Vec<LocalMod>> {
    operation_log::run("dev:list-local-mods", (), || {
        let (mods_path, _) = active_library()?;
        let mut found = Vec::new();
        for character in shelves::items(&mods_path)? {
            if !characters.is_empty() && !characters.contains(&character.name) {
                continue;
            }
            let entries = read_folder(&character.root).with_context(|| character.root.display().to_string())?;
            for folder in entries.into_iter().filter(|entry| entry.kind == EntryKind::Folder) {
                let id = fs::read_to_string(folder.path.join(".qaqmod_id")).unwrap_or_default();
                found.push(LocalMod {
                    character_name: character.name.clone(),
                    mod_name: folder.name.strip_prefix("DISABLED_").unwrap_or(&folder.name).to_owned(),
                    mod_id: id.trim().parse().ok().filter(|id| *id != 0),
                    folder_name: folder.name,
                });
            }
        }
        Ok(found)
    })
}
