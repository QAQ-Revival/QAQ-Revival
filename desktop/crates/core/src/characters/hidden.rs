//! Characters the user hid from a game's list.

use crate::prelude::*;

/// The hidden characters of a game in the order they were hidden.
pub fn hidden_characters(game_id: &str) -> Vec<String> {
    let _ = game_id;
    todo!()
}

pub fn is_character_hidden(name: &str, game_id: &str) -> bool {
    let _ = (name, game_id);
    todo!()
}

/// Fails for a hidden character: its Mods stay off and nothing is installed for it.
pub fn assert_character_visible(name: &str, game_id: &str) -> Result<()> {
    let _ = (name, game_id);
    todo!()
}
