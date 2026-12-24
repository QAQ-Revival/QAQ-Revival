//! The library by what its Mods replace: the category and story pages.

use std::sync::Arc;

use super::{
    appearance::{LibraryMod, ScanStats},
    story_index::StoryCatalogue,
};
use crate::{characters::images::ImageSource, prelude::*};

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub mods: Vec<LibraryMod>,
    /// The version of the game the story catalogue is for, empty without a game.
    pub story_version: String,
    pub scan: ScanStats,
    /// The story catalogue when it was already read. Otherwise [`super::story_index::read`]
    /// gives it.
    pub catalogue: Option<Arc<StoryCatalogue>>,
}

/// Which Mods to read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibraryRead<'a> {
    /// All of them from what was kept last time. Read again with [`LibraryRead::Verified`] when
    /// the answer is provisional.
    Quick,
    #[default]
    Verified,
    /// Those of one character.
    Character(&'a str),
}

pub fn read(what: LibraryRead<'_>) -> Result<Library> {
    let _ = what;
    todo!()
}

/// The cover of a Mod on a category page. For a picture the story shows, that picture. A Mod
/// without a cover gets one drawn.
pub fn cover(character_name: &str, mod_name: &str, key: &str, story_id: Option<&str>) -> Result<Option<ImageSource>> {
    let _ = (character_name, mod_name, key, story_id);
    todo!()
}
