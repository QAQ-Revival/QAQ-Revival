//! Endfield's HDR: Windows Auto HDR, RenoDX on EFMI's DX11 runtime, or the HDR10 output of EFMR. They
//! exclude each other.

use super::{
    native_hdr::{VulkanHdr, VulkanHdrChange},
    vulkan::{Check, ForkBuild},
};
use crate::{
    install::{component_updates::PackageUpdates, mi_forks::RuntimeBackend},
    prelude::*,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HdrMode {
    #[default]
    Off,
    /// Windows Auto HDR.
    Auto,
    /// RenoDX with EFMI on DX11.
    Native,
    /// The HDR10 output of EFMR.
    Vulkan,
}

/// EFMR's HDR10 output.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VulkanHdrState {
    /// EFMR is installed.
    pub ready: bool,
    /// EFMR's version.
    pub version: Option<String>,
    /// Nothing without EFMR.
    pub settings: Option<VulkanHdr>,
    pub can_use: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HdrStatus {
    pub mode: HdrMode,
    /// RenoDX is chosen.
    pub native: bool,
    /// Windows applies Auto HDR to the game, by its own setting or the global one.
    pub auto: bool,
    /// EFMR's output is on.
    pub vulkan: bool,
    /// Auto HDR is on beside another output.
    pub conflict: bool,
    /// The RenoDX build in the data folder, while its files are intact.
    pub local: Option<ForkBuild>,
    /// The RenoDX build that can be installed.
    pub available: Option<ForkBuild>,
    /// Of EFMI's runtime, nothing without one.
    pub backend: Option<RuntimeBackend>,
    pub vulkan_hdr: VulkanHdrState,
    pub fork_updates: PackageUpdates,
    pub can_use_native: bool,
    /// What RenoDX needs.
    pub checks: Vec<Check>,
    /// Where RenoDX is installed.
    pub root: PathBuf,
    pub game_path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HdrForkUpdate {
    pub status: HdrStatus,
    /// The version downloaded.
    pub updated: String,
    /// The installed files were replaced with it.
    pub applied: bool,
}

pub fn status() -> Result<HdrStatus> {
    todo!()
}

/// Takes effect when the game starts next. Fails while it runs.
pub fn set_mode(_mode: HdrMode) -> Result<HdrStatus> {
    todo!()
}

/// Tunes EFMR's output. The game reads it on F10, so it may be running. `enabled` is not taken here,
/// see [`set_mode`]. Returns the settings as they are now.
pub fn set_vulkan(_change: &VulkanHdrChange) -> Result<VulkanHdr> {
    todo!()
}

/// Puts the RenoDX files in place, or repairs them. The user's own tuning stays.
pub fn install() -> Result<HdrStatus> {
    todo!()
}

/// Asks the fork for a newer build. A failure is part of the status.
pub fn check_updates(_force: bool) -> Result<HdrStatus> {
    todo!()
}

/// Takes the build the fork released last.
pub fn update_fork() -> Result<HdrForkUpdate> {
    todo!()
}

/// What starts the game and loads the Mods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launcher {
    Efmi,
    Efmr,
    /// The game alone, or beside loaders that are neither.
    Other,
}

/// Called before a launch: fails when RenoDX is chosen and this launch could not run it.
pub fn prepare_launch(_launcher: Launcher) -> Result<()> {
    todo!()
}

/// What a launch with EFMI loads ahead of the runtime: ReShade has to be there before the game makes
/// its device.
pub fn libraries() -> Vec<PathBuf> {
    todo!()
}

/// What to say about the chosen HDR output when a launch goes without it: RenoDX loads only with EFMI,
/// EFMR's own HDR only when EFMR starts the game.
pub fn skipped(_launcher: Launcher) -> Option<String> {
    todo!()
}
