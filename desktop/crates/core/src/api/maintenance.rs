//! Looking after the installation: software updates, random program names, logs, caches,
//! diagnostics, texture memory, and the files settings are exported to.

use std::fs;

use chrono::Local;

use crate::{
    dialogs::{self, FileFilter, PickOptions},
    games::settings::{active_game, active_game_id},
    json_store,
    prelude::*,
    presets::service::{PRESETS_CHANGED, load_presets, normalize_preset_scope, save_presets},
    runtime::{random_executable, software_updates},
    support::{logger, operation_log::observe},
    system::{cache_buckets, capability_query, diagnostics, files},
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
    support::history::{Area, Level, LogEntry, LogFilter, LogPage, RETENTION_CHOICES},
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
    files::open_url(&software_updates::release_url()?)
}

/// Closes the notice of a version.
pub fn software_update_dismiss(version: &str) -> Result<UpdateState> {
    software_updates::dismiss(version)
}

pub fn random_launch_settings() -> RandomLaunch {
    config::read(random_executable::settings)
}

/// Applies from the next start.
pub fn update_random_launch_settings(settings: RandomLaunch) -> Result<()> {
    observe("settings:update-random-launch", &json!({ "enabled": settings.manager }), || {
        config::update(|config| {
            let mut saved: Map<String, Value> = config.get("randomLaunch");
            saved.insert("manager".into(), settings.manager.into());
            config.set("randomLaunch", saved);
            Ok(())
        })
    })
}

/// A hundred entries of the manager's log that match, newest first.
pub fn manager_logs(filter: &LogFilter) -> Result<LogPage> {
    logger::history().list(filter)
}

/// Records archives an import left out because the user did not give their password.
pub fn note_skipped_archives(files: &[PathBuf]) {
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        logger::event(Area::Import, Level::Warn, format!("{} · {name}", t!("settings.logs.skipped")), json!({ "file": file }));
    }
}

/// Keeps logs for one of [`RETENTION_CHOICES`] days, 0 for ever, and drops older ones.
pub fn manager_log_retention(days: u32) -> Result<u32> {
    let days = logger::history().set_retention(days)?;
    logger::event(Area::Settings, Level::Info, t!("settings.logs.retention"), json!({ "days": days }));
    Ok(days)
}

pub fn clear_manager_logs() -> Result<()> {
    logger::history().clear()
}

/// Asks for a file and writes the matching entries into it. Returns how many, nothing when the
/// dialog was closed.
pub fn export_manager_logs(filter: &LogFilter) -> Result<Option<usize>> {
    let name = format!("QAQR-{}.txt", Local::now().format("%Y-%m-%d"));
    let Some(file) = save_as(String::new(), paths::downloads_dir().join(name), "Text", "txt") else { return Ok(None) };
    logger::history().export(filter, &file).map(Some)
}

fn filter(name: &str, extension: &str) -> Vec<FileFilter> {
    vec![FileFilter { name: name.into(), extensions: vec![extension.into()] }]
}

fn save_as(title: String, path: PathBuf, name: &str, extension: &str) -> Option<PathBuf> {
    dialogs::save_file(&PickOptions { title, default_path: Some(path), filters: filter(name, extension) })
}

