//! A look at the game, its importer and their last log. Nothing is changed.

use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckLevel {
    Ok,
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: String,
    pub title: String,
    pub level: CheckLevel,
    pub message: String,
    /// What was looked at. Left out of exported reports.
    #[serde(skip_serializing, default)]
    pub path: Option<PathBuf>,
}

/// A known problem found in a log, with how many lines name it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogHint {
    pub id: String,
    pub title: String,
    pub advice: String,
    pub count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogReport {
    pub name: String,
    pub modified_at: String,
    /// Only the end of a long log was read.
    pub tail_only: bool,
    pub hints: Vec<LogHint>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckSummary {
    pub errors: usize,
    pub warnings: usize,
    pub passed: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckReport {
    pub checked_at: String,
    /// Changes when anything that was checked does.
    pub revision: String,
    /// Whether every start checks first.
    pub preflight_enabled: bool,
    pub launch_args: String,
    pub checks: Vec<Check>,
    pub logs: Vec<LogReport>,
    pub summary: CheckSummary,
    /// What to tell the user after a change.
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeInfo {
    /// A complete program or library for x64 Windows.
    pub valid: bool,
    /// For the user, whether valid or not.
    pub reason: String,
}

/// Reads the headers of a program and checks that all of its sections are there.
pub fn pe_info(_file: &Path) -> PeInfo {
    todo!()
}

/// Whether two paths lead to the same file, through links as well.
pub fn same_path(_left: &Path, _right: &Path) -> bool {
    todo!()
}

/// Known problems in the end of a log. With `scoped` every line belongs to the game; otherwise only
/// lines that name it count. Nothing when the log cannot be read.
pub fn read_log_hints(_file: &Path, _scoped: bool) -> Option<LogReport> {
    todo!()
}

/// Checks a game's configuration.
pub fn check(_game: &GameConfig, _include_logs: bool) -> Result<CheckReport> {
    todo!()
}
