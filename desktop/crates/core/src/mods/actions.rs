//! What the menu of a Mod does: pin, picture, name, character, recycle bin.

use super::{
    appearance::{self, AppearanceTarget, InstalledMod},
    clipboard_preview,
    conflicts::clear_conflict_cache,
    library::{self, loader_route, mod_not_found, safe_character_name, safe_mod_name},
    metadata,
    preview_gallery::{self, CUSTOM},
    store,
    turns::Turns,
};
use crate::{
    characters::{directories, hidden, images::ImageSource, skins},
    desktop::notifications::{ModsChanged, notify_character_list_changed, notify_mods_changed},
    developer::marked_move::move_directory_with_integrity_check,
    games::{
        arknights::{bundle_selection, layout, service as arknights},
        definitions::{ARKNIGHTS, DISABLED_PREFIX},
        settings,
    },
    persist::{
        service::{self as persist, PrepareOptions},
        tracking::is_persist_bridge_enabled,
    },
    prelude::*,
    system::files,
};

/// The picture a Mod shows now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownPreview {
    pub image: ImageSource,
    pub image_id: String,
}

/// A Mod that went to another character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedMod {
    pub source_character_name: String,
    pub target_character_name: String,
    pub mod_name: String,
    pub section_id: String,
    pub path: PathBuf,
}

/// Pins a Mod to the top of its character's list, or changes it when `pinned` is not given.
/// Returns whether it is pinned now.
pub fn pin_mod(character_name: &str, mod_name: &str, pinned: Option<bool>) -> Result<bool> {
    let game_id = settings::active_game_id();
    let mut names = metadata::pinned_mods(character_name, &game_id);
    let pinned = pinned.unwrap_or_else(|| !names.iter().any(|name| name == mod_name));
    names.retain(|name| name != mod_name);
    if pinned {
        names.insert(0, mod_name.to_owned());
    }
    metadata::set_pinned_mods(character_name, &names, &game_id)?;
    notify_mods_changed(ModsChanged {
        mod_name: Some(mod_name.to_owned()),
        resources_unchanged: true,
        ..ModsChanged::of(game_id, character_name)
    });
    Ok(pinned)
}

/// A Mod that gets another picture.
struct Target {
    game_id: String,
    character_name: String,
    mod_name: String,
    path: PathBuf,
}

impl Target {
    fn find(character_name: &str, mod_name: &str, game_id: Option<&str>) -> Result<Self> {
        let game_id = game_id.map_or_else(settings::active_game_id, str::to_owned);
        let path = library::resolve_preview_mod(character_name, mod_name, &game_id)?.path;
        Ok(Self { game_id, character_name: character_name.to_owned(), mod_name: mod_name.to_owned(), path })
    }

    fn show(&self, image: ImageSource, image_id: &str, gallery_changed: bool) -> ShownPreview {
        library::notify_preview_changed(
            &self.character_name,
            &self.mod_name,
            &self.game_id,
            &image,
            image_id,
            gallery_changed,
        );
        ShownPreview { image, image_id: image_id.to_owned() }
    }

    fn save(&self, bytes: &[u8], extension: &str) -> Result<ShownPreview> {
        let image = preview_gallery::set_custom_image(&self.path, bytes, extension, None)?;
        Ok(self.show(image, CUSTOM, true))
    }
}

pub fn select_mod_preview(
    character_name: &str,
    mod_name: &str,
    image_id: &str,
    game_id: Option<&str>,
) -> Result<ShownPreview> {
    let target = Target::find(character_name, mod_name, game_id)?;
    let image = preview_gallery::select_image(&target.path, image_id)?;
    Ok(target.show(image, image_id, false))
}

pub fn set_mod_preview(character_name: &str, mod_name: &str, image: &Path) -> Result<ShownPreview> {
    let target = Target::find(character_name, mod_name, None)?;
    let bytes = std::fs::read(image).with_context(|| image.display().to_string())?;
    target.save(&bytes, &image.extension().unwrap_or_default().to_string_lossy())
}

