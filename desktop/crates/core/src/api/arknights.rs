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
    support::operation_log,
};
use serde_json::json;

pub fn arknights_status() -> Status {
    service::status()
}

pub fn arknights_sync() -> Result<SyncState> {
    operation_log::run("arknights:sync", (), service::sync_all)
}

pub fn arknights_prepare_loader() -> Result<PreparedLoader> {
    operation_log::run("arknights:prepare-loader", (), service::prepare_loader)
}

pub fn arknights_check_bindings() -> BindingCheck {
    service::check_bindings()
}

pub fn arknights_reload_mod(version: &ModName) -> Result<ReloadResult> {
    operation_log::run("arknights:reload-mod", version, || service::reload_mod(version))
}

pub fn arknights_use_versions(request: UseVersions) -> Result<UseOutcome> {
    operation_log::run("arknights:use-versions", (), || service::use_versions(request))
}

pub fn arknights_use_part(request: UsePart) -> Result<UseOutcome> {
    operation_log::run("arknights:use-part", json!({ "choice": request.choice }), || service::use_part(request))
}

pub fn arknights_version(version: &ModName) -> Result<VersionInfo> {
    operation_log::run("arknights:version", version, || service::version(version, None))
}

/// Saves the notes of a version.
pub fn arknights_set_version_notes(version: &ModName, notes: &str) -> Result<VersionInfo> {
    operation_log::run("arknights:version", version, || service::version(version, Some(notes)))
}

pub fn arknights_layout_backup(action: BackupAction) -> Result<Option<LayoutRestored>> {
    operation_log::run("arknights:layout-backup", (), || service::change_layout_backup(action))
}

pub fn arknights_quality(request: &QualityRequest) -> Result<QualityState> {
    operation_log::run("arknights:quality", (), || quality::state(request))
}

pub fn arknights_cursor_status() -> Result<CursorStatus> {
    operation_log::run("arknights:cursor-status", (), cursor::status)
}

pub fn arknights_set_system_cursor(enabled: bool, game_path: &Path) -> Result<CursorStatus> {
    operation_log::run("arknights:set-system-cursor", json!({ "enabled": enabled }), || {
        service::exclusive(|| cursor::set_enabled(enabled, game_path))
    })
}

/// Each option had channels of its own.
fn status_channel(option: LaunchOption) -> &'static str {
    match option {
        LaunchOption::OriginalHd => "arknights:hd-status",
        LaunchOption::Window => "arknights:window-status",
        LaunchOption::Mouse => "arknights:mouse-status",
    }
}

fn change_channel(option: LaunchOption) -> &'static str {
    match option {
        LaunchOption::OriginalHd => "arknights:set-original-hd",
        LaunchOption::Window => "arknights:set-resizable-window",
        LaunchOption::Mouse => "arknights:set-mouse-coalescing",
    }
}

/// `arknightsWindowStatus`, `arknightsMouseStatus` and `arknightsHDStatus`.
pub fn arknights_launch_option(option: LaunchOption) -> Result<LaunchOptionStatus> {
    operation_log::run(status_channel(option), (), || launch_option::status(option))
}

/// `arknightsSetResizableWindow`, `arknightsSetMouseCoalescing` and `arknightsSetOriginalHD`.
pub fn arknights_set_launch_option(option: LaunchOption, enabled: bool, game_path: &Path) -> Result<LaunchOptionStatus> {
    operation_log::run(change_channel(option), json!({ "enabled": enabled }), || {
        service::exclusive(|| launch_option::set_enabled(option, enabled, game_path))
    })
}

pub fn arknights_analyze(version: &ModName) -> Result<Analysis> {
    operation_log::run("arknights:analyze", version, || service::analyze(version))
}

pub fn arknights_create_copy(token: &str, selected: Option<&[String]>) -> Result<CreatedCopy> {
    operation_log::run("arknights:create-copy", (), || service::create_copy(token, selected))
}
