//! The in-game window and what is set for it.

use anyhow::Result;
use serde::{Deserialize, Serialize};

pub use crate::overlay::{
    activity::{ActiveMod, Activity, ActivityStatus},
    helper::{Reload, ReloadReport},
    hotkey_expression::HotkeyPayload,
    quick_actions::{PauseMode, QuickOutcome, QuickStatus},
    window::{HotkeyState, ManagerTarget, OPEN_MANAGER_TARGET, SCALE_CHANGED},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlaySettings {
    pub auto_reload_enabled: bool,
    pub preset_auto_reload_enabled: bool,
    pub clickable_hotkeys_enabled: bool,
    pub activity_enabled: bool,
    pub auto_locate_enabled: bool,
    pub overlay_scale: f64,
    pub compatibility_level: u8,
    /// Mod states of the current game are remembered.
    pub persist_bridge_enabled: bool,
}

/// Fields left out stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlaySettingsUpdate {
    pub auto_reload_enabled: Option<bool>,
    pub preset_auto_reload_enabled: Option<bool>,
    pub clickable_hotkeys_enabled: Option<bool>,
    pub activity_enabled: Option<bool>,
    pub auto_locate_enabled: Option<bool>,
    pub persist_bridge_enabled: Option<bool>,
}

pub fn get_overlay_hotkey() -> HotkeyState {
    crate::overlay::window::hotkey()
}

/// Returns the key as it is stored.
pub fn set_overlay_hotkey(hotkey: &str) -> Result<String> {
    crate::overlay::window::set_hotkey(hotkey)
}

/// Opens or closes the in-game window. The manager's own window minimizes itself first.
pub fn toggle_overlay_from_ui() {
    crate::overlay::window::toggle();
}

pub fn get_settings() -> OverlaySettings {
    todo!()
}

pub fn update_settings(_updates: OverlaySettingsUpdate) -> Result<OverlaySettings> {
    todo!()
}

pub fn get_activity() -> Activity {
    crate::overlay::activity::read()
}

/// Marks a Mod for publishing, or takes the mark away.
pub fn set_mod_marked(_character_name: &str, _mod_name: &str, _marked: bool) -> Result<()> {
    todo!()
}

/// Reloads the Mods of the running game.
pub fn trigger_reload() -> Result<Reload> {
    crate::overlay::helper::trigger_reload(None)
}

/// Presses a Mod's hotkey in the game.
pub fn apply_hotkey(_hotkey: &HotkeyPayload) -> Result<()> {
    todo!()
}

/// Shows a Mod in the manager's main window and hides the in-game one.
pub fn open_manager_view(target: ManagerTarget) {
    crate::overlay::window::open_manager(target);
}

pub fn get_quick_status() -> Result<QuickStatus> {
    crate::overlay::quick_actions::status()
}

/// Hides every Mod of the game, or shows them again.
pub fn toggle_quick_pause_all() -> Result<QuickOutcome> {
    crate::overlay::quick_actions::toggle_all()
}

/// Puts a character back in its original look, or gives it its Mods again.
pub fn toggle_quick_character(character_name: &str) -> Result<QuickOutcome> {
    crate::overlay::quick_actions::toggle_character(character_name)
}

pub fn translate_hotkey_names(names: &[String]) -> Result<Vec<String>> {
    crate::overlay::hotkey_translation::translate_names(names)
}

/// Changes the size of the in-game window. Returns the scale that is used.
pub fn resize_overlay(scale: f64) -> Result<f64> {
    crate::overlay::window::set_scale(scale)
}
