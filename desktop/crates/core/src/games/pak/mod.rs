//! The games whose Mods are Unreal packages: Neverness to Everness and Silver Palace.

pub mod aurora;
pub mod deployment;
pub mod files;
pub mod service;
pub mod session;

pub use service::{PakClient, PakLoader, PakMods, PakSession, PakStatus};

use crate::prelude::*;

/// One line of what a loader needs before it can start a game.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub id: String,
    pub title: String,
    pub ok: bool,
    pub message: String,
}

/// Refuses a folder without packages for a game that loads nothing else.
pub fn assert_packages(game_id: &str, folder: &Path) -> Result<()> {
    if super::definitions::is_pak_game(game_id) && !files::has_packages(folder) {
        bail!(t!("backend.pak.packagesMissing"));
    }
    Ok(())
}

/// Takes the Mods of a run that ended with the manager closed out of the game, and moves the Mods of earlier versions
/// into the library.
pub fn initialize() {
    todo!()
}
