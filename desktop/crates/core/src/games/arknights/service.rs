//! What the manager does with the Arknights library: switching, deploying, building, launching.

use std::{collections::BTreeMap, sync::Arc};

use super::{
    component::ComponentState,
    deployment::{ModEntry, Reports},
    files::Collision,
    layout::ModName,
    names::Names,
};
use crate::{prelude::*, support::task::CancelToken};

pub use super::GAME;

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

pub fn paths() -> Paths {
    todo!()
}

/// The ids of an operator from all its names, `char_…`.
pub fn character_ids(_character_name: &str) -> Vec<String> {
    todo!()
}

/// Fails for a Mod folder that is a link, or that overlaps the game or the manager's own folders.
/// Without `game` the configured one counts.
pub fn validate_library(_library: &Path, _game: Option<&Path>) -> Result<()> {
    todo!()
}

/// Creates the library, or starts bringing an older one over.
pub fn initialize() {
    todo!()
}

/// Waits until the library can be read. A migration that failed is tried again by whoever asks next.
pub fn ready() -> Result<()> {
    todo!()
}

/// Takes over what was changed in Explorer since the library was last read. True when something
/// was, so that an inventory read before is out of date.
pub fn tend() -> bool {
    todo!()
}

/// Whether a switch, a build or a launch is going on.
pub fn is_busy() -> bool {
    todo!()
}

/// Runs one operation on the library or the loader. Fails at once while another is going on.
pub fn exclusive<T>(_work: impl FnOnce() -> Result<T>) -> Result<T> {
    todo!()
}

/// The names filing and labels use. Reads the game's tables once for each game version.
pub fn names() -> Arc<Names> {
    todo!()
}

/// The enabled Mods in the order they are laid over each other. Hidden characters have none.
pub fn enabled_entries() -> Result<Vec<ModEntry>> {
    todo!()
}

