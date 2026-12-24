//! Presses keys for the game.

use anyhow::Result;

use crate::overlay::hotkey_expression::HotkeyPayload;

/// `--helper keys …`.
pub fn run(_arguments: &[String]) -> i32 {
    todo!()
}

/// Presses F10, which reloads Mods in every 3DMigoto loader.
pub fn press_reload() -> Result<()> {
    todo!()
}

/// Holds the keys down together and lets them go in reverse order.
pub fn press(_payload: &HotkeyPayload) -> Result<()> {
    todo!()
}
