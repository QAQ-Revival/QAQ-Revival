//! Adding, renaming, hiding and deleting a character with everything that is kept by its name.

use std::{collections::HashSet, fs};

use super::{
    catalog,
    directories::{self, canonical_character_key, find_in_store, map_at, mod_folders, value_at},
    hidden::{self, DisableMove},
    images::{self, NewImage},
    inventory::{DISABLED_PREFIX, EntryKind, read_folder, without_disabled_prefix},
    item_moves, libraries,
    organization::LEGACY_CONTAINERS,
    shelves::{self, Place},
    skins::{self, assert_safe_path_segment},
};
use crate::{
    desktop::notifications::{ModsChanged, notify_character_list_changed},
    games::{
        arknights::{self, layout},
        definitions::ENDFIELD,
        settings,
    },
    mods::conflicts::clear_conflict_cache,
    overlay,
    persist::{
        service::{PrepareOptions, prepare},
        tracking::is_persist_bridge_enabled,
    },
    prelude::*,
    system::files::{move_directory_with_fallback, move_path_to_recycle_bin},
};

/// Maps of the configuration by character name.
const STORES: [&str; 3] = ["modOrders", "pinnedMods", "characterUsage"];

/// A place whose names can become folders.
fn safe_place(place: &Place) -> Result<Place> {
    let safe = |name: &str| assert_safe_path_segment(name, &t!("characters.categories.choose"));
    Ok(Place { tab: safe(&place.tab)?, kind: place.kind.as_deref().map(safe).transpose()? })
}

/// A character without Mods, with a picture when one is given. Without a place its name decides
/// under which tab it goes.
pub fn add_character(game_id: &str, name: &str, cover: Option<&NewImage>, place: Option<&Place>) -> Result<()> {
    let name = assert_safe_path_segment(name, &t!("backend.validation.characterName"))?;
    let mods_path = settings::existing_mods_path(game_id)?;
    libraries::settled();
    let folder = if directories::is_by_part(game_id) {
        layout::character_root(&mods_path, &name)
    } else {
        shelves::new_root(&mods_path, &name, place.map(safe_place).transpose()?.as_ref())?
    };
    ensure!(paths::is_inside(&folder, &mods_path), t!("backend.characters.directories.invalidCharacterPath"));
    let is_taken = folder.exists() || directories::resolve_character_folder(&name, game_id).is_some();
    ensure!(!is_taken, t!("backend.ipc.characters.characterAlreadyExists"));
    fs::create_dir_all(&folder).with_context(|| folder.display().to_string())?;
    if let Some(cover) = cover {
        images::save_character_cover(&name, game_id, cover)?;
    }
    clear_conflict_cache(Some(&name), game_id);
    notify_character_list_changed(ModsChanged::of(game_id, name));
    Ok(())
}

/// Every name something of a character may be saved under, and the one it should be.
struct SavedNames {
    names: Vec<String>,
    canonical: String,
}

impl SavedNames {
    fn of(character_name: &str, game_id: &str) -> Self {
        let folder = directories::resolve_character_folder(character_name, game_id);
        Self {
            names: catalog::alias_candidates(character_name, game_id, folder.as_ref()),
            canonical: canonical_character_key(character_name, game_id),
        }
    }

    /// Takes the character's value out of a map of the configuration.
    fn take(&self, config: &mut Config, path: &[&str]) -> Option<Value> {
        let key = find_in_store(value_at(config, path), &self.names, self.canonical.clone());
        key.value?;
        map_at(config, path).shift_remove(&key.key)
    }
}