/// What the last deployment read of each enabled Mod, where nothing changed since.
pub fn last_reports() -> Reports {
    todo!()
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

/// Deploys the enabled Mods again after files in the library changed. Does nothing for another
/// game, and waits for a running operation to end.
pub fn on_mods_changed(_game_id: &str) -> Option<SyncState> {
    todo!()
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
    /// The game's resources before the picture enhancement.
    Origin(String),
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
    pub skipped: Vec<SkippedVersion>,
}

/// Files an unpacked package: each part of it becomes a version, switched off. With `review`
/// versions the library or the game already has are left out, asking about similar ones.
pub fn prepare_imported_mod(_mod_path: &Path, _review: bool) -> Result<Imported> {
    todo!()
}

/// The names versions are addressed by, for the lists an import answers with.
pub fn describe_versions(_directories: &[PathBuf]) -> Vec<ModName> {
    todo!()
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

pub fn status() -> Status {
    todo!()
}

/// Deploys every enabled Mod again.
pub fn sync_all() -> Result<SyncState> {
    todo!()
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

/// Nothing after [`BackupAction::Remove`].
pub fn change_layout_backup(_action: BackupAction) -> Result<Option<LayoutRestored>> {
    todo!()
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

/// Deploys and builds what a launch needs. The work follows what changed since the last one.
pub fn prepare_loader() -> Result<PreparedLoader> {
    todo!()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Launched {
    pub pid: Option<u32>,
    pub notice: Option<String>,
}

/// Builds what changed and starts the game through the loader.
pub fn launch() -> Result<Launched> {
    todo!()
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

/// After a game update, tries the full build without writing it, to name the Mods the next
/// launch would leave out.
pub fn check_bindings() -> BindingCheck {
    todo!()
}

/// Sends one request to `ArknightsTools.exe` and waits for its answer.
pub fn run_worker(_request: &Value, _cancel: Option<&CancelToken>) -> Result<Value> {
    todo!()
}

/// `ArknightsTools.exe`, verified.
pub fn worker_path() -> Result<PathBuf> {
    super::component::resolve_file("ArknightsTools/ArknightsTools.exe")
}

/// The installed tools, by their program: a catalogue read by other tools is read again.
pub fn tools_stamp() -> String {
    todo!()
}

pub fn supports_capability(name: &str) -> bool {
    super::component::supports(name)
}

/// The version of the game's newest bundles, empty when unknown.
pub fn game_version(_game: &Path) -> String {
    todo!()
}

/// Whether the enhanced pictures of the game itself are on.
pub fn original_hd() -> bool {
    todo!()
}

/// The folder of a Mod by its name, which has to be in the library.
pub fn resolve_mod(_character_name: &str, _mod_name: &str) -> Result<PathBuf> {
    todo!()
}

#[derive(Clone, Debug, PartialEq, Eq)]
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

/// Switches one Mod with its deployment and reload. Announces the change itself.
pub fn toggle_mod(_request: &ToggleRequest) -> Result<ToggleOutcome> {
    todo!()
}

/// Several switches with one deployment and one reload. Folders are renamed as they are staged;
/// until the batch is committed or dropped no launch or build can start.
#[derive(Default)]
pub struct ToggleBatch {
    staged: Vec<()>,
}

pub struct BatchOutcome {
    /// In the order of [`ToggleBatch::stage`]. A failed deployment fails all of them after every
    /// folder is back where it was.
    pub results: Vec<Result<ToggleOutcome>>,
    /// The versions that were switched, with those that made room. The caller announces them.
    pub changed: Vec<ModName>,
}

impl ToggleBatch {
    /// Returns the position of the result.
    pub fn stage(&mut self, _request: ToggleRequest) -> usize {
        self.staged.push(());
        todo!()
    }

    pub fn commit(self) -> BatchOutcome {
        todo!()
    }
}

/// Switches a whole set for a preset: every request is applied, or none.
pub fn apply_preset_toggles(_requests: Vec<ToggleRequest>) -> Result<()> {
    todo!()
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
    Confirm { approval: String, conflicts: Vec<ModName> },
}

/// Switches several versions at once, in one deployment and one reload.
pub fn use_versions(_request: UseVersions) -> Result<UseOutcome> {
    todo!()
}

/// Picks the version of one part, or gives the part back to the game.
pub fn use_part(_request: UsePart) -> Result<UseOutcome> {
    todo!()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renamed {
    /// What is shown.
    pub display_name: String,
    pub mod_name: String,
    pub path: PathBuf,
}

/// Renames a version with its folder, so that the library reads the same in Explorer. What a
/// folder cannot be called is only shown.
pub fn rename_version(_version: &ModName, _name: &str) -> Result<Renamed> {
    todo!()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub notes: String,
    pub tags: Vec<String>,
    pub source_url: String,
    pub package_name: String,
    /// What was recorded about the archive it came in.
    pub archive_info: Option<ArchiveInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArchiveInfo {
    #[serde(flatten)]
    pub fields: Map<String, Value>,
}

/// What the manager knows about one version. With `notes` they are saved first.
pub fn version(_version: &ModName, _notes: Option<&str>) -> Result<VersionInfo> {
    todo!()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReloadResult {
    pub auto_reloaded: bool,
    pub bundle_count: usize,
    pub refresh_required: bool,
}

/// Deploys one Mod again and hands it to the running game.
pub fn reload_mod(_version: &ModName) -> Result<ReloadResult> {
    todo!()
}

/// One resource of a package and where it goes in the PC client, as the tools found it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResourcePlan {
    pub id: String,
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
    pub warnings: Vec<String>,
    pub sections: Vec<SectionName>,
    pub collisions: Vec<Collision>,
}

/// Compares a Mod with the game's own resources.
pub fn analyze(_version: &ModName) -> Result<Analysis> {
    todo!()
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

/// Writes a repaired or converted copy with the selected resources. All of them without a
/// selection, which a bundle has to have.
pub fn create_copy(_token: &str, _selected: Option<&[String]>) -> Result<CreatedCopy> {
    todo!()
}

/// Ends the tools that still run, when the manager exits. A stopped build keeps its bundles.
pub fn shutdown() {
    todo!()
}
