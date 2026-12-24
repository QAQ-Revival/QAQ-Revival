//! The folder of an importer: `d3d11.dll`, `d3dx.ini`, `Core/` and `ShaderFixes/` from the official packages, next to
//! the user's Mods, `d3dx_user.ini` and the bridges in `qaqm/`. It is the parent of the game's Mods folder, wherever
//! that is.

use crate::{install::mi_forks::Bundle, prelude::*};

/// The importer's folder for a Mods folder, nothing when that is not called `Mods`.
pub fn root_of(mods: &Path) -> Option<PathBuf> {
    let folder = paths::resolve(mods);
    folder.file_name()?.eq_ignore_ascii_case("mods").then(|| folder.parent().map(Path::to_path_buf))?
}

pub fn is_installed(_root: &Path, _game_id: &str) -> bool {
    todo!()
}

/// The version of the installed Core, `1.5.0`.
pub fn installed_version(_root: &Path, _game_id: &str) -> Option<String> {
    todo!()
}

/// Puts an official Core package into the folder and returns how many files changed. Files of the user in
/// `ShaderFixes` and an existing `d3dx.ini` stay. Everything is written together or not at all.
pub fn install_core(_root: &Path, _game_id: &str, _bundle: &Bundle) -> Result<usize> {
    todo!()
}
