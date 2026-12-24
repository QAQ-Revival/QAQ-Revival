//! The launchers of the games' publishers.

use crate::prelude::*;

/// Whether a file is a launcher this game may be opened with.
pub fn is_official_launcher(_game_id: &str, _file: &Path) -> bool {
    todo!()
}

/// The launcher picked by the user, or the one found beside the game, in the registry or in a usual folder.
pub fn official_launcher(_game: &GameConfig, _game_path: Option<&Path>) -> Option<PathBuf> {
    todo!()
}

/// `Games.exe` of Endfield's launcher. The GRYPHLINK build only starts under it; the Steam build has no such check.
pub fn endfield_launch_parent(_game: &GameConfig, _game_path: Option<&Path>) -> Option<PathBuf> {
    todo!()
}