/// Pictures are encoded one at a time, in the order they came, so that a slow one cannot finish
/// after a later one and replace it.
static PASTES: Turns = Turns::new();

/// Uses a dropped picture that is not a file.
pub fn set_mod_preview_from_data(character_name: &str, mod_name: &str, bytes: Vec<u8>) -> Result<ShownPreview> {
    let turn = PASTES.queue();
    let target = Target::find(character_name, mod_name, None)?;
    turn.wait();
    let encoded = clipboard_preview::encode(&bytes)?;
    target.save(&encoded.bytes, encoded.extension)
}

/// `None` when the clipboard holds no picture.
pub fn set_mod_preview_from_clipboard(character_name: &str, mod_name: &str) -> Result<Option<ShownPreview>> {
    let turn = PASTES.queue();
    let target = Target::find(character_name, mod_name, None)?;
    // Read before waiting: the clipboard may hold something else by then.
    let Some(bytes) = clipboard_preview::from_clipboard()? else { return Ok(None) };
    turn.wait();
    let encoded = clipboard_preview::encode(&bytes)?;
    target.save(&encoded.bytes, encoded.extension).map(Some)
}

/// Changes the title of a Mod. Its folder keeps its name, which presets and saved variables use,
/// except for Arknights versions. Returns the name to address the Mod with from now on.
pub fn rename_mod(character_name: &str, old_name: &str, new_name: &str) -> Result<String> {
    let game_id = settings::active_game_id();
    if game_id == ARKNIGHTS {
        let name = new_name.trim();
        ensure!(!name.is_empty() && new_name.encode_utf16().count() <= 160, t!("arknights.errors.invalidPath"));
        let renamed = arknights::rename_version(&layout::ModName::new(character_name, old_name), name)?;
        return Ok(renamed.mod_name);
    }
    let character_name = safe_character_name(character_name)?;
    let old_name = skins::assert_safe_path_segment(old_name, &t!("backend.validation.oldModName"))?;
    let new_name = skins::assert_safe_path_segment(new_name, &t!("backend.validation.newModName"))?;
    let found = library::resolve_preview_mod(&character_name, &old_name, &game_id)?;
    metadata::update_metadata(&found.path, json!({ "displayName": new_name }))?;
    notify_mods_changed(ModsChanged {
        mod_name: Some(old_name.clone()),
        resources_unchanged: true,
        ..ModsChanged::of(game_id, character_name)
    });
    Ok(old_name)
}

/// `target` is the outfit to sort it under; the Mod's name decides without one.
pub fn move_mod_to_character(
    source_character_name: &str,
    mod_name: &str,
    target_character_name: &str,
    target: Option<&AppearanceTarget>,
) -> Result<MovedMod> {
    let game_id = settings::active_game_id();
    let from = appearance::resolve_character(source_character_name, &game_id)?;
    let to = appearance::resolve_character(target_character_name, &game_id)?;
    // What an Arknights version is of decides where it is kept.
    ensure!(game_id != ARKNIGHTS, t!("arknights.errors.filedByContent"));
    hidden::assert_character_visible(&to.display_name, &game_id)?;
    let mod_name = safe_mod_name(mod_name)?;
    ensure!(from.display_name != to.display_name, t!("backend.ipc.mods.sameTargetCategory"));
    let source = appearance::resolve_existing_mod_directory(&from.display_name, &mod_name, &game_id)?
        .ok_or_else(|| Error::msg(t!("backend.ipc.mods.sourceModMissing")))?;
    ensure!(
        appearance::resolve_existing_mod_directory(&to.display_name, &mod_name, &game_id)?.is_none(),
        t!("backend.ipc.mods.targetModExists", cleanModName = mod_name)
    );
    let path = to.root.join(&source.folder_name);
    ensure!(paths::is_inside(&path, &to.root), t!("backend.ipc.mods.invalidModTargetPath"));
    move_directory_with_integrity_check(&source.mod_path, &path)?;
    let requested = target.filter(|target| !target.is_empty());
    let sorted = store::transaction(|| {
        store::move_owner(&source.mod_path, &path)?;
        appearance::assign_installed_mod(&InstalledMod {
            game_id: &game_id,
            character_name: &to.display_name,
            mod_name: &mod_name,
            mod_dir: &path,
            requested,
            source: if requested.is_some() { "explicit-move" } else { "move-reclassify" },
            ignore_stored: true,
        })
    });
    let section_id = match sorted {
        Ok(assigned) => assigned.section_id,
        Err(error) => {
            warn!("sorting {}/{mod_name} after a move: {error:#}", to.display_name);
            if let Err(rollback) = move_directory_with_integrity_check(&path, &source.mod_path) {
                let message = t!("backend.ipc.mods.appearanceMoveRollbackFailed", reason = error);
                return Err(rollback.context(message));
            }
            bail!(t!("backend.ipc.mods.appearanceMoveRolledBack", reason = error));
        }
    };
    metadata::unpin(&from.display_name, &mod_name, &game_id)?;
    clear_conflict_cache(Some(&from.display_name), &game_id);
    clear_conflict_cache(Some(&to.display_name), &game_id);
    notify_character_list_changed(ModsChanged {
        mod_name: Some(mod_name.clone()),
        ..ModsChanged::of(game_id, &to.display_name)
    });
    Ok(MovedMod {
        source_character_name: from.display_name,
        target_character_name: to.display_name,
        mod_name,
        section_id,
        path,
    })
}

