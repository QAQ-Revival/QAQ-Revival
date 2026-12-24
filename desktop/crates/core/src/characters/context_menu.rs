//! The entries of a character's context menu.

use super::shelves::Place;
use crate::{prelude::*, view::categories};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CharacterMenuAction {
    Pin,
    OpenFolder,
    /// Puts the folder there, with `set_character_place`.
    Place(Place),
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
    /// Where the folder is now.
    pub current: Option<Place>,
    /// What the library offers, `LibraryLayout::places`.
    pub places: Vec<Place>,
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
    if let Some(CharacterFiling { current, places }) = options.filing.filter(|filing| !filing.places.is_empty()) {
        let item = |place: Place| {
            let (label, is_current) = (categories::label(&place), current.as_ref() == Some(&place));
            (Action::Place(place), label, is_current)
        };
        entries.push(CharacterMenuEntry::Submenu {
            label: t!("characters.categories.choose"),
            items: places.into_iter().map(item).collect(),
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
