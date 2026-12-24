//! The Pak loader of a game. Mods stay in the library; a launch links the enabled ones into the game, starts Aurora,
//! and the end of the run takes them out again.

use super::Check;
use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PakStatus {
    pub game_id: String,
    pub client: PakClient,
    pub loader: PakLoader,
    pub mods: PakMods,
    pub session: PakSession,
    pub checks: Vec<Check>,
}

/// The game on disk.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PakClient {
    pub found: bool,
    pub root: PathBuf,
    /// `cn`, `global`, `tw`, `bilibili`, or empty when nothing tells.
    pub region: String,
    pub version: String,
    pub paks: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PakLoader {
    pub found: bool,
    pub path: PathBuf,
    /// The user picked it.
    pub custom: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PakMods {
    pub root: PathBuf,
    pub total: usize,
    pub enabled: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PakSession {
    pub running: bool,
    /// How many files are in the game's folder.
    pub deployed: usize,
}
