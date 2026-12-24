//! A character's installed Mods: the list, the details of one, and what can be done to it.

use std::collections::BTreeMap;

use super::{
    conflicts::Conflict,
    hotkeys::HotkeyGroup,
    loaders::{EffMod, LoaderInfo, Route},
    preview_gallery::{Gallery, PreviewOptions},
    selection::{Confirmed, QueueState, ToggleBatch, Toggled},
};
use crate::{
    characters::{images::ImageSource, skins::AppearanceSection},
    games::arknights::appearance::AppearanceScope,
    prelude::*,
};

/// The archive a Mod came from, kept when it needed a password.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArchiveInfo {
    pub file: String,
    pub password: String,
}

/// An installed Mod.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mod {
    /// Names the Mod in every call: its folder without `DISABLED_`, for another loader's Mod
    /// perhaps with that loader's name behind it.
    pub name: String,
    pub display_name: String,
    /// The user or the author gave `display_name`; otherwise it is made from the folder.
    pub custom_display_name: bool,
    /// The folder's name on disk.
    pub original_name: String,
    pub enabled: bool,
    pub path: PathBuf,
    /// `None` also in a list too long to look for them, see [`ModList::covers_deferred`].
    pub preview: Option<ImageSource>,
    /// Milliseconds since 1970.
    pub added_at: i64,
    pub tags: Vec<String>,
    pub notes: String,
    pub hotkey_aliases: BTreeMap<String, String>,
    pub source_url: Option<String>,
    pub archive_info: Option<ArchiveInfo>,
    /// The loader's id and label while the game has several.
    pub loader: Option<String>,
    pub loader_label: Option<String>,
    /// Another loader's Mod: actions on scripts and saved variables do not apply.
    pub companion: bool,
    pub eff: Option<EffMod>,
    /// An Unreal package, which has no scripts.
    pub pak: bool,
    pub appearance_section_id: String,
    /// Arknights: what the version holds, by part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<AppearanceScope>,
    /// Arknights: why the last import could not convert it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub import_issue: Option<String>,
    /// Arknights: the package the version was cut from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_name: Option<String>,
    pub pinned: bool,
    /// The place among the pinned Mods.
    pub pinned_index: Option<usize>,
    /// Waits for the user to confirm its conflicts.
    pub pending_enabled: bool,
    pub conflicts: Vec<Conflict>,
    pub marked: bool,
}

impl Mod {
    pub fn has_conflict(&self) -> bool {
        !self.conflicts.is_empty()
    }
}

/// The Mods page of a character.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModList {
    pub mods: Vec<Mod>,
    pub sections: Vec<AppearanceSection>,
    pub enabled_section_ids: Vec<String>,
    pub toggle_queue: QueueState,
    pub loaders: Vec<LoaderInfo>,
    pub character_aliases: Vec<String>,
    /// The list is long: rows ask for their picture with [`mod_cover`] when they come into view.
    pub covers_deferred: bool,
}

/// The details of one Mod.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModDetails {
    pub gallery: Gallery,
    pub preview: Option<ImageSource>,
    pub hotkey_groups: Vec<HotkeyGroup>,
}

/// Where a Mod is and how its pictures are read.
#[derive(Clone)]
pub struct PreviewMod {
    pub path: PathBuf,
    /// Set for another loader's Mod.
    pub companion: Option<Route>,
    pub options: PreviewOptions,
}

/// A character's Mods over all loaders of the current game.
pub fn list_mods(_character_name: &str) -> Result<ModList> {
    todo!()
}

/// The picture of one Mod of the current game.
pub fn mod_cover(_character_name: &str, _mod_name: &str) -> Result<Option<ImageSource>> {
    todo!()
}

/// The Mod a page addresses, in whichever loader it is.
pub fn resolve_preview_mod(_character_name: &str, _mod_name: &str, _game_id: &str) -> Result<PreviewMod> {
    todo!()
}

/// Tells the windows that a Mod shows another picture. `gallery_changed` when it has one more.
pub fn notify_preview_changed(
    _character_name: &str,
    _mod_name: &str,
    _game_id: &str,
    _image: &ImageSource,
    _image_id: &str,
    _gallery_changed: bool,
) {
    todo!()
}

/// The pictures and keys of a Mod. With `refresh` other windows read its keys again too.
pub fn mod_details(
    _character_name: &str,
    _mod_name: &str,
    _refresh: bool,
    _game_id: Option<&str>,
) -> Result<ModDetails> {
    todo!()
}

/// One switch of a folder.
#[derive(Clone, Debug, Default)]
pub struct ModToggle {
    pub game_id: String,
    pub character_name: String,
    pub mod_name: String,
    pub enable: bool,
    pub auto_reload: bool,
}

/// Switches a Mod of the current loader. In a batch, refreshes and game reloads wait for
/// [`commit_toggle_batch`], which runs them once.
pub fn apply_mod_toggle(_toggle: &ModToggle, _batch: Option<&mut ToggleBatch>) -> Result<Toggled> {
    todo!()
}

pub fn commit_toggle_batch(_batch: &mut ToggleBatch) -> Result<()> {
    todo!()
}

/// Switches a Mod as a page or the in-game window (`overlay`) asks. With `displace` the enabled
/// Mods it overlaps give way.
pub fn toggle_mod(
    _character_name: &str,
    _mod_name: &str,
    _enable: bool,
    _overlay: bool,
    _displace: bool,
) -> Result<Toggled> {
    todo!()
}

/// Enables the pending Mods of a character in spite of their conflicts.
pub fn confirm_mod_conflicts(_character_name: &str, _overlay: bool) -> Result<Confirmed> {
    todo!()
}
