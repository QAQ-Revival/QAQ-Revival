//! Presets, the remembered values of Mod variables, and backups of scripts.

use crate::{
    characters::directories,
    games::settings,
    mods::{
        backups,
        library::{mod_not_found, safe_character_name, safe_mod_name},
    },
    persist::service::manager,
    prelude::*,
    presets::service,
};

pub use crate::{
    mods::backups::{ExportedArchive, IniBackup},
    persist::manager::{
        ListOptions, ModStates, PersistGame, RemovedStates, SavedState, StateChange, StateKind, StateList, Variable,
    },
    presets::service::{
        NO_MOD_PRESET_ID, PRESETS_CHANGED, Preset, PresetBinding, PresetList, PresetMod, PresetPrimary, PresetRequest,
        PresetResults, PresetUpdate, preset_current, preset_reorder,
    },
};

pub fn preset_list() -> Result<PresetList> {
    operation_log::run("preset:list", (), service::preset_list)
}

/// Saves the Mods that are enabled now, or `mods` when given.
pub fn preset_create(name: &str, description: &str, mods: Option<Vec<PresetMod>>) -> Result<Preset> {
    operation_log::observe_as("preset:create", json!({ "name": name }), |preset| json!({ "id": preset.id, "name": preset.name }), || {
        service::preset_create(name, description, mods)
    })
}

pub fn preset_delete(preset_id: &str) -> Result<()> {
    operation_log::run("preset:delete", preset_id, || service::preset_delete(preset_id))
}

pub fn preset_update(preset_id: &str, change: PresetUpdate) -> Result<Preset> {
    operation_log::observe_as("preset:update", json!({ "id": preset_id, "name": change.name }), |preset| json!({ "id": preset.id, "name": preset.name }), || {
        service::preset_update(preset_id, change)
    })
}

pub fn preset_activate(request: &PresetRequest) -> Result<PresetResults> {
    operation_log::run("preset:activate", json!({ "id": request.preset_id }), || service::preset_activate(request))
}

pub fn preset_deactivate() -> Result<()> {
    operation_log::run("preset:deactivate", (), service::preset_deactivate)
}

/// Replaces the Mods of a preset with those enabled now.
pub fn preset_snapshot(request: &PresetRequest) -> Result<Preset> {
    operation_log::observe_as("preset:snapshot", json!({ "id": request.preset_id }), |preset| json!({ "id": preset.id, "name": preset.name }), || {
        service::preset_snapshot(request)
    })
}

/// The backups of a Mod of the current game, the newest first.
pub fn list_mod_ini_backups(character_name: &str, mod_name: &str) -> Result<Vec<IniBackup>> {
    operation_log::run("ini-backup:list-mod", json!({ "characterName": character_name, "modName": mod_name }), || {
        backups::list_ini_backups(character_name, mod_name)
    })
}

pub fn restore_mod_ini_backup(character_name: &str, mod_name: &str, stamp: &str) -> Result<ExportedArchive> {
    operation_log::run("ini-backup:restore-mod", json!({ "characterName": character_name, "modName": mod_name }), || {
        backups::restore_ini_backup(character_name, mod_name, stamp)
    })
}

/// Reads the scripts of every Mod of a character again. Returns how many saved states it has.
pub fn reset_character_ini(character_name: &str) -> Result<usize> {
    operation_log::run("persist-bridge-reset-character", character_name, || {
        let game_id = settings::active_game_id();
        let folder = directories::resolve_character_path(&safe_character_name(character_name)?, &game_id);
        manager().reread(&game_id, folder.ok_or_else(mod_not_found)?, character_name, None)
    })
}

pub fn reset_mod_ini(character_name: &str, mod_name: &str) -> Result<usize> {
    operation_log::run("persist-bridge-reset-mod", json!({ "characterName": character_name, "modName": mod_name }), || {
        let game_id = settings::active_game_id();
        let mod_name = safe_mod_name(mod_name)?;
        let found = directories::resolve_existing_mod(&safe_character_name(character_name)?, &mod_name, &game_id)?;
        manager().reread(&game_id, found.ok_or_else(mod_not_found)?.mod_path, character_name, Some(&mod_name))
    })
}

/// Removes everything remembered for a game. It can be restored.
pub fn clear_persist_cache(game_id: &str) -> Result<StateChange> {
    operation_log::run("persist-bridge-clear-cache", game_id, || manager().remove(game_id, None))
}

pub fn persist_bridge_games() -> Result<Vec<PersistGame>> {
    operation_log::run("persist-bridge-games", (), || manager().list_games())
}

pub fn persist_bridge_list(game_id: &str, options: &ListOptions) -> Result<StateList> {
    operation_log::run("persist-bridge-list", game_id, || manager().list(game_id, options))
}

pub fn persist_bridge_mod(game_id: &str, character_name: &str, mod_name: &str, refresh: bool) -> Result<ModStates> {
    operation_log::run("persist-bridge-mod", json!({ "characterName": character_name, "modName": mod_name , "gameId": game_id }), || {
        manager().list_mod(game_id, &safe_character_name(character_name)?, &safe_mod_name(mod_name)?, refresh)
    })
}

/// The game has to be restarted to notice.
pub fn persist_bridge_set_enabled(game_id: &str, enabled: bool) -> Result<()> {
    operation_log::run("persist-bridge-set-enabled", json!({ "gameId": game_id, "enabled": enabled }), || {
        manager().set_enabled(game_id, enabled)
    })
}

/// Writes the files of older managers to an archive and shows it.
pub fn persist_bridge_export_legacy(game_id: &str) -> Result<ExportedArchive> {
    operation_log::run("persist-bridge-export-legacy", game_id, || manager().export_legacy(game_id))
}

pub fn persist_bridge_restore(game_id: &str, id: i64) -> Result<StateChange> {
    operation_log::run("persist-bridge-restore", json!({ "gameId": game_id, "id": id }), || {
        manager().restore(game_id, id)
    })
}

pub fn persist_bridge_delete(game_id: &str, ids: &[String]) -> Result<StateChange> {
    operation_log::run("persist-bridge-delete", json!({ "gameId": game_id }), || manager().remove(game_id, Some(ids)))
}
