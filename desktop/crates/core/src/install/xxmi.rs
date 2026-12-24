//! The runtime and Core of the 3DMigoto importers: what is installed, which releases there are, installing, updating
//! and switching between the official and QAQ-Revival's repaired builds. The files are in the importer's folder, the
//! parent of the game's Mods folder.

use std::sync::atomic::{AtomicBool, Ordering};

use super::component_updates::PackageUpdates;
use crate::prelude::*;

/// Sent when the files of a loader changed, or an operation on them began or ended.
pub static COMPONENTS_CHANGED: Topic<ComponentsChanged> = Topic::new();
/// How far a download of the importer's packages is.
pub static IMPORTER_PROGRESS: Topic<ImporterProgress> = Topic::new();

/// The services that install and update files a game loads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ComponentSource {
    /// The runtime and Core of the game's importer.
    #[serde(rename = "mi")]
    Importer,
    Efmr,
    /// EFMI's Vulkan runtime.
    Vulkan,
    Eff,
    /// RenoDX and ReShade for Endfield.
    Hdr,
    /// `wwmi-dx12` and ReShade for Wuthering Waves.
    Dx12,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentsChanged {
    pub game_id: String,
    /// Nothing when any of them may have changed.
    pub source: Option<ComponentSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImporterStage {
    Download,
    Install,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImporterProgress {
    pub game_id: String,
    /// `XXMI` for the runtime, or the importer's name.
    pub package: String,
    pub stage: ImporterStage,
    pub downloaded: u64,
    /// Zero while the size is not known.
    pub total: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImporterPart {
    Runtime,
    Core,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    Official,
    /// QAQ-Revival's repaired build.
    Fork,
}

/// What the files on disk are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocalKind {
    Official,
    Fork,
    /// An older build of the fork.
    Outdated,
    /// EFMI's Vulkan runtime, which the renderer switch replaces.
    Vulkan,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalBuild {
    pub kind: LocalKind,
    pub version: Option<String>,
    /// The short source commit of a repaired build.
    pub build: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairedBuild {
    pub version: Option<String>,
    /// The short source commit.
    pub build: String,
}

/// An official release beside what is installed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OfficialRelease {
    /// `XXMI` or the importer's name.
    pub id: String,
    pub installed: String,
    /// Empty before a check found one.
    pub latest: String,
    pub update_available: bool,
    pub error: String,
    pub source: String,
}

/// The runtime or the Core, with both builds of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImporterComponent {
    pub id: ImporterPart,
    pub name: String,
    pub source: String,
    pub local: LocalBuild,
    /// The version of the official build at hand.
    pub official: Option<String>,
    pub fork: Option<RepairedBuild>,
    /// There is a repaired build of it for this game.
    pub switchable: bool,
    pub can_use_official: bool,
    pub can_use_fork: bool,
    pub can_update_official: bool,
    /// The files on disk are in no version the manager holds, so a switch cannot bring them back.
    pub confirm_replace: bool,
    /// Why a switch is not possible.
    pub reason: Option<String>,
    /// To say once after a switch: the versions of the pair it made differ.
    pub note: Option<String>,
    pub updates: OfficialRelease,
    pub fork_updates: Option<PackageUpdates>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImporterStatus {
    /// `EFMI`, `WWMI`, `GIMI`, `ZZMI` or `SRMI`.
    pub importer: String,
    /// Missing while the game has no Mods folder.
    pub root: Option<PathBuf>,
    pub installed: bool,
    /// Empty while nothing is installed.
    pub components: Vec<ImporterComponent>,
    pub busy: bool,
}

/// The official release an update brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfficialUpdate {
    pub version: String,
}

/// The repaired build an update brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkUpdate {
    pub version: String,
    /// The repaired build in use was replaced with it.
    pub applied: bool,
}

/// Set for the length of an installation, switch or update of an importer.
static OPERATING: AtomicBool = AtomicBool::new(false);

/// Whether such an operation is under way. Changes of the other loaders are refused meanwhile.
pub fn is_busy() -> bool {
    OPERATING.load(Ordering::Acquire)
}

/// What is installed for a game, beside what the last check found.
pub fn status(_game_id: &str) -> Result<ImporterStatus> {
    todo!()
}

/// Asks for new official packages and repaired builds. A failure is part of the status.
pub fn check(_game_id: &str, _force: bool) -> Result<ImporterStatus> {
    todo!()
}

/// Puts the importer into its folder. An existing installation keeps its variants and gets what is missing or newer.
pub fn install(_game_id: &str) -> Result<()> {
    todo!()
}

/// Uses the other build of a part. `confirmed` allows replacing files the manager cannot bring back.
pub fn change(_game_id: &str, _part: ImporterPart, _variant: Variant, _confirmed: bool) -> Result<()> {
    todo!()
}

/// Takes the latest official release. In use, it replaces the files at once; beside a repaired build it is kept.
pub fn update_official(_game_id: &str, _part: ImporterPart) -> Result<OfficialUpdate> {
    todo!()
}

/// Takes the repaired build released last. The official one in use stays as it is.
pub fn update_fork(_game_id: &str, _part: ImporterPart) -> Result<ForkUpdate> {
    todo!()
}
