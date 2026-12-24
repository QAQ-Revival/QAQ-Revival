//! EFMI's renderer: DX11, or Vulkan over a D3D12 bridge. What is in use is read from the DLL on disk.

use super::vulkan_packages::OfficialUpdates;
use crate::{
    install::{component_updates::PackageUpdates, mi_forks::RuntimeBackend},
    prelude::*,
};

/// Whose build the runtime on disk is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuntimeChannel {
    Official,
    /// QAQ-Revival's repaired build.
    Fork,
    /// An older build of the fork.
    Outdated,
    /// The runtime this folder held before it became EFMR.
    Native,
    Other,
}

/// One line of a list of requirements.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    /// `game`, `mi`, `present`, `loader` or `renderer`.
    pub id: String,
    pub title: String,
    pub ok: bool,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForkBuild {
    pub version: Option<String>,
    /// The short source commit.
    pub build: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VulkanStatus {
    pub backend: RuntimeBackend,
    /// Whether the backend is not DX11.
    pub enabled: bool,
    /// Nothing while DX11 is in use.
    pub channel: Option<RuntimeChannel>,
    /// Every check passed.
    pub ready: bool,
    pub checks: Vec<Check>,
    /// The DLL on disk is in no version the manager holds, so replacing it cannot be undone.
    pub confirm_replace: bool,
    pub official_version: String,
    /// The repaired build at hand, if any.
    pub fork: Option<ForkBuild>,
    pub updates: OfficialUpdates,
    pub fork_updates: PackageUpdates,
    pub mi_root: Option<PathBuf>,
    pub game_path: Option<PathBuf>,
}

/// The result of a switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendChange {
    pub backend: RuntimeBackend,
    pub channel: Option<RuntimeChannel>,
    /// False when nothing had to change.
    pub restart_required: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VulkanForkUpdate {
    pub status: VulkanStatus,
    /// The version downloaded.
    pub updated: String,
    /// The build in use was replaced with it.
    pub applied: bool,
}

pub fn status() -> Result<VulkanStatus> {
    todo!()
}

/// `VulkanNative` cannot be chosen; that runtime is EFMR's now. `confirmed` allows replacing an unknown DLL.
pub fn set_backend(_backend: RuntimeBackend, _confirmed: bool) -> Result<BackendChange> {
    todo!()
}

/// `Official` or `Fork`.
pub fn set_channel(_channel: RuntimeChannel) -> Result<BackendChange> {
    todo!()
}

/// Asks the upstream and the fork for newer builds. A failure is part of the status.
pub fn check_updates(_force: bool) -> Result<VulkanStatus> {
    todo!()
}

/// Takes the upstream's newest release.
pub fn update() -> Result<VulkanStatus> {
    todo!()
}

/// Takes the repaired build the fork released last.
pub fn update_fork() -> Result<VulkanForkUpdate> {
    todo!()
}

/// Fails while Endfield or the XXMI Launcher runs. The Launcher writes into the same folder, for those
/// who still open it.
pub fn assert_endfield_stopped() -> Result<()> {
    todo!()
}
