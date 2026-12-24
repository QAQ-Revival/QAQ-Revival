//! The matrix of loaders, their installed builds and what those can do.

use super::diagnostic_capabilities::Requirement;
use crate::{install::mi_forks::RuntimeBackend, prelude::*};

#[derive(Clone, Debug, PartialEq)]
pub struct CapabilityMatrix {
    pub games: Vec<GameCapabilities>,
    /// False when the configuration could not be read, so nothing is known about switches.
    pub config_known: bool,
    pub active_game_id: Option<String>,
    /// Milliseconds since 1970.
    pub checked_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameCapabilities {
    pub id: String,
    pub name: String,
    pub current_loader: Option<String>,
    pub launch_mode: Option<String>,
    /// The loaders, each followed by its plug-ins.
    pub loaders: Vec<LoaderCard>,
}

/// What is known of one loader. Nothing in an `Option<bool>` means it could not be told.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoaderCard {
    pub id: String,
    pub label: String,
    pub installed: Option<bool>,
    pub enabled: Option<bool>,
    pub version: Option<String>,
    pub build: Option<String>,
    pub backend: Option<RuntimeBackend>,
    pub matches_package: Option<bool>,
    /// EFMR only: its two programs apart.
    pub runtime_matches_package: Option<bool>,
    pub loader_matches_package: Option<bool>,
    /// EFMI only.
    pub core: Option<CoreInfo>,
    pub rows: Vec<CapabilityRow>,
    /// What to say below the card, ends of `capabilities.advice.<code>`.
    pub advice: Vec<&'static str>,
    pub packages: Vec<PackageInfo>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CapabilityRow {
    /// `capabilities.features.<id>`.
    pub id: &'static str,
    pub requirement: Requirement,
    pub state: CapabilityState,
}

/// `capabilities.states.<name>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityState {
    Missing,
    Unknown,
    Supported,
    Outdated,
    NoProtocol,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CoreChannel {
    Official,
    Fork,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CoreInfo {
    pub version: Option<String>,
    pub channel: Option<CoreChannel>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PackageOrigin {
    Bundled,
    Downloaded,
}

/// `capabilities.packages.<name>` when there is no origin to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PackageStatus {
    Ok,
    Missing,
    Invalid,
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageInfo {
    pub name: &'static str,
    pub origin: Option<PackageOrigin>,
    pub status: PackageStatus,
    pub version: Option<String>,
    pub build: Option<String>,
}

/// The matrix, at most two minutes old unless `refresh`. Callers at the same time share one look.
pub fn read(_refresh: bool) -> Result<std::sync::Arc<CapabilityMatrix>> {
    todo!()
}

/// Forgets the matrix after a loader was switched, installed or updated.
pub fn invalidate() {
    todo!()
}