/// Moves a Mod to the recycle bin. `part_key` guards an Arknights version that holds other
/// parts as well.
pub fn delete_mod(character_name: &str, mod_name: &str, part_key: Option<&str>) -> Result<()> {
    let game_id = settings::active_game_id();
    let is_arknights = game_id == ARKNIGHTS;
    let shared = || Error::msg(t!("arknights.version.shared"));
    ensure!(part_key.is_none() || is_arknights, shared());
    let (character_name, mod_name) = (safe_character_name(character_name)?, safe_mod_name(mod_name)?);
    let deleted = ModsChanged { mod_name: Some(mod_name.clone()), ..ModsChanged::of(&game_id, &character_name) };
    if let Some(route) = loader_route(&game_id, &character_name, &mod_name) {
        route.service.remove_character_mod(&route.item)?;
        metadata::unpin(&character_name, &mod_name, &game_id)?;
        notify_character_list_changed(deleted);
        return Ok(());
    }
    let character_dir = directories::resolve_character_path(&character_name, &game_id)
        .ok_or_else(|| Error::msg(t!("backend.imports.local.characterFolderNotFound")))?;
    let find = || {
        let folders = [mod_name.clone(), format!("{DISABLED_PREFIX}{mod_name}")];
        let paths = folders.iter().map(|name| directories::mod_folder_path(&character_dir, name, &game_id));
        paths.into_iter().find(|folder| folder.exists()).ok_or_else(mod_not_found)
    };
    let mut path = find()?;
    // An Arknights Mod leaves the loader's files and the running game first, as one operation with
    // every other switch. It stays when that cannot be done, so nothing in the game is left over
    // from a Mod that no longer exists.
    if is_arknights {
        let check = |path: &Path| match part_key {
            Some(key) if !bundle_selection::can_remove_part(path, key)? => Err(shared()),
            _ => Ok(()),
        };
        check(&path)?;
        arknights::toggle_mod(&arknights::ToggleRequest {
            character_name: character_name.clone(),
            mod_name: mod_name.clone(),
            enable: false,
            auto_reload: true,
        })?;
        path = find()?;
        check(&path)?;
    }
    if is_persist_bridge_enabled(&game_id) {
        persist::prepare(&game_id, PrepareOptions { publish: false, ..Default::default() })?;
    }
    files::move_path_to_recycle_bin(&path, "delete mod")?;
    if is_arknights
        && let (Some(library), Some(folder)) = (settings::mods_path(&game_id), path.parent())
    {
        layout::prune(&library, folder);
    }
    metadata::unpin(&character_name, &mod_name, &game_id)?;
    clear_conflict_cache(Some(&character_name), &game_id);
    notify_character_list_changed(deleted);
    info!("Deleted mod to Recycle Bin: {}", path.display());
    Ok(())
}
