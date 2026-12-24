//! Looking after the installation: software updates, random program names, logs, caches,
//! diagnostics, texture memory, and the files settings are exported to.

use crate::{
    prelude::*,
    runtime::{random_executable, software_updates},
    system::{cache_buckets, capability_query, diagnostics},
    textures::library,
};

pub use crate::{
    runtime::{
        random_executable::RandomLaunch,
        software_updates::{
            InstallAction, InstallPhase, InstallProblem, InstallResult, InstallStatus, InstallerState, LocalSummary,
            Release, SOFTWARE_UPDATE_CHANGED, UpdateState, UpdateSummary,
        },
    },
    system::{
        cache_buckets::{CacheBlocked, CacheBucket, CacheCleaned, CacheKind},
        capability_query::{
            CapabilityMatrix, CapabilityRow, CapabilityState, CoreChannel, CoreInfo, GameCapabilities, LoaderCard,
            PackageInfo, PackageOrigin, PackageStatus,
        },
        diagnostic_capabilities::Requirement,
        diagnostics::ExportedDiagnostics,
    },
    textures::{
        gpu_memory::GpuMemory,
        library::{TEXTURES_PROGRESS, TextureProgress, TextureReport},
        optimize::{ConverterStatus, Restored, RunStatus, RunSummary},
        scan::{
            CharacterUse, Flag, ModUse, Outcome, Plan, Problems, Reason, Scope, Steps, Texture, TextureKind, Totals,
        },
    },
};

/// The state of software updates. After an update the first call confirms that the new version
/// started, so only the main window may ask.
pub fn software_update_state() -> UpdateState {
    software_updates::state()
}

/// Looks for updates every `interval_days` calendar days, or not at all. 1 to 365 days.
pub fn software_update_configure(enabled: bool, interval_days: u32) -> Result<UpdateState> {
    software_updates::configure(enabled, interval_days)
}

/// Looks for a release now. Why a look failed is in the state.
pub fn software_update_check() -> Result<UpdateState> {
    software_updates::check()
}

/// Downloads, previews, schedules, cancels or restores. Returns when that step is done; the state
/// says what went wrong. `Cancel` may be sent meanwhile.
pub fn software_update_action(action: InstallAction) -> Result<UpdateState> {
    software_updates::action(action)
}

/// Opens the page of the release found.
pub fn software_update_open_release() -> Result<()> {
    todo!()
}

/// Closes the notice of a version.
pub fn software_update_dismiss(version: &str) -> Result<UpdateState> {
    software_updates::dismiss(version)
}

pub fn random_launch_settings() -> RandomLaunch {
    config::read(random_executable::settings)
}

/// A change of `manager` applies from the next start.
pub fn update_random_launch_settings(_settings: RandomLaunch) -> Result<()> {
    todo!()
}

/// Asks where to save the diagnostic package and writes it. Nothing when the dialog was closed.
pub fn maintenance_export_diagnostics() -> Result<Option<ExportedDiagnostics>> {
    diagnostics::export()
}

/// What can be cleaned. Reads the disk.
pub fn maintenance_list_caches() -> Vec<CacheBucket> {
    cache_buckets::list()
}

pub fn maintenance_clear_cache(kind: CacheKind) -> Result<CacheCleaned> {
    cache_buckets::clean(kind)
}

/// What the installed loaders can do. At most two minutes old unless `refresh`.
pub fn game_loader_capabilities(refresh: bool) -> Result<std::sync::Arc<CapabilityMatrix>> {
    capability_query::read(refresh)
}

/// Asks for a file and writes an appearance into it. Nothing when the dialog was closed.
pub fn appearance_export(_text: &str) -> Result<Option<PathBuf>> {
    todo!()
}

/// Asks for an appearance file and returns its text, which the caller validates.
pub fn appearance_import() -> Result<Option<String>> {
    todo!()
}

/// Exports the presets. Nothing when the dialog was closed.
pub fn config_export() -> Result<Option<PathBuf>> {
    todo!()
}

/// Adds the presets of a file to those of the current game. Returns how many were new, nothing
/// when the dialog was closed.
pub fn config_import() -> Result<Option<usize>> {
    todo!()
}

/// Reads the textures of a game's Mods. The page's other calls refer to the last scan.
pub fn textures_scan(game_id: &str, scope: Scope) -> Result<TextureReport> {
    library::scan(game_id, scope)
}

/// Converts textures of the last scan and returns the run with all runs kept.
pub fn textures_optimize(game_id: &str, paths: &[PathBuf], steps: Steps) -> Result<(RunSummary, Vec<RunSummary>)> {
    library::optimize(game_id, paths, steps)
}

/// False when nothing was running.
pub fn textures_cancel() -> bool {
    library::cancel()
}

pub fn textures_restore(game_id: &str, run_id: &str) -> Result<(Restored, Vec<RunSummary>)> {
    library::restore(game_id, run_id)
}

pub fn textures_discard(game_id: &str, run_id: &str) -> Result<Vec<RunSummary>> {
    library::discard(game_id, run_id)
}
