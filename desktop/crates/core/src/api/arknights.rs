//! The Arknights library: versions, parts, the loader and its settings.

use std::path::Path;

pub use crate::games::arknights::{
    component::ComponentState,
    cursor::{CursorMode, CursorStatus},
    files::Collision,
    launch_option::{LaunchOption, LaunchOptionStatus},
    layout::ModName,
    library::{Category, SEPARATOR, is_category_folder, targets_overlap},
    quality::{Quality, QualityChange, QualityRequest, QualityState},
    service::{
        Analysis, ArchiveInfo, BackupAction, BindingCheck, CreatedCopy, LayoutBackup, LayoutRestored, LayoutStatus,
        PreparedLoader, ReloadResult, ResourcePlan, SectionName, SkippedMod, Status, SwitchedVersion, SyncState,
        UseOutcome, UsePart, UseVersions, VersionInfo,
    },
};
use crate::{
    error::Result,
    games::arknights::{cursor, launch_option, quality, service},
};

pub fn arknights_status() -> Status {
    service::status()
}

pub fn arknights_sync() -> Result<SyncState> {
    service::sync_all()
}

pub fn arknights_prepare_loader() -> Result<PreparedLoader> {
    service::prepare_loader()
}

pub fn arknights_check_bindings() -> BindingCheck {
    service::check_bindings()
}

pub fn arknights_reload_mod(version: &ModName) -> Result<ReloadResult> {
    service::reload_mod(version)
}

pub fn arknights_use_versions(request: UseVersions) -> Result<UseOutcome> {
    service::use_versions(request)
}

pub fn arknights_use_part(request: UsePart) -> Result<UseOutcome> {
    service::use_part(request)
}

pub fn arknights_version(version: &ModName) -> Result<VersionInfo> {
    service::version(version, None)
}

/// Saves the notes of a version.
pub fn arknights_set_version_notes(version: &ModName, notes: &str) -> Result<VersionInfo> {
    service::version(version, Some(notes))
}

pub fn arknights_layout_backup(action: BackupAction) -> Result<Option<LayoutRestored>> {
    service::change_layout_backup(action)
}

pub fn arknights_quality(request: &QualityRequest) -> Result<QualityState> {
    quality::state(request)
}

pub fn arknights_cursor_status() -> Result<CursorStatus> {
    cursor::status()
}

pub fn arknights_set_system_cursor(enabled: bool, game_path: &Path) -> Result<CursorStatus> {
    service::exclusive(|| cursor::set_enabled(enabled, game_path))
}

/// `arknightsWindowStatus`, `arknightsMouseStatus` and `arknightsHDStatus`.
pub fn arknights_launch_option(option: LaunchOption) -> Result<LaunchOptionStatus> {
    launch_option::status(option)
}

/// `arknightsSetResizableWindow`, `arknightsSetMouseCoalescing` and `arknightsSetOriginalHD`.
pub fn arknights_set_launch_option(option: LaunchOption, enabled: bool, game_path: &Path) -> Result<LaunchOptionStatus> {
    service::exclusive(|| launch_option::set_enabled(option, enabled, game_path))
}

pub fn arknights_analyze(version: &ModName) -> Result<Analysis> {
    service::analyze(version)
}

pub fn arknights_create_copy(token: &str, selected: Option<&[String]>) -> Result<CreatedCopy> {
    service::create_copy(token, selected)
}
