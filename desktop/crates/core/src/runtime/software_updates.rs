//! New versions of the manager: when to look, what was found, and installing it on exit.

use crate::prelude::*;

pub use super::software_update::{
    InstallAction, InstallPhase, InstallProblem, InstallResult, InstallStatus, InstallerState, LocalSummary, UpdateSummary,
};

/// Sent with the new state whenever it changes, also while downloading.
pub static SOFTWARE_UPDATE_CHANGED: Topic<UpdateState> = Topic::new();

/// The version of this program.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A release on GitHub.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: String,
    /// It has the archive the manager can install by itself.
    #[serde(default)]
    pub portable: bool,
    pub url: String,
    pub published_at: Option<String>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateState {
    /// Nothing when this copy cannot update itself, as from the build folder.
    pub installer: Option<InstallerState>,
    /// Look for updates automatically, every `interval_days` calendar days.
    pub enabled: bool,
    pub interval_days: u32,
    pub current_version: String,
    pub checking: bool,
    /// Milliseconds since 1970, 0 for never.
    pub last_attempt_at: i64,
    pub last_checked_at: i64,
    pub release: Option<Release>,
    /// GitHub has no release at all.
    pub no_release: bool,
    pub update_available: bool,
    /// The version whose notice the user closed.
    pub dismissed_version: String,
    /// Why the last check failed.
    pub error: Option<String>,
    pub retry_after: i64,
}

impl UpdateState {
    /// The version to announce, unless its notice was closed.
    pub fn announced(&self) -> Option<&Release> {
        self.release.as_ref().filter(|release| self.update_available && release.version != self.dismissed_version)
    }
}

/// The state as pages show it. The first call after an update also confirms that the new version
/// started, so only the main window may ask.
pub fn state() -> UpdateState {
    todo!()
}

pub fn configure(_enabled: bool, _interval_days: u32) -> Result<UpdateState> {
    todo!()
}

/// Looks for a release now. A failed look is in the state, not an error.
pub fn check() -> Result<UpdateState> {
    todo!()
}

/// Downloads, previews, schedules, cancels or restores. Returns when that step is done; `Cancel`
/// may be called meanwhile. What went wrong is in the installer state.
pub fn action(_action: InstallAction) -> Result<UpdateState> {
    todo!()
}

pub fn dismiss(_version: &str) -> Result<UpdateState> {
    todo!()
}

/// Starts the automatic checks. Call it once at the start of the program.
pub fn start() {
    todo!()
}

/// Starts the scheduled installation. Call it last, when the program exits.
pub fn on_quit() {
    todo!()
}

/// Whether `candidate` is a later release than `installed`. Prereleases never are.
pub fn newer_version(_candidate: &str, _installed: &str) -> bool {
    todo!()
}
