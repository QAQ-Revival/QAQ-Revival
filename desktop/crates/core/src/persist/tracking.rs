use crate::prelude::*;

/// Whether the values of Mod variables are remembered for this game.
pub fn is_persist_bridge_enabled(game_id: &str) -> bool {
    config::read(|config| config.value(super::settings::BY_GAME)[game_id]["enabled"] == true)
}
