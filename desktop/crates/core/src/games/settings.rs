//! The configured games: which one is active, where each one's Mods and program are, and changing that.

use std::collections::BTreeMap;

use super::definitions::{LaunchMode, LoaderDefinition};
use crate::{install::mi_forks::RuntimeBackend, prelude::*};

/// Sent after any change to the games or the selection.
pub static GAMES_CHANGED: Topic<GamesChanged> = Topic::new();

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamesChanged {
    pub active_game_id: Option<String>,
    pub active_game: Option<GameInfo>,
    pub games: Vec<GameInfo>,
}

/// A game as the pages show it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameInfo {
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub description: String,
    /// The program that starts the game.
    pub game_path: String,
    pub official_launcher_path: String,
    /// The Pak loader the user picked, empty for the one that was found.
    pub pak_loader_path: String,
    /// The folder the settings page edits. The Mods in use may be elsewhere, see [`mods_path`].
    pub mod_folder_path: String,
    pub launch_mode: LaunchMode,
    pub launch_args: String,
    pub market_game_id: String,
    pub is_built_in: bool,
    pub hidden: bool,
    /// Set the game's own settings Mods depend on before a start.
    pub adjust_game_settings: bool,
    pub wuwa_dx12_enabled: bool,
    pub genshin_preflight_enabled: bool,
    pub primary_loader: Option<String>,
    pub mod_loaders: Vec<ModLoaderInfo>,
    pub mod_loader_label: String,
    pub executable_hint: String,
    /// Endfield's runtime in the EFMI folder.
    pub efmi_backend: Option<RuntimeBackend>,
    /// The icon and the pictures that stand in for it, all on the network.
    pub icon_urls: Vec<String>,
}

/// A loader as `mods::loaders::describe` lists it. One entry means there is nothing to tell apart.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModLoaderInfo {
    pub id: String,
    pub label: String,
    /// It is the current primary loader.
    pub primary: bool,
    pub switchable: bool,
    pub enabled: bool,
}

/// Where a game is. Empty fields of the configuration are `None`.
#[derive(Clone, Debug, Default)]
pub struct GamePaths {
    /// The Mods of the current primary loader. Every Mod feature follows this.
    pub mods: Option<PathBuf>,
    /// The folder of the primary loader without a `data_root`, which the settings page edits.
    pub folder_mods: Option<PathBuf>,
    pub game: Option<PathBuf>,
}

/// The Mods folder found for a folder the user picked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsFolder {
    pub path: PathBuf,
    pub original_path: PathBuf,
    /// It is another folder than the one picked.
    pub adjusted: bool,
    pub label: String,
}

/// Reads the games once at start, completes their configuration and selects one.
pub fn initialize() -> Result<()> {
    todo!()
}

/// Adds built-in games that are missing and repairs the fields of the others.
pub fn ensure_built_in_games_configured() -> Result<()> {
    todo!()
}

/// The active game's id, `endfield` before one was chosen.
pub fn active_game_id() -> String {
    config::read(|config| {
        config.active_game().map(|game| game.id()).or_else(|| config.active_game_id()).unwrap_or_else(|| "endfield".into())
    })
}

pub fn active_game() -> Option<GameConfig> {
    config::read(Config::active_game)
}

pub fn game(game_id: &str) -> Option<GameConfig> {
    config::read(|config| config.game(game_id.trim()))
}

/// The game a settings page works on: the one given, or the active one.
pub fn settings_game(game_id: Option<&str>) -> Result<GameConfig> {
    match game_id {
        Some(game_id) => game(game_id),
        None => active_game(),
    }
    .ok_or_else(|| Error::msg(t!("backend.games.settings.gameConfigMissing")))
}

/// The primary loader in use, also for a game without a configuration.
pub fn primary_loader(game_id: &str) -> Option<&'static LoaderDefinition> {
    let picked = game(game_id).map(|game| game.text("primaryLoader")).unwrap_or_default();
    super::definitions::primary_loader_named(game_id, &picked)
}

/// Changes one game, saves and tells the pages.
pub fn update_game(_game_id: &str, _change: impl FnOnce(&mut GameConfig)) -> Result<GameConfig> {
    todo!()
}

pub fn notify_games_changed() {
    todo!()
}

/// A game with everything the pages show of it.
pub fn game_info(_game: &GameConfig) -> GameInfo {
    todo!()
}

pub fn game_paths(_game_id: &str) -> GamePaths {
    todo!()
}

/// The Mods folder of the current primary loader.
pub fn mods_path(game_id: &str) -> Option<PathBuf> {
    game_paths(game_id).mods
}

/// The code of the error of a game without a Mods folder.
pub const MODS_PATH_NOT_SET: &str = "MODS_PATH_NOT_SET";
/// The code of the error of a Mods folder that is gone.
pub const MODS_PATH_NOT_FOUND: &str = "MODS_PATH_NOT_FOUND";

/// The Mods folder, or an error that says it is not configured.
pub fn configured_mods_path(game_id: &str) -> Result<PathBuf> {
    mods_path(game_id).ok_or_else(|| coded(MODS_PATH_NOT_SET, t!("backend.games.settings.modsPathNotConfigured")))
}

/// The Mods folder, or an error that says it is not configured or not there.
pub fn existing_mods_path(game_id: &str) -> Result<PathBuf> {
    let folder = configured_mods_path(game_id)?;
    if !folder.exists() {
        return Err(coded(MODS_PATH_NOT_FOUND, t!("backend.games.settings.modsPathMissing")));
    }
    Ok(folder)
}

/// The Mods folder that belongs to a folder the user picked: itself, one around it or one inside it.
pub fn resolve_mods_folder(_selected: &Path, _game_id: &str) -> Result<ModsFolder> {
    todo!()
}

/// What the market calls a game.
pub fn market_game_id(game_id: &str) -> String {
    let game_id = game_id.trim();
    if game_id.is_empty() {
        return super::definitions::ENDFIELD.into();
    }
    game(game_id)
        .map(|game| game.text("marketGameId"))
        .filter(|id| !id.is_empty())
        .or_else(|| super::definitions::builtin_game(game_id).map(|game| game.market_game_id.to_owned()))
        .unwrap_or_else(|| game_id.to_owned())
}

/// The order the user gave the characters of a game, by display name.
pub fn character_order(game_id: &str) -> Vec<String> {
    config::read(|config| {
        let by_game: BTreeMap<String, Value> = config.get("characterOrdersByGame");
        match by_game.get(game_id) {
            Some(Value::Array(order)) => order.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
            _ if game_id == super::definitions::ENDFIELD => config.get("characterOrder"),
            _ => Vec::new(),
        }
    })
}

pub fn set_character_order(_game_id: &str, _order: &[String]) -> Result<()> {
    todo!()
}

/// When a Mod came into the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AddedAt {
    /// Milliseconds since 1970.
    pub ms: i64,
}

impl AddedAt {
    pub fn iso(self) -> String {
        chrono::DateTime::from_timestamp_millis(self.ms)
            .unwrap_or_default()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }
}

/// The times Mods were added, `modAddedAt` of the configuration. A Mod without one gets the time its folder was
/// made; [`save`](Self::save) keeps what was added that way.
pub struct AddedTimes {
    _scope: String,
}

impl AddedTimes {
    pub fn open(_game_id: &str) -> Self {
        todo!()
    }

    pub fn get(&mut self, _character: &str, _mod_name: &str, _folder: &Path) -> AddedAt {
        todo!()
    }

    /// Writes the configuration when a time was added.
    pub fn save(self) -> Result<()> {
        todo!()
    }
}
