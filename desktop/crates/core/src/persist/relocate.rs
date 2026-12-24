//! What the manager keeps by a Mod's location, carried along when the Mod's folder moves from one
//! Mod library to another under the same relative path.

use crate::prelude::*;

#[derive(Clone, Copy, Debug)]
pub struct Relocation<'a> {
    pub game_id: &'a str,
    pub from_mods: &'a Path,
    pub to_mods: &'a Path,
    pub from_dir: &'a Path,
    pub to_dir: &'a Path,
}

/// Call it once the folder was moved.
pub fn relocate_mod(_relocation: &Relocation) -> Result<()> {
    todo!()
}

/// The key the saved states of one library are kept under.
pub fn scope_of(_game_id: &str, _mods: &Path) -> String {
    todo!()
}
