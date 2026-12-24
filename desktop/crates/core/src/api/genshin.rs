//! Genshin Impact's environment check and anti-error start.

pub use crate::games::genshin::{
    anticrash::{
        AntiCrashChange, AntiCrashReport, AntiCrashSettings, Cleanup, DllSwapReport, FirewallRule, InjectMode,
        OriginalDllReport, SessionReport,
    },
    diagnostics::{Check, CheckLevel, CheckReport, CheckSummary, LogHint, LogReport},
    service::CheckSettingsChange,
};
use crate::{
    games::genshin::{anticrash, service},
    prelude::*,
};

pub fn genshin_check_environment() -> Result<CheckReport> {
    operation_log::run("genshin:check-environment", (), service::check_environment)
}

pub fn genshin_update_check_settings(change: CheckSettingsChange) -> Result<CheckReport> {
    operation_log::run("genshin:update-check-settings", (), || service::update_check_settings(change))
}

/// Asks where to and saves the report without paths. Nothing when the user backed out.
pub fn genshin_export_check() -> Result<Option<PathBuf>> {
    operation_log::run("genshin:export-check", (), service::export_check)
}

pub fn genshin_get_anti_crash() -> Result<AntiCrashReport> {
    operation_log::run("genshin:get-anticrash", (), anticrash::get)
}

pub fn genshin_update_anti_crash(change: AntiCrashChange) -> Result<AntiCrashReport> {
    operation_log::run("genshin:update-anticrash", (), || service::update_anti_crash(change))
}

/// Takes the session back unless the game still runs.
pub fn genshin_anti_crash_cleanup() -> Cleanup {
    service::clean_up_session()
}

/// Asks for a DLL. Nothing when the user backed out.
pub fn genshin_select_custom_dll() -> Result<Option<PathBuf>> {
    operation_log::run("genshin:select-custom-dll", (), service::select_custom_dll)
}
