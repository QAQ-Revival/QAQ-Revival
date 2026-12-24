//! Presets, the remembered values of Mod variables, and backups of scripts.

use crate::prelude::*;

pub use crate::{
    mods::backups::{
        ExportedArchive, IniBackup, list_ini_backups as list_mod_ini_backups,
        restore_ini_backup as restore_mod_ini_backup,
    },
    persist::manager::{
        ListOptions, ModStates, PersistGame, RemovedStates, SavedState, StateChange, StateKind, StateList, Variable,
    },
    presets::service::{NO_MOD_PRESET_ID, PRESETS_CHANGED, Preset, PresetMod, PresetResults},
};

/// The primary loader new presets belong to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetPrimary {
    pub id: String,
    pub label: String,
    pub game_id: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetList {
    /// Only for games with several primary loaders.
    pub primary: Option<PresetPrimary>,
    /// The built-in preset first.
    pub presets: Vec<Preset>,
    pub active_preset_id: Option<String>,
}

/// Uses or overwrites a preset. `bind_primary_loader` assigns a preset from before loaders were
/// recorded, after the user agreed to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetRequest {
    pub preset_id: String,
    pub bind: Option<PresetBinding>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetBinding {
    pub game_id: String,
    pub primary_loader: String,
}

/// Changes to a preset. A missing field stays as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetUpdate {
    pub name: Option<String>,
    pub description: Option<String>,
    pub mods: Option<Vec<PresetMod>>,
}

pub fn preset_list() -> Result<PresetList> {
    todo!()
}

/// Saves the Mods that are enabled now, or `mods` when given.
pub fn preset_create(_name: &str, _description: &str, _mods: Option<Vec<PresetMod>>) -> Result<Preset> {
    todo!()
}

pub fn preset_delete(_preset_id: &str) -> Result<()> {
    todo!()
}

pub fn preset_update(_preset_id: &str, _update: PresetUpdate) -> Result<Preset> {
    todo!()
}

pub fn preset_activate(_request: &PresetRequest) -> Result<PresetResults> {
    todo!()
}

pub fn preset_deactivate() -> Result<()> {
    todo!()
}

/// Replaces the Mods of a preset with those enabled now.
pub fn preset_snapshot(_request: &PresetRequest) -> Result<Preset> {
    todo!()
}

/// Puts the saved presets of the current game into this order. Presets it does not name follow.
pub fn preset_reorder(_preset_ids: &[String]) -> Result<()> {
    todo!()
}

/// What [`preset_create`] would save now, without a name and not saved.
pub fn preset_current() -> Result<Preset> {
    todo!()
}

/// Reads the scripts of every Mod of a character again. Returns how many saved states it has.
pub fn reset_character_ini(_character_name: &str) -> Result<usize> {
    todo!()
}

pub fn reset_mod_ini(_character_name: &str, _mod_name: &str) -> Result<usize> {
    todo!()
}

/// Removes everything remembered for a game. It can be restored.
pub fn clear_persist_cache(_game_id: &str) -> Result<StateChange> {
    todo!()
}

pub fn persist_bridge_games() -> Result<Vec<PersistGame>> {
    todo!()
}

pub fn persist_bridge_list(_game_id: &str, _options: &ListOptions) -> Result<StateList> {
    todo!()
}

pub fn persist_bridge_mod(_game_id: &str, _character_name: &str, _mod_name: &str, _refresh: bool) -> Result<ModStates> {
    todo!()
}

/// The game has to be restarted to notice.
pub fn persist_bridge_set_enabled(_game_id: &str, _enabled: bool) -> Result<()> {
    todo!()
}

/// Writes the files of older managers to an archive and shows it.
pub fn persist_bridge_export_legacy(_game_id: &str) -> Result<ExportedArchive> {
    todo!()
}

pub fn persist_bridge_restore(_game_id: &str, _id: i64) -> Result<StateChange> {
    todo!()
}

pub fn persist_bridge_delete(_game_id: &str, _ids: &[String]) -> Result<StateChange> {
    todo!()
}
