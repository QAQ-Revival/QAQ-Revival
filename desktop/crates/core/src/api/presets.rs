//! Presets, the remembered values of Mod variables, and backups of scripts.

use crate::{
    characters::directories,
    games::settings,
    mods::library::{mod_not_found, safe_character_name, safe_mod_name},
    persist::service::manager,
    prelude::*,
};

pub use crate::{
    mods::backups::{
        ExportedArchive, IniBackup, list_ini_backups as list_mod_ini_backups,
        restore_ini_backup as restore_mod_ini_backup,
    },
    persist::manager::{
        ListOptions, ModStates, PersistGame, RemovedStates, SavedState, StateChange, StateKind, StateList, Variable,
    },
    presets::service::{
        NO_MOD_PRESET_ID, PRESETS_CHANGED, Preset, PresetBinding, PresetList, PresetMod, PresetPrimary, PresetRequest,
        PresetResults, PresetUpdate, preset_activate, preset_create, preset_current, preset_deactivate, preset_delete,
        preset_list, preset_reorder, preset_snapshot, preset_update,
    },
};

/// Reads the scripts of every Mod of a character again. Returns how many saved states it has.
pub fn reset_character_ini(character_name: &str) -> Result<usize> {
    let game_id = settings::active_game_id();
    let folder = directories::resolve_character_path(&safe_character_name(character_name)?, &game_id);
    manager().reread(&game_id, folder.ok_or_else(mod_not_found)?, character_name, None)
}

pub fn reset_mod_ini(character_name: &str, mod_name: &str) -> Result<usize> {
    let game_id = settings::active_game_id();
    let mod_name = safe_mod_name(mod_name)?;
    let found = directories::resolve_existing_mod(&safe_character_name(character_name)?, &mod_name, &game_id)?;
    manager().reread(&game_id, found.ok_or_else(mod_not_found)?.mod_path, character_name, Some(&mod_name))
}

/// Removes everything remembered for a game. It can be restored.
pub fn clear_persist_cache(game_id: &str) -> Result<StateChange> {
    manager().remove(game_id, None)
}

pub fn persist_bridge_games() -> Result<Vec<PersistGame>> {
    manager().list_games()
}

pub fn persist_bridge_list(game_id: &str, options: &ListOptions) -> Result<StateList> {
    manager().list(game_id, options)
}

pub fn persist_bridge_mod(game_id: &str, character_name: &str, mod_name: &str, refresh: bool) -> Result<ModStates> {
    manager().list_mod(game_id, &safe_character_name(character_name)?, &safe_mod_name(mod_name)?, refresh)
}

/// The game has to be restarted to notice.
pub fn persist_bridge_set_enabled(game_id: &str, enabled: bool) -> Result<()> {
    manager().set_enabled(game_id, enabled)
}

/// Writes the files of older managers to an archive and shows it.
pub fn persist_bridge_export_legacy(game_id: &str) -> Result<ExportedArchive> {
    manager().export_legacy(game_id)
}

pub fn persist_bridge_restore(game_id: &str, id: i64) -> Result<StateChange> {
    manager().restore(game_id, id)
}

pub fn persist_bridge_delete(game_id: &str, ids: &[String]) -> Result<StateChange> {
    manager().remove(game_id, Some(ids))
}
