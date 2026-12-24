//! The files that let a 3DMigoto loader read keys while the game is not in front, and that bring
//! remembered Mod states and changed loader keys into its configuration.

/// Writes the bridge of the current game. Call it before the loader starts and after an import.
pub fn ensure_bridge_for_active_game() {
    todo!()
}

/// Lets the current game's loader read keys while another window is in front, or not.
pub fn set_background_keypress(_enabled: bool) {
    todo!()
}

/// The settings ask for reloads from the overlay or a preset, which need background keys.
pub fn wants_background_keypress() -> bool {
    todo!()
}
