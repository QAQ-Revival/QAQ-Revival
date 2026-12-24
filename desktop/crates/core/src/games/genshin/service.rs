//! What the settings pages do with the check and the anti-error session.

use super::{
    anticrash::{AntiCrashChange, AntiCrashReport, Cleanup},
    diagnostics::CheckReport,
};
use crate::prelude::*;

/// A change of the check's settings. Fields left out stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckSettingsChange {
    pub preflight_enabled: Option<bool>,
    pub launch_args: Option<String>,
}

pub fn check_environment() -> Result<CheckReport> {
    todo!()
}

pub fn update_check_settings(_change: CheckSettingsChange) -> Result<CheckReport> {
    todo!()
}

pub fn export_check() -> Result<Option<PathBuf>> {
    todo!()
}

pub fn update_anti_crash(_change: AntiCrashChange) -> Result<AntiCrashReport> {
    todo!()
}

pub fn clean_up_session() -> Cleanup {
    todo!()
}

pub fn select_custom_dll() -> Result<Option<PathBuf>> {
    todo!()
}
