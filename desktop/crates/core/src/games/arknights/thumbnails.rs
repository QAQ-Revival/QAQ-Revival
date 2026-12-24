//! The cover pictures of Mods that bring none, drawn from their own resources.
//!
//! The store remembers in `arknightsPreview` which version of the drawing a cover is from, or
//! that the Mod was looked at and keeps its own.

use crate::prelude::*;

/// A character with more Mods asks for the cards on screen one by one instead of all at once.
pub const EAGER_LIMIT: usize = 8;

/// Draws the missing covers of the whole library in the background.
pub fn sweep() {
    todo!()
}

/// Draws the covers of a character next, for the page the user is looking at.
pub fn prioritize(character_name: &str) {
    let _ = character_name;
    todo!()
}

/// Draws the cover of a Mod that is on screen next.
pub fn visible(folder: &Path, character_name: &str, mod_name: &str) {
    let _ = (folder, character_name, mod_name);
    todo!()
}

/// Draws the cover of a version that was just imported or converted, even when an earlier one of
/// the same name had a cover.
pub fn schedule(folder: &Path) {
    let _ = folder;
    todo!()
}
