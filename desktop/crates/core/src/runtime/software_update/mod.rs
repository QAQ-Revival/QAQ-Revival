//! Replacing the installed files with those of a release.
//!
//! The manager downloads and checks a release into `.qaqr-update\RollbackSlot-A-<id>` beside its
//! files. After it exits, a copy of its program in that slot moves the files, starts the new
//! version and puts everything back when that one does not come up. Two older slots stay for going
//! back. `.qaqr-update\state.json` and the slots are shared with the Electron manager in both
//! directions: either one finishes, confirms or undoes what the other began.

pub mod download;
pub mod payload;
pub mod receipt;
pub mod service;
pub mod transaction;
pub mod worker;
#[cfg(test)]
pub(super) mod tests;

use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InstallPhase {
    #[default]
    Idle,
    Downloading,
    Verifying,
    /// Checked and previewed; the user decides.
    Ready,
    /// Installed when the manager exits.
    Queued,
}

/// What a page asks for. The versions guard against acting on another release than the one shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallAction {
    Download { version: String },
    /// Compares the files again.
    DryRun { version: String },
    Install { version: String },
    /// Replaces a locally deployed build. `review` is the preview the user agreed to.
    ConfirmLocal { version: String, review: String },
    Restore { version: String },
    Cancel,
}

/// Why a step failed. `code` is the end of `settings.updates.install.errors.<code>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallProblem {
    pub code: String,
    /// The file it is about, empty when none.
    pub file: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallStatus {
    Installed,
    Restored,
    /// The new version did not start; the old one is back.
    RolledBack,
    Failed,
}

/// How the last installation ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallResult {
    pub status: InstallStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// What an update would change, in files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct UpdateSummary {
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
    /// Files the user edited that the new version does not have. They stay.
    pub preserved: usize,
    /// Set when a local build was deployed over the release.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local: Option<LocalSummary>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSummary {
    /// The release the local build was deployed over.
    pub original: String,
    pub app_files: usize,
    pub component_files: usize,
    pub components: Vec<String>,
    pub backup_files: usize,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallerState {
    pub phase: InstallPhase,
    pub received: u64,
    pub total: u64,
    pub summary: Option<UpdateSummary>,
    /// Identifies the preview, for [`InstallAction::ConfirmLocal`].
    pub review: Option<String>,
    pub error: Option<InstallProblem>,
    pub result: Option<InstallResult>,
    /// The version being installed or gone back to.
    pub target: Option<String>,
    /// The version that can be restored.
    pub restore_version: Option<String>,
    /// An installation was cut short and can only be undone.
    pub interrupted: bool,
    /// The updater still works on it.
    pub waiting: bool,
}