fn open_json(title: String) -> Option<PathBuf> {
    dialogs::pick_file(&PickOptions { title, filters: filter("JSON", "json"), ..Default::default() })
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

/// An appearance is a few colours and numbers, so anything longer is another file.
const APPEARANCE_FILE_LIMIT: u64 = 16 * 1024;

/// Asks for a file and writes an appearance into it. Nothing when the dialog was closed.
pub fn appearance_export(text: &str) -> Result<Option<PathBuf>> {
    ensure!(text.len() as u64 <= APPEARANCE_FILE_LIMIT, t!("backend.ipc.settings.appearanceFileTooLarge"));
    let title = t!("backend.ipc.settings.exportAppearance");
    let Some(file) = save_as(title, "QAQ-Revival-appearance.json".into(), "JSON", "json") else { return Ok(None) };
    fs::write(&file, text).with_context(|| file.display().to_string())?;
    Ok(Some(file))
}

/// Asks for an appearance file and returns its text, which the caller validates.
pub fn appearance_import() -> Result<Option<String>> {
    let Some(file) = open_json(t!("backend.ipc.settings.importAppearance")) else { return Ok(None) };
    observe("appearance:import", &json!({ "path": file }), || {
        ensure!(fs::metadata(&file)?.len() <= APPEARANCE_FILE_LIMIT, t!("backend.ipc.settings.appearanceFileTooLarge"));
        Ok(Some(json_store::read_text(&file)?))
    })
}

/// Exports the presets of the current game. Nothing when the dialog was closed.
pub fn config_export() -> Result<Option<PathBuf>> {
    let game_id = active_game_id();
    let now = Local::now();
    let name = format!("QAQ-Revival_presets_{game_id}_{}.json", now.format("%Y-%m-%d"));
    let Some(file) = save_as(t!("backend.ipc.settings.exportPresets"), name.into(), "JSON", "json") else { return Ok(None) };
    observe("config:export", &json!({ "path": file }), || {
        let data = json!({
            "version": software_updates::VERSION,
            "exportedAt": now.to_utc().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "gameId": game_id,
            "gameName": active_game().map(|game| game.text("name")).unwrap_or_default(),
            "presets": load_presets(&game_id),
        });
        json_store::write_pretty(&file, &data)?;
        Ok(Some(file.clone()))
    })
}

/// The presets for `game_id` in an exported file, or those of the game the file is from.
fn exported_presets<'a>(data: &'a Value, game_id: &str) -> &'a Value {
    let presets = &data["presets"];
    let Some(by_game) = presets["presetsByGame"].as_object() else { return presets };
    let exported = data["gameId"].as_str().unwrap_or_default();
    by_game.get(game_id).or_else(|| by_game.get(exported)).or_else(|| by_game.values().next()).unwrap_or(&Value::Null)
}

/// Adds the presets of a file to those of the current game. Returns how many were new, nothing
/// when the dialog was closed.
pub fn config_import() -> Result<Option<usize>> {
    let Some(file) = open_json(t!("backend.ipc.settings.importPresets")) else { return Ok(None) };
    observe("config:import", &json!({ "path": file }), || {
        let data: Value = json_store::read(&file)?;
        ensure!(data["presets"].is_object(), t!("backend.ipc.settings.invalidPresetFile"));
        let game_id = active_game_id();
        let mut scope = load_presets(&game_id);
        let mut added = normalize_preset_scope(exported_presets(&data, &game_id), &game_id).presets;
        added.retain(|preset| scope.presets.iter().all(|known| known.id != preset.id));
        let count = added.len();
        scope.presets.extend(added);
        save_presets(&scope, &game_id)?;
        PRESETS_CHANGED.emit(());
        Ok(Some(count))
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::testing;

    #[test]
    fn an_exported_file_offers_the_presets_of_the_game_in_use() {
        let of = |data: Value| exported_presets(&data, "zzz")["id"].clone();
        assert_eq!(of(json!({ "gameId": "endfield", "presets": { "id": 1 } })), 1);
        let by_game = |games: Value| of(json!({ "gameId": "endfield", "presets": { "presetsByGame": games } }));
        assert_eq!(by_game(json!({ "a": { "id": 1 }, "endfield": { "id": 2 }, "zzz": { "id": 3 } })), 3);
        assert_eq!(by_game(json!({ "a": { "id": 1 }, "endfield": { "id": 2 } })), 2);
        assert_eq!(by_game(json!({ "a": { "id": 1 }, "b": { "id": 2 } })), 1);
        assert_eq!(by_game(json!({})), Value::Null);
    }

    #[test]
    fn the_random_name_setting_leaves_other_fields_alone() {
        let _exclusive = testing::exclusive();
        config::update(|config| {
            config.set("randomLaunch", json!({ "xxmi": false }));
            Ok(())
        })
        .unwrap();
        assert!(random_launch_settings().manager);
        update_random_launch_settings(RandomLaunch { manager: false }).unwrap();
        assert!(!random_launch_settings().manager);
        assert_eq!(config::read(|config| config.value("randomLaunch").clone()), json!({ "xxmi": false, "manager": false }));
        update_random_launch_settings(RandomLaunch::default()).unwrap();
    }
}
