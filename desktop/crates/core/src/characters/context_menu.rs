//! The entries of a character's context menu.

use crate::prelude::*;

/// The categories a character can be put under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CharacterCategory {
    Auto,
    Characters,
    Npc,
    Weapons,
    World,
    Interface,
    Shared,
    Utilities,
    Other,
}

impl CharacterCategory {
    pub const ALL: [Self; 9] = [
        Self::Auto,
        Self::Characters,
        Self::Npc,
        Self::Weapons,
        Self::World,
        Self::Interface,
        Self::Shared,
        Self::Utilities,
        Self::Other,
    ];

    /// The name preferences and translations use.
    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Characters => "characters",
            Self::Npc => "npc",
            Self::Weapons => "weapons",
            Self::World => "world",
            Self::Interface => "interface",
            Self::Shared => "shared",
            Self::Utilities => "utilities",
            Self::Other => "other",
        }
    }

    pub fn label(self) -> String {
        t!(format!("characters.categories.{}", self.key()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterMenuAction {
    Pin,
    OpenFolder,
    Category(CharacterCategory),
    MoveHere,
    Fix,
    ResetModIni,
    ChangeFixer,
    Rename,
    Hide,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CharacterMenuEntry {
    Separator,
    Item { action: CharacterMenuAction, label: String, enabled: bool },
    /// One of the items is checked.
    Submenu { label: String, items: Vec<(CharacterMenuAction, String, bool)> },
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CharacterMenuOptions {
    pub pinned: bool,
    /// Shows the choice of categories with this one checked.
    pub category: Option<CharacterCategory>,
    /// While arranging, a character can be moved here.
    pub can_move: bool,
    /// The game has no Mod fixer.
    pub without_fixer: bool,
    /// Something is running that keeps Mods from changing.
    pub busy: bool,
}

pub fn character_menu(options: CharacterMenuOptions) -> Vec<CharacterMenuEntry> {
    let _ = options;
    todo!()
}
