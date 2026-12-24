//! The entries of a character's context menu.

use crate::{prelude::*, view::categories::LibraryPlace};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterMenuAction {
    Pin,
    OpenFolder,
    /// Files the folder there. Nothing leaves it to the folder's name.
    Category(Option<LibraryPlace>),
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

/// The choice of a place for a folder.
#[derive(Clone, Debug, Default)]
pub struct CharacterFiling {
    /// The one the user chose, nothing while the folder's name decides.
    pub chosen: Option<LibraryPlace>,
    /// What the library offers, `LibraryLayout::places`.
    pub places: Vec<LibraryPlace>,
}

#[derive(Clone, Debug, Default)]
pub struct CharacterMenuOptions {
    pub pinned: bool,
    /// Nothing for a library without tabs.
    pub filing: Option<CharacterFiling>,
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
    if let Some(CharacterFiling { chosen, places }) = options.filing {
        let label =
            |place: Option<LibraryPlace>| place.map_or_else(|| t!("characters.categories.auto"), LibraryPlace::label);
        let places = std::iter::once(None).chain(places.into_iter().map(Some));
        entries.push(CharacterMenuEntry::Submenu {
            label: t!("characters.categories.choose"),
            items: places.map(|place| (Action::Category(place), label(place), place == chosen)).collect(),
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
