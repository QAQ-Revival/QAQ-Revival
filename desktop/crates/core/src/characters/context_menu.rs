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
    Item {
        action: CharacterMenuAction,
        label: String,
        enabled: bool,
    },
    /// One of the items is checked.
    Submenu {
        label: String,
        items: Vec<(CharacterMenuAction, String, bool)>,
    },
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
    use CharacterMenuAction as Action;
    use CharacterMenuEntry::Separator;
    let item = |action, key: &str, enabled| CharacterMenuEntry::Item {
        action,
        label: t!(format!("backend.characterContextMenu.{key}")),
        enabled,
    };
    let mut entries = vec![
        item(Action::Pin, if options.pinned { "unpin" } else { "pin" }, true),
        item(Action::OpenFolder, "openSourceFolder", true),
    ];
    if let Some(current) = options.category {
        entries.push(CharacterMenuEntry::Submenu {
            label: t!("characters.categories.choose"),
            items: CharacterCategory::ALL
                .map(|category| (Action::Category(category), category.label(), category == current))
                .to_vec(),
        });
    }
    if options.can_move {
        entries.push(item(Action::MoveHere, "moveHere", true));
    }
    entries.push(Separator);
    if !options.without_fixer {
        entries.extend([
            item(Action::Fix, "fixer", !options.busy),
            item(Action::ResetModIni, "resetAllModIni", true),
            Separator,
            item(Action::ChangeFixer, "changeFixer", !options.busy),
            Separator,
        ]);
    }
    entries.extend([
        item(Action::Rename, "rename", true),
        item(Action::Hide, "hide", !options.busy),
        item(Action::Delete, "delete", true),
    ]);
    entries
}
