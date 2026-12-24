//! `runtime-paths.json`: where this manager runs and keeps things, for tools that look at it
//! from outside.

use std::path::PathBuf;

use chrono::{SecondsFormat, Utc};
use serde::Serialize;

use crate::support::{
    config::{self, Fields},
    json_store, paths,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    pid: u32,
    updated_at: String,
    executable: Option<PathBuf>,
    app_path: PathBuf,
    is_packaged: bool,
    user_data: PathBuf,
    config_path: PathBuf,
    data_root: PathBuf,
    active_game_id: Option<String>,
    games: Vec<Game>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Game {
    id: String,
    mod_folder_path: String,
    mod_loader_path: String,
}

pub fn write() {
    let config = config::current();
    let report = Report {
        pid: std::process::id(),
        updated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        executable: std::env::current_exe().ok(),
        app_path: paths::install_dir().to_path_buf(),
        is_packaged: paths::repository().is_none(),
        user_data: paths::profile_dir().to_path_buf(),
        config_path: config::file(),
        data_root: paths::data_root().to_path_buf(),
        active_game_id: config.active_game_id(),
        games: config
            .games()
            .iter()
            .map(|game| Game { id: game.id(), mod_folder_path: game.text("modFolderPath"), mod_loader_path: game.text("modLoaderPath") })
            .collect(),
    };
    if let Err(error) = json_store::write_pretty(&paths::profile_dir().join("runtime-paths.json"), &report) {
        log::warn!("runtime-paths.json was not written: {error:#}");
    }
}
