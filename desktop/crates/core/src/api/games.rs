//! The games: their settings, finding and starting them, and the loaders and tools of the ones without a page of
//! their own.

use crate::{
    games::{loader_hotkeys, settings},
    prelude::*,
};

pub use crate::games::{
    definitions::LaunchMode,
    launch::{LaunchRequest, LaunchResult},
    loader_hotkeys::{Chord, HotkeyGroup, HotkeyLoader, HotkeyRow, LoaderHotkeys},
    pak::{Check, PakClient, PakLoader, PakMods, PakSession, PakStatus},
    promilia::{ApmiPaths, ApmiStatus, ComponentVersion},
    settings::{GAMES_CHANGED, GameInfo, GamesChanged, ModLoaderInfo, ModsFolder},
    steam::{
        ChannelId, LaunchMethod, SteamAutomation, SteamBridgeChange, SteamBridgeOptions, SteamBridgeStatus,
        SteamGameStatus,
    },
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameList {
    pub games: Vec<GameInfo>,
    pub active_game_id: Option<String>,
}

/// The games that are not hidden, or all of them.
pub fn game_list(with_hidden: bool) -> Result<GameList> {
    settings::ensure_built_in_games_configured()?;
    let GamesChanged { mut games, active_game_id, .. } = settings::games_changed();
    games.retain(|game| with_hidden || !game.hidden);
    Ok(GameList { games, active_game_id })
}

/// A game as its settings page shows it: `mod_folder_path` is the folder the page edits, and a launcher that was
/// found stands in for one that was not picked. `None` is the active game.
pub fn game_get_settings(_game_id: Option<&str>) -> Result<GameInfo> {
    todo!()
}

/// A game to add that is not built in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewGame {
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub description: String,
    pub game_path: String,
    pub official_launcher_path: String,
    pub mod_folder_path: String,
    pub launch_mode: LaunchMode,
    pub launch_args: String,
    pub icon: String,
    pub market_game_id: String,
}

pub fn game_add(_game: &NewGame) -> Result<GameInfo> {
    todo!()
}

/// Changes to a game. Fields left out stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameUpdate {
    pub name: Option<String>,
    pub game_path: Option<String>,
    pub official_launcher_path: Option<String>,
    pub mod_folder_path: Option<String>,
    pub launch_mode: Option<LaunchMode>,
    pub launch_args: Option<String>,
    pub adjust_game_settings: Option<bool>,
    pub icon: Option<String>,
}

pub fn game_update(_game_id: &str, _update: &GameUpdate) -> Result<GameInfo> {
    todo!()
}

/// Removes a game that is not built in.
pub fn game_delete(_game_id: &str) -> Result<()> {
    todo!()
}

/// Makes a game the active one.
pub fn game_switch(game_id: &str) -> Result<GameInfo> {
    let game = settings::switch(game_id)?;
    Ok(settings::game_info(&game))
}

/// Hides a game or shows it again, and returns the active one. When the active game is hidden, `next_game_id`
/// becomes active, or the first visible one.
pub fn game_set_hidden(_game_id: &str, _hidden: bool, _next_game_id: Option<&str>) -> Result<String> {
    todo!()
}

/// Lets the user pick a folder. With `mods_of` the Mods folder that belongs to it is looked for. Nothing when canceled.
pub fn game_select_folder(_title: Option<&str>, _mods_of: Option<&str>) -> Result<Option<ModsFolder>> {
    todo!()
}

/// Lets the user pick a program. Nothing when canceled.
pub fn game_select_exe(_title: Option<&str>) -> Option<PathBuf> {
    todo!()
}

/// What picking a Mods folder did with folders in an older arrangement.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SelectedModsFolder {
    pub folder: PathBuf,
    /// It is another folder than the one picked.
    pub adjusted: bool,
    pub label: String,
    /// The user left older folders to be sorted later.
    pub deferred: bool,
}

/// Lets the user pick the Mods folder of a game and saves it. Nothing when canceled.
pub fn select_mods_folder(_game_id: Option<&str>) -> Result<Option<SelectedModsFolder>> {
    todo!()
}

/// Lets the user pick the game's program and saves it. Nothing when canceled.
pub fn select_game_path(_game_id: Option<&str>) -> Result<Option<PathBuf>> {
    todo!()
}

/// Lets the user pick the publisher's launcher and saves it. Nothing when canceled.
pub fn select_official_launcher_path(_game_id: Option<&str>) -> Result<Option<PathBuf>> {
    todo!()
}

/// Looks for the game and its Mods, saves what was missing and returns what to say about it.
pub fn auto_detect_paths(_game_id: Option<&str>) -> Result<String> {
    todo!()
}

/// Starts the active game. `game_id` is the one the page showed.
pub fn launch_game(request: LaunchRequest, game_id: Option<&str>) -> Result<LaunchResult> {
    crate::games::launch::launch(request, game_id)
}

/// Switches one of several loaders of a game on or off.
pub fn game_set_loader_enabled(_game_id: &str, _loader_id: &str, _enabled: bool) -> Result<()> {
    todo!()
}

pub fn game_hotkeys(_game_id: Option<&str>, _loader: HotkeyLoader) -> Result<LoaderHotkeys> {
    todo!()
}

/// Binds a key of a loader, or restores its own one.
pub fn game_set_hotkey(
    _game_id: Option<&str>,
    _loader: HotkeyLoader,
    _id: &str,
    _chord: Option<&Chord>,
) -> Result<LoaderHotkeys> {
    let _ = loader_hotkeys::set;
    todo!()
}

pub fn pak_status(_game_id: &str) -> Result<PakStatus> {
    todo!()
}

/// Lets the user pick the loader. Nothing when canceled.
pub fn pak_select_loader(_game_id: &str) -> Result<Option<PakStatus>> {
    todo!()
}

/// Goes back to the loader that was found.
pub fn pak_reset_loader(_game_id: &str) -> Result<PakStatus> {
    todo!()
}

pub fn pak_open_mods_folder(_game_id: &str) -> Result<()> {
    todo!()
}

pub fn pak_open_loader_page(_game_id: &str) -> Result<()> {
    todo!()
}

/// Takes Mods that were left in the game's folder out of it.
pub fn pak_restore_game(_game_id: &str) -> Result<PakStatus> {
    todo!()
}

pub fn apmi_status() -> Result<ApmiStatus> {
    todo!()
}

pub fn apmi_install() -> Result<ApmiStatus> {
    todo!()
}

/// The state of the Steam bridge. `options` are choices not applied yet.
pub fn steam_bridge_status(_game_id: &str, _options: Option<&SteamBridgeOptions>) -> Result<SteamBridgeStatus> {
    todo!()
}

/// Asks, then sets the bridge up for a game or for all of them. Nothing when canceled.
pub fn steam_bridge_apply(
    _game_id: &str,
    _options: &SteamBridgeOptions,
    _all: bool,
) -> Result<Option<SteamBridgeChange>> {
    todo!()
}

/// Asks, then removes the bridge of a game. Nothing when canceled.
pub fn steam_bridge_restore(_game_id: &str) -> Result<Option<SteamBridgeChange>> {
    todo!()
}

/// Lets the user pick the publisher's launcher for the bridge. Nothing when canceled.
pub fn steam_bridge_select_launcher(_game_id: &str) -> Result<Option<String>> {
    todo!()
}

pub fn steam_bridge_open_library(_game_id: &str) -> Result<()> {
    todo!()
}