/// Changes the user's order of the characters, if there is one.
fn edit_order(config: &mut Config, game_id: &str, edit: impl FnOnce(&mut Vec<String>)) {
    const BY_GAME: &str = "characterOrdersByGame";
    // Endfield's order is older than the map by game, and older managers still read it there.
    const ENDFIELD_ORDER: &str = "characterOrder";
    let saved = match value_at(config, &[BY_GAME, game_id]) {
        Value::Array(order) => Some(order),
        _ if game_id == ENDFIELD => config.value(ENDFIELD_ORDER).as_array(),
        _ => None,
    };
    let Some(saved) = saved.filter(|order| !order.is_empty()) else { return };
    let mut order: Vec<String> = saved.iter().filter_map(Value::as_str).map(str::to_owned).collect();
    edit(&mut order);
    map_at(config, &[BY_GAME]).insert(game_id.to_owned(), json!(order));
    if game_id == ENDFIELD {
        config.set(ENDFIELD_ORDER, order);
    }
}

/// Moves a character's folder with all its Mods to the Recycle Bin and forgets what was saved
/// about it.
pub fn delete_character(game_id: &str, character_name: &str) -> Result<()> {
    let name = assert_safe_path_segment(character_name, &t!("backend.validation.characterName"))?;
    settings::existing_mods_path(game_id)?;
    let saved = SavedNames::of(&name, game_id);
    let folder = directories::resolve_character_path(&name, game_id);
    let folder = folder.with_context(|| t!("backend.ipc.characters.characterNotFound"))?;
    move_path_to_recycle_bin(&folder, "delete character")?;
    config::update(|config| {
        edit_order(config, game_id, |order| order.retain(|other| *other != name));
        saved.take(config, &["pinnedMods"]);
        saved.take(config, &[skins::CUSTOM_SECTIONS, game_id]);
        skins::set_catalog_identity(config, &name, "", game_id);
        Ok(())
    })?;
    let pictures = images::character_images_dir(&name, game_id)?;
    if let Err(error) = move_path_to_recycle_bin(&pictures, "delete character appearance covers") {
        warn!("could not recycle the pictures of {name}: {error:#}");
    }
    clear_conflict_cache(Some(&name), game_id);
    notify_character_list_changed(ModsChanged::of(game_id, name.as_str()));
    info!("deleted character to the Recycle Bin: {name}");
    Ok(())
}

pub fn rename_character(game_id: &str, old_name: &str, new_name: &str) -> Result<()> {
    ensure!(!new_name.trim().is_empty(), t!("backend.ipc.characters.nameEmpty"));
    let old_name = assert_safe_path_segment(old_name, &t!("backend.validation.oldCharacterName"))?;
    let new_name = assert_safe_path_segment(new_name, &t!("backend.validation.newCharacterName"))?;
    if new_name == old_name {
        return Ok(());
    }
    let folder = directories::resolve_character_path(&old_name, game_id);
    // WWMI finds its Mods by the English folder names.
    let is_fixed =
        game_id == "wuthering-waves" && folder.is_some() && catalog::mapping_entry(&old_name, game_id).is_some();
    ensure!(!is_fixed, t!("backend.ipc.characters.wuwaMappedCharacterRenameUnsupported"));
    // Under its new name the character still gets the outfits and names of the catalogue.
    let identity = Some(skins::catalog_identity(&old_name, game_id)).filter(|name| !name.is_empty()).or_else(|| {
        let entry = skins::skin_catalog_entry(&old_name, game_id)?;
        [entry.name_zh, entry.name_en, entry.character_id].into_iter().find(|name| !name.is_empty())
    });
    let mods_path = settings::existing_mods_path(game_id)?;
    let from = folder.with_context(|| t!("backend.ipc.characters.characterMissing"))?;
    // An item stays under its tab.
    let (to, is_taken) = if directories::is_by_part(game_id) {
        (layout::character_root(&mods_path, &new_name), false)
    } else {
        (from.with_file_name(&new_name), shelves::root_of(&mods_path, &new_name)?.is_some())
    };
    let is_taken = is_taken || to.exists();
    ensure!(!is_taken, t!("backend.ipc.characters.namedCharacterAlreadyExists", trimmed = new_name));
    let saved = SavedNames::of(&old_name, game_id);

    item_moves::move_item(game_id, &mods_path, &from, &to)?;
    config::update(|config| {
        edit_order(config, game_id, |order| {
            order.iter_mut().filter(|other| **other == old_name).for_each(|other| other.clone_from(&new_name));
        });
        let sections = [skins::CUSTOM_SECTIONS, game_id];
        let stores = STORES.iter().map(std::slice::from_ref).chain([sections.as_slice()]);
        for path in stores {
            if let Some(value) = saved.take(config, path) {
                map_at(config, path).insert(new_name.clone(), value);
            }
        }
        skins::set_catalog_identity(config, &old_name, "", game_id);
        if let Some(identity) = &identity {
            skins::set_catalog_identity(config, &new_name, identity, game_id);
        }
        Ok(())
    })?;
    let pictures = |name: &str| images::images_dir().join(name);
    let own = [images::character_images_dir(&old_name, game_id)?, images::character_images_dir(&new_name, game_id)?];
    for [from, to] in [own, [pictures(&old_name), pictures(&new_name)]] {
        if from.exists() && !to.exists() {
            fs::rename(&from, &to).with_context(|| from.display().to_string())?;
        }
    }
    clear_conflict_cache(Some(&old_name), game_id);
    clear_conflict_cache(Some(&new_name), game_id);
    info!("renamed character: {old_name} -> {new_name}");
    notify_character_list_changed(ModsChanged {
        previous_character: Some(old_name),
        ..ModsChanged::of(game_id, new_name)
    });
    Ok(())
}

