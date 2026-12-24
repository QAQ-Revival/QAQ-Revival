//! The keys Mods bind in their scripts.

use crate::{overlay::hotkey_expression::HotkeyPayload, prelude::*};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyAlternative {
    pub original: String,
    pub display_keys: Vec<String>,
    pub label: String,
    pub can_apply: bool,
    pub is_preferred: bool,
}

/// One `[Key...]` section, or several that bind the same keys.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotkey {
    /// The section's name without `Key`.
    pub section: String,
    pub keys: Vec<String>,
    pub raw_keys: Vec<String>,
    pub description: String,
    /// Opens the Mod's own menu.
    pub is_menu: bool,
    /// The manager can press it.
    pub can_apply: bool,
    pub apply_payload: Option<HotkeyPayload>,
    pub alternatives: Vec<HotkeyAlternative>,
    /// How many sections bind these keys.
    pub duplicate_count: usize,
    pub sections: Vec<String>,
    pub descriptions: Vec<String>,
}

/// The keys of the scripts in one folder of a Mod.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HotkeyGroup {
    pub name: String,
    pub relative_path: String,
    pub hotkeys: Vec<Hotkey>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeysChanged {
    pub game_id: String,
    /// `None` for all of the game.
    pub character_name: Option<String>,
    pub mod_name: Option<String>,
}

/// Keys were read again; pages showing them take the new ones.
pub static HOTKEYS_CHANGED: Topic<HotkeysChanged> = Topic::new();

pub fn invalidate_hotkeys_for_game(game_id: &str) {
    HOTKEYS_CHANGED.emit(HotkeysChanged { game_id: game_id.to_owned(), character_name: None, mod_name: None });
}

pub fn notify_hotkeys_changed(game_id: &str, character_name: &str, mod_name: &str) {
    HOTKEYS_CHANGED.emit(HotkeysChanged {
        game_id: game_id.to_owned(),
        character_name: Some(character_name.to_owned()),
        mod_name: Some(mod_name.to_owned()),
    });
}

/// The `[Key...]` sections of a script.
pub fn parse_hotkeys(_script: &str) -> Vec<Hotkey> {
    todo!()
}

/// Merges sections that bind the same keys, whatever order or names they write them in.
pub fn dedupe_hotkeys(_hotkeys: Vec<Hotkey>) -> Vec<Hotkey> {
    todo!()
}
