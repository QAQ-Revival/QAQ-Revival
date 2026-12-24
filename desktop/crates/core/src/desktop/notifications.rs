//! Tells every page and the in-game window that Mods changed.

use crate::{
    characters::images::ImageSource,
    games::arknights::{
        GAME,
        service::{self as arknights, SyncState},
    },
    overlay::activity,
    prelude::*,
};

/// Stands for all characters in [`ModsChanged::character_name`].
pub const ALL_CHARACTERS: &str = "__all__";

/// Something about the Mods of a character, or of all of them, is different now.
pub static MODS_CHANGED: Topic<ModsChanged> = Topic::new();

/// The changes pages treat in their own way. Every other one is [`Self::Other`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChangeReason {
    #[default]
    Other,
    /// A single Mod was switched; only its character needs to be read again.
    Toggle,
    /// Mods were switched one after another from a list that shows them already.
    Selection,
    PresetApplied,
    /// Only the picture of a card is another one; see [`ModsChanged::preview`].
    Preview,
}

#[derive(Clone, Debug, Default)]
pub struct ModsChanged {
    pub game_id: String,
    /// The character to read again, or [`ALL_CHARACTERS`].
    pub character_name: String,
    pub mod_name: Option<String>,
    pub reason: ChangeReason,
    /// The character list itself changed. `changed_character` is the one it is about.
    pub full_refresh: bool,
    pub changed_character: Option<String>,
    /// The former name of a renamed character.
    pub previous_character: Option<String>,
    /// Only labels, pictures or the order are different; what the loaders read is not.
    pub resources_unchanged: bool,
    pub preview: Option<PreviewChange>,
    /// What the deployment that followed came to.
    pub arknights_sync: Option<SyncState>,
}

/// A card shows another picture.
#[derive(Clone, Debug)]
pub struct PreviewChange {
    pub image: Option<ImageSource>,
    pub image_id: Option<String>,
    /// The Mod has other pictures than before, not only another chosen one.
    pub gallery_changed: bool,
}

impl ModsChanged {
    /// The usual change: the Mods of a character have to be read and deployed again. Set other
    /// fields with `..ModsChanged::of(game, character)`.
    pub fn of(game_id: impl Into<String>, character_name: impl Into<String>) -> Self {
        Self { game_id: game_id.into(), character_name: character_name.into(), ..Default::default() }
    }
}

/// Deploys an Arknights library again when its files changed, then tells everyone.
pub fn notify_mods_changed(mut change: ModsChanged) {
    if change.game_id == GAME && !change.resources_unchanged {
        change.arknights_sync = arknights::on_mods_changed(&change.game_id);
    }
    MODS_CHANGED.emit(change);
}

/// The usual change of a character's Mods, or of all with [`ALL_CHARACTERS`].
pub fn notify_all_mods_changed(character_name: &str, game_id: &str) {
    notify_mods_changed(ModsChanged::of(game_id, character_name));
}

/// Characters or the number of their Mods changed: every list is read again. The character of
/// `change` is the one that differs.
pub fn notify_character_list_changed(change: ModsChanged) {
    activity::invalidate();
    notify_mods_changed(ModsChanged {
        changed_character: Some(change.character_name).filter(|name| !name.trim().is_empty()),
        character_name: ALL_CHARACTERS.into(),
        full_refresh: true,
        ..change
    });
}
