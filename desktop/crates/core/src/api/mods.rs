//! Installed Mods: the list, switching, pictures, names, places.

use crate::{characters::images::ImageSource, prelude::*};

pub use crate::mods::{
    appearance::AppearanceTarget,
    conflicts::{CharacterConflicts, Conflict},
    hotkeys::{HOTKEYS_CHANGED, Hotkey, HotkeyAlternative, HotkeyGroup, HotkeysChanged},
    library::{
        ArchiveInfo, Mod, ModDetails, ModList, confirm_mod_conflicts, list_mods as get_mods, mod_cover,
        mod_details as get_mod_details, toggle_mod,
    },
    loaders::{EffMod, LoaderInfo},
    preview_gallery::{CUSTOM as CUSTOM_PREVIEW, Gallery, PreviewImage},
    selection::{
        BUSY, Confirmed, QueueState, QueuedToggle, ReloadState, TOGGLE_QUEUE_CHANGED, ToggleQueueChanged, ToggleState,
        Toggled,
    },
};

/// One of several switches made with one click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModSwitch {
    pub mod_name: String,
    pub enable: bool,
    /// See [`toggle_mod`].
    pub displace: bool,
}

/// Queues all switches at once, in this order, and waits for them. One result per switch.
pub fn toggle_mods(_character_name: &str, _switches: Vec<ModSwitch>, _overlay: bool) -> Vec<Result<Toggled>> {
    todo!()
}

/// The picture a Mod shows now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownPreview {
    pub image: ImageSource,
    pub image_id: String,
}

/// A Mod that went to another character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedMod {
    pub source_character_name: String,
    pub target_character_name: String,
    pub mod_name: String,
    pub section_id: String,
    pub path: PathBuf,
}

/// Pins a Mod to the top of its character's list, or changes it when `pinned` is not given.
/// Returns whether it is pinned now.
pub fn pin_mod(_character_name: &str, _mod_name: &str, _pinned: Option<bool>) -> Result<bool> {
    todo!()
}

pub fn select_mod_preview(
    _character_name: &str,
    _mod_name: &str,
    _image_id: &str,
    _game_id: Option<&str>,
) -> Result<ShownPreview> {
    todo!()
}

pub fn set_mod_preview(_character_name: &str, _mod_name: &str, _image: &Path) -> Result<ShownPreview> {
    todo!()
}

/// Uses a dropped picture that is not a file.
pub fn set_mod_preview_from_data(_character_name: &str, _mod_name: &str, _bytes: Vec<u8>) -> Result<ShownPreview> {
    todo!()
}

/// `None` when the clipboard holds no picture.
pub fn set_mod_preview_from_clipboard(_character_name: &str, _mod_name: &str) -> Result<Option<ShownPreview>> {
    todo!()
}

/// Changes the title of a Mod. Its folder keeps its name, except for Arknights versions.
/// Returns the name to address the Mod with from now on.
pub fn rename_mod(_character_name: &str, _old_name: &str, _new_name: &str) -> Result<String> {
    todo!()
}

/// `target` is the outfit to sort it under; the Mod's name decides without one.
pub fn move_mod_to_character(
    _source_character_name: &str,
    _mod_name: &str,
    _target_character_name: &str,
    _target: Option<&AppearanceTarget>,
) -> Result<MovedMod> {
    todo!()
}

/// Moves a Mod to the recycle bin. `part_key` guards an Arknights version that holds other
/// parts as well.
pub fn delete_mod(_character_name: &str, _mod_name: &str, _part_key: Option<&str>) -> Result<()> {
    todo!()
}

/// The conflicts of one character of the current game, or of every character that has some.
pub fn detect_mod_conflicts(character_name: Option<&str>) -> Result<Vec<CharacterConflicts>> {
    crate::mods::conflicts::detect_mod_conflicts(character_name)
}
