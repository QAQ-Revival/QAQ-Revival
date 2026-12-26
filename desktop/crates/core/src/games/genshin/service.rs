//! What the settings pages do with the check and the anti-error session.

use std::fs;

use super::{
    GAME_ID,
    anticrash::{self, AntiCrashChange, AntiCrashReport, AntiCrashSettings, Cleanup},
    diagnostics::{self, CheckReport},
};
use crate::{
    dialogs::{self, FileFilter, PickOptions},
    games::settings,
    prelude::*,
};

/// A change of the check's settings. Fields left out stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckSettingsChange {
    pub preflight_enabled: Option<bool>,
    pub launch_args: Option<String>,
}

macro_rules! text {
    ($name:literal) => {
        t!(concat!("backend.games.genshinServices.", $name))
    };
}

fn single_line(text: &str) -> bool {
    !text.contains(['\0', '\r', '\n'])
}

/// Changes the game's configuration. Why saving failed is only of use in the log.
fn update(change: impl FnOnce(&mut GameConfig)) -> Result<()> {
    settings::settings_game(Some(GAME_ID))?;
    settings::update_game(GAME_ID, change).map(drop).map_err(|error| {
        error!("[Genshin] settings: {error:#}");
        Error::msg(text!("saveSettingsFailed"))
    })
}

pub fn check_environment() -> Result<CheckReport> {
    diagnostics::check(&settings::settings_game(Some(GAME_ID))?, true)
}

pub fn update_check_settings(change: CheckSettingsChange) -> Result<CheckReport> {
    let CheckSettingsChange { preflight_enabled, launch_args } = change;
    let fits = |text: &String| text.encode_utf16().count() <= 2048 && single_line(text);
    let valid = (preflight_enabled.is_some() || launch_args.is_some()) && launch_args.as_ref().is_none_or(fits);
    ensure!(valid, text!("invalidCheckSettings"));
    update(|game| {
        if let Some(enabled) = preflight_enabled {
            game.set("genshinPreflightEnabled", enabled);
        }
        if let Some(text) = launch_args {
            game.set("launchArgs", text.trim());
        }
    })?;
    Ok(CheckReport { message: Some(text!("checkSettingsSaved")), ..check_environment()? })
}

fn has_extension(file: &Path, extension: &str) -> bool {
    file.extension().is_some_and(|found| found.eq_ignore_ascii_case(extension))
}

pub fn export_check() -> Result<Option<PathBuf>> {
    let report = diagnostics::export(&check_environment()?)?;
    let picked = dialogs::save_file(&PickOptions {
        title: text!("exportCheckTitle"),
        default_path: Some("genshin-compatibility.json".into()),
        filters: vec![FileFilter { name: text!("reportFilter"), extensions: vec!["json".into()] }],
    });
    let Some(file) = picked else { return Ok(None) };
    ensure!(file.is_absolute() && has_extension(&file, "json"), text!("jsonReportRequired"));
    fs::write(&file, report)?;
    Ok(Some(file))
}

pub fn update_anti_crash(change: AntiCrashChange) -> Result<AntiCrashReport> {
    let path = change.custom_dll_path.as_ref().map(|path| path.to_string_lossy().into_owned());
    let usable = |path: &String| {
        let file = Path::new(path);
        path.is_empty()
            || file.is_absolute() && has_extension(file, "dll") && path.encode_utf16().count() <= 1024 && single_line(path)
    };
    ensure!(change != AntiCrashChange::default() && path.as_ref().is_none_or(usable), text!("invalidAntiCrashSettings"));
    update(|game| {
        let saved = AntiCrashSettings::of(game);
        let path = path.as_deref().unwrap_or_else(|| anticrash::chosen_dll(game)).trim();
        let settings = AntiCrashSettings {
            twin: change.twin.unwrap_or(saved.twin),
            manual_start: change.manual_start.unwrap_or(saved.manual_start),
            inject_mode: change.inject_mode.unwrap_or(saved.inject_mode),
            network_block: change.network_block.unwrap_or(saved.network_block),
            original_dll: change.original_dll.unwrap_or(saved.original_dll),
            custom_dll: change.custom_dll.unwrap_or(saved.custom_dll) && !path.is_empty(),
        };
        let next = anticrash::saved_settings(&settings, path);
        game.set("genshinAntiError", next);
    })?;
    Ok(AntiCrashReport { message: Some(text!("antiCrashSettingsSaved")), ..anticrash::get()? })
}

pub fn clean_up_session() -> Cleanup {
    anticrash::cleanup(false, false)
}

pub fn select_custom_dll() -> Result<Option<PathBuf>> {
    let picked = dialogs::pick_file(&PickOptions {
        title: text!("selectCustomDll"),
        default_path: None,
        filters: vec![FileFilter { name: text!("graphicsLibraryFilter"), extensions: vec!["dll".into()] }],
    });
    ensure!(picked.as_ref().is_none_or(|file| has_extension(file, "dll")), text!("dllRequired"));
    Ok(picked)
}
