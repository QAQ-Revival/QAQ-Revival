//! Settings of the manager itself, its jobs, and what it opens outside.

pub use crate::support::{
    history::{Area, LogEntry, LogFilter, LogPage, RETENTION_CHOICES},
    i18n::LANGUAGE_CHANGED,
    jobs::{JOB_LINES, JOBS_CHANGED, Job, JobLines, JobProgress, JobStatus},
    logger::Level,
};
use serde::de::DeserializeOwned;

use crate::{
    characters::directories,
    games::settings as games,
    mods::loaders,
    net::qaqm,
    overlay,
    prelude::*,
    support::{
        dialogs::{self, FileFilter, PickOptions},
        i18n, logger,
    },
    system::{files, windows},
};

/// What the close button of the main window does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseBehavior {
    #[default]
    Ask,
    Minimize,
    Quit,
}

/// The shape of the pictures in the download list.
pub const IMAGE_RATIOS: [&str; 5] = ["4:3", "16:9", "16:10", "1:1", "3:4"];
/// The smallest and the largest size of a market card, in percent.
pub const CARD_SIZES: (u32, u32) = (80, 140);
pub const ZOOM: (f64, f64) = (0.7, 1.5);

/// Settings that belong to no game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub language: String,
    pub server_url: String,
    pub client_id: String,
    pub close_behavior: CloseBehavior,
    pub ui_zoom: f64,
    pub mod_market_card_size: u32,
    pub mod_download_image_ratio: String,
    /// 0 is normal; 1 and 2 drop effects, 3 also drops blur, wallpaper and the prewarmed overlay.
    pub compatibility_level: u8,
}

fn valid<T: DeserializeOwned + Default>(value: &Value) -> T {
    T::deserialize(value).unwrap_or_default()
}

/// Listen to [`CONFIG_CHANGED`](config::CONFIG_CHANGED) for changes.
pub fn get_config() -> Settings {
    let config = config::current();
    let or = |text: String, usual: &str| if text.trim().is_empty() { usual.to_owned() } else { text };
    Settings {
        language: or(config.text("language"), i18n::DEFAULT_LANGUAGE),
        server_url: or(config.text("serverUrl"), qaqm::DEFAULT_SERVER_URL),
        client_id: config.text("clientId"),
        close_behavior: valid(config.value("closeBehavior")),
        ui_zoom: zoom(config.number("uiZoom").unwrap_or(1.)),
        mod_market_card_size: card_size(config.number("modMarketCardSize").unwrap_or(100.)),
        mod_download_image_ratio: or(config.text("modDownloadImageRatio"), IMAGE_RATIOS[0]),
        compatibility_level: config::compatibility_level(),
    }
}

fn set(name: &str, value: impl Serialize) -> Result<()> {
    config::update(|config| {
        config.set(name, value);
        Ok(())
    })
}

pub fn i18n_get_language() -> String {
    i18n::language().to_owned()
}

/// Every window hears of it through [`LANGUAGE_CHANGED`].
pub fn i18n_set_language(language: &str) -> Result<()> {
    operation_log::observe("i18n:set-language", &json!({ "name": language }), || {
        set("language", language)?;
        i18n::set_language(language);
        Ok(())
    })
}

/// Saves the server's address and returns the form it was saved in. Developers may use the
/// retired direct addresses.
pub fn set_server_url(url: &str, developer: bool) -> Result<String> {
    operation_log::observe("set-server-url", &json!({ "source": url }), || {
        let normalized = if developer { qaqm::normalize_server_url(url) } else { qaqm::normalize_persisted_server_url(url) };
        let address = if normalized.is_empty() { qaqm::DEFAULT_SERVER_URL.to_owned() } else { normalized };
        set("serverUrl", &address)?;
        Ok(address)
    })
}

fn zoom(value: f64) -> f64 {
    if value.is_finite() && value != 0. { value.clamp(ZOOM.0, ZOOM.1) } else { 1. }
}

pub fn set_ui_zoom(value: f64) -> Result<f64> {
    let value = zoom(value);
    operation_log::run("set-ui-zoom", value, || set("uiZoom", value).map(|()| value))
}

fn card_size(percent: f64) -> u32 {
    if percent.is_finite() { percent.round().clamp(CARD_SIZES.0.into(), CARD_SIZES.1.into()) as u32 } else { 100 }
}

pub fn set_mod_market_card_size(percent: u32) -> Result<u32> {
    let percent = card_size(percent.into());
    operation_log::run("set-mod-market-card-size", percent, || set("modMarketCardSize", percent).map(|()| percent))
}

pub fn set_mod_download_image_ratio(ratio: &str) -> Result<()> {
    operation_log::run("set-mod-download-image-ratio", ratio, || {
        ensure!(IMAGE_RATIOS.contains(&ratio), t!("backend.ipc.settings.unsupportedCoverRatio"));
        set("modDownloadImageRatio", ratio)
    })
}

pub fn set_close_behavior(behavior: CloseBehavior) -> Result<()> {
    operation_log::run("set-close-behavior", behavior, || set("closeBehavior", behavior))
}