/// Puts an item under another tab or kind. False when it is there already.
pub(super) fn place_character(game_id: &str, name: &str, place: &Place) -> Result<bool> {
    let mods_path = settings::existing_mods_path(game_id)?;
    let folder = directories::resolve_character_path(name, game_id);
    let folder = folder
        .filter(|_| !directories::is_by_part(game_id) && shelves::is_sorted(&mods_path))
        .with_context(|| t!("backend.ipc.characters.characterNotFound"))?;
    let name = folder.file_name().unwrap_or_default();
    let target = shelves::directory_of(&mods_path, &safe_place(place)?)?.join(name);
    if paths::same(&target, &folder) {
        return Ok(false);
    }
    item_moves::move_item(game_id, &mods_path, &folder, &target)?;
    Ok(true)
}

pub fn set_character_place(game_id: &str, name: &str, place: &Place) -> Result<()> {
    place_character(game_id, name, place)?;
    clear_conflict_cache(None, game_id);
    notify_character_list_changed(ModsChanged::of(game_id, name));
    Ok(())
}

/// The enabled Mods of a character, also those in folders under its other names, and the names
/// they get when they are switched off.
fn disable_plan(character_name: &str, game_id: &str) -> Result<Vec<DisableMove>> {
    if game_id == arknights::GAME {
        let folder = directories::resolve_character_path(character_name, game_id);
        let versions = folder.map(|folder| mod_folders(&folder, game_id)).unwrap_or_default();
        return Ok(versions
            .into_iter()
            .filter(|version| version.enabled)
            .map(|version| disabled(version.path))
            .collect());
    }
    let Some(mods_path) = settings::mods_path(game_id) else { return Ok(Vec::new()) };
    let names = catalog::alias_candidates(character_name, game_id, None);
    disable_plan_in(&mods_path, &names)
}

fn disabled(from: PathBuf) -> DisableMove {
    let name = from.file_name().unwrap_or_default().to_string_lossy();
    DisableMove { to: from.with_file_name(format!("{DISABLED_PREFIX}{name}")), from }
}

fn disable_plan_in(mods_path: &Path, names: &[String]) -> Result<Vec<DisableMove>> {
    let names: HashSet<String> = names.iter().map(|name| catalog::normalize_name(name)).collect();
    let linked = |root: &str| Error::msg(t!("backend.hiddenCharacters.linkedDirectory", root = root));
    let containers = LEGACY_CONTAINERS.iter().map(|name| mods_path.join(name));
    let mut plan = Vec::new();
    for root in std::iter::once(mods_path.to_path_buf()).chain(containers) {
        let Ok(data) = fs::symlink_metadata(&root) else { continue };
        ensure!(!data.is_symlink(), linked(&root.display().to_string()));
        for item in shelves::items(&root).with_context(|| root.display().to_string())? {
            if !names.contains(&catalog::normalize_name(&item.name)) {
                continue;
            }
            for entry in read_folder(&item.root).with_context(|| item.root.display().to_string())? {
                match entry.kind {
                    _ if without_disabled_prefix(&entry.name) != entry.name => {}
                    EntryKind::Link => bail!(t!("backend.ipc.characters.linkedMod", name = entry.name)),
                    EntryKind::Folder => plan.push(disabled(entry.path)),
                    EntryKind::File => {}
                }
            }
        }
    }
    Ok(plan)
}

