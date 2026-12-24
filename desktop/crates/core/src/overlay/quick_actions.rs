//! Pausing every Mod of the game, and putting one character back in its original look. Both are
//! temporary and change no preset.

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// How pausing all Mods works for the current game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PauseMode {
    /// EFMR hides them and reports the state.
    Channel,
    /// EFMR's key is pressed; the state is not known.
    Key,
    /// The Mods are switched off and on again.
    #[default]
    Files,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickStatus {
    pub game_id: String,
    pub all_mode: PauseMode,
    pub key: Option<String>,
    pub paused: bool,
    pub paused_count: usize,
    /// Characters in their original look.
    pub characters: Vec<String>,
    /// Mods an earlier pause switched off that could not be switched on again.
    pub interrupted: usize,
    /// Mods of this game can offer controls, see [`mod_controls`](super::mod_controls).
    pub controls: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickOutcome {
    /// EFMR hides or shows its Mods now.
    Channel { paused: bool },
    /// The key was pressed.
    Key { key: String },
    Paused { count: usize, failed: usize },
    /// `missing` Mods were removed or renamed since.
    Restored { count: usize, missing: usize },
}

pub fn status() -> Result<QuickStatus> {
    todo!()
}

pub fn toggle_all() -> Result<QuickOutcome> {
    todo!()
}

pub fn toggle_character(_character_name: &str) -> Result<QuickOutcome> {
    todo!()
}

/// Switches on what a pause left off when the manager quit. The game is not reloaded.
pub fn restore_pending() {
    todo!()
}