/// Saves how much the interface leaves out. True when the program has to start again.
pub fn set_compatibility_level(level: u8) -> Result<bool> {
    operation_log::observe("set-compatibility-mode", &json!({ "mode": level }), || {
        let (before, after) = (config::compatibility_level(), level.min(3));
        config::update(|config| {
            config.set("compatibilityLevel", after);
            config.set("compatibilityMode", after > 0);
            Ok(())
        })?;
        overlay::window::reset();
        Ok(before >= 3 || after >= 3)
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInfo {
    pub app_name: String,
    pub app_version: String,
    /// The manager runs as administrator.
    pub elevated: bool,
    /// Installed, not started from the build folder.
    pub is_packaged: bool,
    pub user_data_path: PathBuf,
    pub config_path: PathBuf,
    pub executable: PathBuf,
}

pub fn get_runtime_info() -> RuntimeInfo {
    RuntimeInfo {
        app_name: crate::APP_NAME.into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        elevated: windows::is_process_elevated(),
        is_packaged: paths::repository().is_none(),
        user_data_path: paths::profile_dir().to_path_buf(),
        config_path: config::file(),
        executable: std::env::current_exe().unwrap_or_default(),
    }
}

/// Opens a page in the browser.
pub fn open_external_url(url: &str) -> Result<()> {
    operation_log::observe("open-external-url", &json!({ "path": url }), || files::open_url(url))
}

/// Opens a folder, or shows a file selected in its folder.
pub fn open_path_in_explorer(path: &Path) -> Result<()> {
    operation_log::observe("open-path-in-explorer", &json!({ "path": path }), || {
        ensure!(!path.as_os_str().is_empty(), t!("backend.ipc.shell.emptyPath"));
        if path.is_file() { files::reveal(path) } else { files::open_path(path) }
    })
}

/// Opens a character's folder and counts the visit.
pub fn open_character_folder(character_name: &str) -> Result<()> {
    operation_log::observe("open-character-folder", &json!({ "characterName": character_name }), || {
        let game_id = games::active_game_id();
        let folder = directories::resolve_character_path(character_name, &game_id).filter(|folder| folder.exists());
        files::open_path(&folder.context(t!("backend.ipc.shell.folderNotFound"))?)?;
        directories::track_character_usage(character_name, &game_id)?;
        Ok(())
    })
}

/// Opens a Mod's folder, in whichever loader it is and whether it is enabled or not.
pub fn open_mod_folder(character_name: &str, mod_name: &str) -> Result<()> {
    operation_log::observe("open-mod-folder", &json!({ "characterName": character_name, "modName": mod_name }), || {
        let game_id = games::active_game_id();
        let character = directories::resolve_character_path(character_name, &game_id);
        if let Some(route) = loaders::route(&game_id, character_name, mod_name, character.as_deref()) {
            return files::open_path(&route.item.path);
        }
        let character = character.context(t!("backend.ipc.shell.folderNotFound"))?;
        directories::track_character_usage(character_name, &game_id)?;
        let folder = [mod_name.to_owned(), format!("DISABLED_{mod_name}")]
            .iter()
            .map(|name| directories::mod_folder_path(&character, name, &game_id))
            .find(|folder| folder.exists());
        files::open_path(&folder.context(t!("backend.ipc.shell.folderNotFound"))?)
    })
}

pub fn jobs_list() -> Vec<Job> {
    jobs::list()
}

pub fn jobs_log(id: &str) -> JobLines {
    jobs::log(id)
}

/// False when the job cannot be stopped any more.
pub fn jobs_cancel(id: &str) -> bool {
    jobs::cancel(id)
}

pub fn jobs_remove(id: &str) -> bool {
    jobs::remove(id)
}

pub fn jobs_clear() -> usize {
    jobs::clear()
}


/// A page of the log, newest first.
pub fn manager_logs(filter: &LogFilter) -> Result<LogPage> {
    logger::history().list(filter)
}

/// Keeps the log for one of [`RETENTION_CHOICES`] and drops what is older.
pub fn manager_log_retention(days: u32) -> Result<u32> {
    let days = logger::history().set_retention(days)?;
    logger::event(Area::Settings, Level::Info, t!("settings.logs.retention"), json!({ "days": days }));
    Ok(days)
}

pub fn clear_manager_logs() -> Result<()> {
    logger::history().clear()
}

/// Asks for a file and writes every matching entry to it. Returns how many there were, or
/// nothing when the dialog was closed.
pub fn export_manager_logs(filter: &LogFilter) -> Result<Option<usize>> {
    let name = format!("{}-{}.txt", crate::APP_NAME, chrono::Utc::now().format("%Y-%m-%d"));
    let file = dialogs::save_file(&PickOptions {
        default_path: Some(windows::downloads_folder().join(name)),
        filters: vec![FileFilter { name: "Text".into(), extensions: vec!["txt".into()] }],
        ..Default::default()
    });
    file.map(|file| logger::history().export(filter, &file)).transpose()
}

/// Notes in the log which archives the user left out of an import.
pub fn note_skipped_archives(files: &[PathBuf]) {
    for file in files {
        let name = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy();
        logger::event(Area::Import, Level::Warn, format!("{} · {name}", t!("settings.logs.skipped")), json!({ "file": file }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::testing;

    #[test]
    fn settings_are_kept_within_their_limits() {
        let _lock = testing::exclusive();
        assert_eq!(set_ui_zoom(9.).unwrap(), 1.5);
        assert_eq!(set_ui_zoom(f64::NAN).unwrap(), 1.);
        assert_eq!(set_mod_market_card_size(20).unwrap(), 80);
        assert!(set_mod_download_image_ratio("2:1").is_err());
        set_close_behavior(CloseBehavior::Minimize).unwrap();
        assert_eq!(set_server_url("http://129.211.14.231:3000", false).unwrap(), qaqm::DEFAULT_SERVER_URL);
        let settings = get_config();
        assert_eq!((settings.ui_zoom, settings.mod_market_card_size, settings.close_behavior), (1., 80, CloseBehavior::Minimize));
        assert_eq!(settings.mod_download_image_ratio, "4:3");
        assert_eq!(config::read(|config| config.value("closeBehavior").clone()), json!("minimize"));
        set_close_behavior(CloseBehavior::Ask).unwrap();
    }
}
