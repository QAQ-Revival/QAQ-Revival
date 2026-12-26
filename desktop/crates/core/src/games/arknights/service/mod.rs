//! What the manager does with the Arknights library: switching, deploying, building, launching.

mod building;
mod deploying;
mod importing;
mod library;
mod state;
mod switching;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

pub use self::{
    building::{
        check_bindings, game_version, launch, original_hd, prepare_loader, run_worker, shutdown, supports_capability,
        tools_stamp, worker_path,
    },
    deploying::{enabled_entries, last_reports, on_mods_changed, sync_all},
    importing::{analyze, create_copy, describe_versions, prepare_imported_mod, version},
    library::{
        change_layout_backup, character_ids, initialize, names, paths, ready, resolve_mod, status, tend,
        validate_library,
    },
    switching::{BatchOutcome, ToggleBatch, apply_preset_toggles, rename_version, toggle_mod, use_part, use_versions},
};
pub(super) use self::deploying::sync_changed;
use super::{component::ComponentState, files::Collision, layout::ModName};
use crate::prelude::*;

pub use super::GAME;

/// Whether a switch, a build or a launch is going on.
pub fn is_busy() -> bool {
    state::is_busy()
}

/// Runs one operation on the library or the loader. Fails at once while another is going on.
pub fn exclusive<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    let _busy = state::Busy::operation()?;
    work()
}

/// Deploys one Mod again and hands it to the running game.
pub fn reload_mod(version: &ModName) -> Result<ReloadResult> {
    exclusive(|| super::reload::reload(&[super::reload::Target { name: version.clone(), delta: false }], false, false))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub root: PathBuf,
    /// The Mods.
    pub library: PathBuf,
    /// The copy of the enabled Mods that builds read.
    pub destination: PathBuf,
    /// The bundles the loader hands to the game.
    pub bundle_root: PathBuf,
    /// `Arknights.exe`, whether or not it exists.
    pub game: Option<PathBuf>,
}

/// How the deployment of the enabled Mods went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    pub success: bool,
    pub error: Option<String>,
    pub mod_count: usize,
    pub file_count: usize,
    pub updated_at: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkipReason {
    Identical,
    Similar,
}

/// What an imported version turned out to repeat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "name")]
pub enum Existing {
    /// The game's own resources.
    Game,
    /// Something else of the game, as the tools call it.
    Origin(String),
    /// The Mod name of a version of the same character.
    Mod(String),
}

/// An imported version that was not kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedVersion {
    pub status: SkipReason,
    pub mod_name: String,
    pub existing: Existing,
}