/// Hides a character and switches its Mods off, or shows it again. Returns how many Mods were
/// switched off.
pub fn set_character_hidden(game_id: &str, character_name: &str, hide: bool) -> Result<usize> {
    let name = assert_safe_path_segment(character_name, &t!("backend.validation.characterName"))?;
    let name = catalog::display_name(&name, game_id);
    let plan = if hide { disable_plan(&name, game_id)? } else { Vec::new() };
    let keeps_variables = !plan.is_empty() && is_persist_bridge_enabled(game_id);
    if keeps_variables {
        prepare(game_id, PrepareOptions { publish: false, ..Default::default() })?;
    }
    hidden::apply_disable_plan(&plan, || hidden::set_hidden(&name, game_id, hide), move_directory_with_fallback)?;
    if keeps_variables {
        prepare(game_id, PrepareOptions::default())?;
    }
    clear_conflict_cache(Some(&name), game_id);
    notify_character_list_changed(ModsChanged {
        resources_unchanged: plan.is_empty(),
        ..ModsChanged::of(game_id, name)
    });
    if hide && game_id == settings::active_game_id() {
        overlay::window::hide_side();
    }
    Ok(plan.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_switches_off_the_mods_under_every_name_of_the_character() {
        let root = tempfile::tempdir().unwrap();
        for path in ["安可/A", "安可/DISABLED_B", "characters/Encore/C", "椿/D"] {
            fs::create_dir_all(root.path().join(path)).unwrap();
        }
        fs::write(root.path().join("安可/_cover.png"), "").unwrap();
        let plan = disable_plan_in(root.path(), &["安可".into(), "encore".into()]).unwrap();
        let moves: Vec<_> = plan.iter().map(|step| step.to.strip_prefix(root.path()).unwrap().to_owned()).collect();
        assert_eq!(
            moves,
            [Path::new("安可").join("DISABLED_A"), Path::new("characters").join("Encore").join("DISABLED_C")]
        );
    }

    #[test]
    fn the_order_of_endfield_is_kept_in_both_places() {
        let mut config = Config::default();
        edit_order(&mut config, ENDFIELD, |_| panic!("there is no order"));
        config.set("characterOrder", ["安塔尔", "汤汤"]);
        edit_order(&mut config, ENDFIELD, |order| order[0] = "新名".into());
        assert_eq!(config.value("characterOrder"), &json!(["新名", "汤汤"]));
        assert_eq!(value_at(&config, &["characterOrdersByGame", ENDFIELD]), &json!(["新名", "汤汤"]));
        config.set("characterOrdersByGame", json!({ "zzz": ["安比"] }));
        edit_order(&mut config, "zzz", |order| order.retain(|name| name != "安比"));
        assert_eq!(value_at(&config, &["characterOrdersByGame", "zzz"]), &json!([]));
    }

    #[test]
    fn a_value_saved_under_an_alias_is_taken_with_the_character() {
        let saved = SavedNames { names: vec!["安可".into(), "Encore".into()], canonical: "安可".into() };
        let mut config = Config::default();
        config.set("pinnedMods", json!({ "encore": ["a"], "椿": ["b"] }));
        assert_eq!(saved.take(&mut config, &["pinnedMods"]), Some(json!(["a"])));
        assert_eq!(config.value("pinnedMods"), &json!({ "椿": ["b"] }));
        assert_eq!(saved.take(&mut config, &["modOrders"]), None);
        assert!(!config.has("modOrders"));
    }
}
