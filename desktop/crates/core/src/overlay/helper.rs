//! Reloading Mods and pressing their keys in the running game.

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::hotkey_expression::HotkeyPayload;

/// What the game said about a reload it confirmed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReloadReport {
    pub scripts: u64,
    pub failures: u64,
    /// Mods of an EFF running beside EFMR that could not be refreshed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eff_failed: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reload {
    /// The game reads its Mods only when it starts.
    None,
    /// The reload key was pressed; nothing reports back.
    Keys,
    /// EFMR reloaded and answered.
    Channel(ReloadReport),
}

impl Reload {
    pub fn report(&self) -> Option<&ReloadReport> {
        match self {
            Self::Channel(report) => Some(report),
            _ => None,
        }
    }
}

/// Reloads the Mods of a game, the current one without an id. EFMR reloads through its control
/// pipe and answers when the reload has settled, or fails with the reason it kept the old
/// scripts. Other loaders, and an EFMR the pipe cannot reach, get the reload key.
pub fn trigger_reload(game_id: Option<&str>) -> Result<Reload> {
    trigger_reload_after(game_id, &|| {})
}

/// Like [`trigger_reload`]; `before_keys` runs only when a key is about to be pressed.
pub fn trigger_reload_after(_game_id: Option<&str>, _before_keys: &dyn Fn()) -> Result<Reload> {
    todo!()
}

/// Presses a Mod's hotkey, or runs the user's own command for it.
pub fn apply_hotkey(_payload: &HotkeyPayload) -> Result<()> {
    todo!()
}