#[derive(Clone, Debug, Default)]
pub struct Imported {
    /// The versions the package became, switched off.
    pub installed: Vec<PathBuf>,
    /// Kept in the library but excluded from the import sheet's activation offer.
    pub unavailable: Vec<PathBuf>,
    pub skipped: Vec<SkippedVersion>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutBackup {
    pub finished_at: String,
    /// Packages of the older layout that were filed.
    pub packages: usize,
    pub failed: Vec<LayoutFailure>,
    pub bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LayoutFailure {
    pub name: String,
    pub error: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutStatus {
    /// An older library is being brought over.
    pub filing: bool,
    pub error: Option<String>,
    pub backup: Option<LayoutBackup>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub root: PathBuf,
    pub library: PathBuf,
    pub destination: PathBuf,
    pub bundle_root: PathBuf,
    pub game_path: Option<PathBuf>,
    #[serde(flatten)]
    pub component: ComponentState,
    pub sync: Option<SyncState>,
    pub layout: LayoutStatus,
    pub migration_error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BackupAction {
    Remove,
    /// Puts the library back into the older layout. This manager would bring it over again at its
    /// next start, so the caller quits.
    Restore,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutRestored {
    pub restored: usize,
    /// Packages and parts that are gone from the library.
    pub missing: Vec<String>,
}

/// A Mod the last build left out, by the id of its folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkippedMod {
    pub r#mod: String,
    #[serde(flatten)]
    pub details: Map<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedLoader {
    pub path: PathBuf,
    pub manifest: PathBuf,
    pub bundle_count: usize,
    pub resource_count: usize,
    pub skipped_mods: Vec<SkippedMod>,
    pub notice: Option<String>,
    /// Nothing had changed since the last build.
    pub cached: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Launched {
    pub pid: Option<u32>,
    pub notice: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingCheck {
    /// False when there is nothing to check or the check could not be made now.
    pub checked: bool,
    pub signature: String,
    pub skipped_mods: Vec<SkippedMod>,
    pub notice: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToggleRequest {
    pub character_name: String,
    pub mod_name: String,
    pub enable: bool,
    /// Whether the running game takes the change over at once.
    pub auto_reload: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToggleOutcome {
    pub already_in_state: bool,
    pub auto_reloaded: bool,
    /// The game shows the change on pages opened from now on.
    pub refresh_required: bool,
    pub bundle_count: usize,
    pub reload_error: Option<String>,
    /// Mod names of the same character that were switched off to make room.
    pub displaced: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UseVersions {
    /// Versions to switch on.
    pub r#use: Vec<ModName>,
    /// Versions to switch off.
    pub release: Vec<ModName>,
    /// What the page showed, by `character/Mod`. A switch made since then is reported instead of
    /// being overwritten.
    pub expected: Option<BTreeMap<String, bool>>,
    /// The approval of [`UseOutcome::Confirm`], once the user agreed.
    pub approval: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UsePart {
    /// The version to use; nothing gives the part back to the game.
    pub choice: Option<ModName>,
    /// The versions shown beside it.
    pub others: Vec<ModName>,
    pub expected: Option<BTreeMap<String, bool>>,
    pub approval: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchedVersion {
    #[serde(flatten)]
    pub name: ModName,
    pub enabled: bool,
}

#[derive(Clone, Debug)]
pub enum UseOutcome {
    Done {
        changed: Vec<SwitchedVersion>,
        /// How many of the versions asked for are in use, when some of them conflict.
        used_count: Option<usize>,
        reload_error: Option<String>,
    },
    /// Nothing was done: these versions would be switched off or left out. Ask the user, then
    /// repeat the request with the approval.
    /// An enabled one is switched off, another one is left out.
    Confirm { approval: String, conflicts: Vec<SwitchedVersion> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renamed {
    /// What is shown.
    pub display_name: String,
    pub mod_name: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub notes: String,
    pub tags: Vec<String>,
    pub source_url: String,
    pub package_name: String,
    pub archive_info: Option<ArchiveInfo>,
}

/// The archive a version came in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArchiveInfo {
    pub file: String,
    pub password: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReloadResult {
    pub auto_reloaded: bool,
    pub bundle_count: usize,
    pub refresh_required: bool,
}

/// One resource of a package and where it goes in the PC client, as the tools found it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResourcePlan {
    pub id: String,
    /// The file it comes from, and the resource inside it.
    pub source: String,
    pub asset: String,
    pub resource: String,
    pub target: String,
    pub bundle: String,
    pub matched: bool,
    pub changed: bool,
    pub comparison: String,
    pub android_stock: bool,
    pub extra_texture: bool,
    pub appearance_aliases: Vec<String>,
    /// The outfit it belongs to.
    pub appearance_section_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionName {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    /// Names this analysis for [`create_copy`], for half an hour.
    pub token: String,
    /// An unconverted game bundle rather than loose resources.
    pub is_bundle: bool,
    pub plans: Vec<ResourcePlan>,
    pub matched: usize,
    pub renamed: usize,
    /// Finished texts.
    pub warnings: Vec<String>,
    pub sections: Vec<SectionName>,
    pub collisions: Vec<Collision>,
}

#[derive(Clone, Debug)]
pub struct CreatedCopy {
    pub name: ModName,
    pub path: PathBuf,
    pub installed: Vec<PathBuf>,
    /// Resources written.
    pub count: usize,
    pub warnings: Vec<String>,
}
