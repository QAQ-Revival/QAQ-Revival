//! The anti-error session: a start with changes that are taken back when the game exits.
//!
//! `genshin-anticrash/session.json` in the profile records every change before it is made, so
//! whichever manager runs next can undo them.

use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InjectMode {
    #[default]
    Default,
    Hook,
    Direct,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AntiCrashSettings {
    /// Start a copy of the game under a random name.
    pub twin: bool,
    pub manual_start: bool,
    pub inject_mode: InjectMode,
    pub network_block: bool,
    pub original_dll: bool,
    pub custom_dll: bool,
}

/// A change of the settings. Fields left out stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AntiCrashChange {
    pub twin: Option<bool>,
    pub manual_start: Option<bool>,
    pub inject_mode: Option<InjectMode>,
    pub network_block: Option<bool>,
    pub original_dll: Option<bool>,
    pub custom_dll: Option<bool>,
    /// An empty path goes back to the component shipped with the manager.
    pub custom_dll_path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallRule {
    pub name: String,
    pub program: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalDllReport {
    pub path: PathBuf,
    /// False for a file that was there before the session.
    pub created: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DllSwapReport {
    pub path: PathBuf,
    pub source: PathBuf,
}

/// A session that is not taken back yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionReport {
    pub created_at: String,
    pub twin_name: String,
    pub twin_path: PathBuf,
    /// The copy is still what the session made.
    pub twin_ready: bool,
    pub manual_start: bool,
    pub inject_mode: InjectMode,
    pub network_block: bool,
    pub rules: Vec<FirewallRule>,
    pub original_dll: Option<OriginalDllReport>,
    pub dll_swap: Option<DllSwapReport>,
    pub watcher_active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AntiCrashReport {
    /// Changes when anything in the report does.
    pub revision: String,
    pub settings: AntiCrashSettings,
    pub custom_dll_path: Option<PathBuf>,
    /// The custom component is the one shipped with the manager.
    pub custom_dll_path_is_default: bool,
    pub ready: bool,
    pub blockers: Vec<String>,
    pub elevated: bool,
    pub game_exe: PathBuf,
    pub session: Option<SessionReport>,
    /// What to tell the user after a change.
    pub message: Option<String>,
}

/// What a start needs from its importer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchChange {
    /// The program to start instead of the game.
    pub replace: Option<PathBuf>,
    /// `Hook` or `Direct`; nothing leaves the importer's own way.
    pub method: Option<InjectMode>,
    /// The user starts the program; only the loader waits for it.
    pub manual: bool,
}

/// A prepared session. Pass it to [`watch_game_exit`] after the start, or call [`cleanup`] when there was none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preparation {
    pub twin_name: String,
    pub game_exe_name: String,
    pub launch: LaunchChange,
    pub rules: Vec<FirewallRule>,
    /// For the user, empty when there is nothing to say.
    pub notice: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleanup {
    /// Nothing is left of the session.
    pub cleaned: bool,
    /// The game still runs, so nothing was tried.
    pub running: bool,
    pub notes: Vec<String>,
}

/// The settings and the session, for the settings page.
pub fn get() -> Result<AntiCrashReport> {
    todo!()
}

/// Applies the game's settings before a start. Nothing when they are all off. A session that could
/// not be prepared in full is taken back before the error returns.
pub fn prepare_launch(_game: &GameConfig) -> Result<Option<Preparation>> {
    todo!()
}

/// Takes the session back. Without `force` a running game is left alone. `quiet` leaves out the
/// note that the rest is tried again later. Never blocks on another operation: it reports it.
pub fn cleanup(_force: bool, _quiet: bool) -> Cleanup {
    todo!()
}

/// Takes the session back once the prepared game was seen running and has exited.
pub fn watch_game_exit(_preparation: &Preparation) {
    todo!()
}

/// Takes care of a session an earlier run left behind. Call it once after the start.
pub fn recover_orphan() {
    todo!()
}
