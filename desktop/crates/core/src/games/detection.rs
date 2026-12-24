//! Finding a game on the disk.

use crate::prelude::*;

/// Places the game's program may be, the likeliest first. Not every one exists. `None` when the game cannot be
/// looked for.
pub fn game_path_candidates(_game_id: &str) -> Option<Vec<PathBuf>> {
    todo!()
}

/// The path to record for the file a user picked or a search found, nothing when the game cannot start from it.
pub fn resolve_game_path(_game_id: &str, _file: &Path) -> Option<PathBuf> {
    todo!()
}
