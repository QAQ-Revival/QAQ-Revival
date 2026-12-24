//! Saved sets of enabled Mods.

use std::collections::BTreeMap;

use crate::{mods::loaders::PresetLoader, prelude::*};

/// The preset that switches every Mod off. It is not saved.
pub const NO_MOD_PRESET_ID: &str = "__builtin_no_mod__";
pub const NO_MOD_PRESET_NAME: &str = "无mod";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PresetMod {
    pub character_name: String,
    pub mod_name: String,
    pub enabled: bool,
    /// Fields of older versions, kept as they are.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub description: String,
    /// The primary loader whose Mods these are, in games with several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_loader: Option<String>,
    pub mods: Vec<PresetMod>,
    /// The Mods of the loaders beside the primary one, by loader id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loaders: Option<BTreeMap<String, PresetLoader>>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_built_in: bool,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// The presets of one game.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PresetScope {
    pub presets: Vec<Preset>,
    pub active_preset_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetResults {
    pub enabled: usize,
    pub disabled: usize,
    /// Mods the preset names that are not installed any more.
    pub missing: usize,
    pub errors: Vec<String>,
    /// Mods whose own state could not be restored now, and the loaders they belong to.
    pub states_skipped: usize,
    pub states_skipped_loaders: Vec<String>,
    /// Label and number of Mods switched off, once a loader beside the primary one had some.
    pub disabled_by_loader: Vec<(String, usize)>,
}

/// Presets were added, changed, removed or used.
pub static PRESETS_CHANGED: Topic<()> = Topic::new();

pub fn load_presets(_game_id: &str) -> PresetScope {
    todo!()
}

pub fn save_presets(_scope: &PresetScope, _game_id: &str) -> Result<()> {
    todo!()
}

/// Reads one game's presets from any version of the file, for settings that are imported.
pub fn normalize_preset_scope(_data: &Value, _game_id: &str) -> PresetScope {
    todo!()
}

pub fn with_builtin_presets(_presets: Vec<Preset>) -> Vec<Preset> {
    todo!()
}

/// The in-game window knows presets by name.
pub fn find_preset_by_name(_scope: &PresetScope, _name: &str) -> Option<Preset> {
    todo!()
}

/// Switches the Mods of a game to those of a preset.
pub fn apply_preset(_preset: &Preset, _game_id: &str) -> Result<PresetResults> {
    todo!()
}

pub fn notify_preset_applied(_game_id: &str) {
    todo!()
}
