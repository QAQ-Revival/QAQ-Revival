//! How many parts an operator has and how many of them a Mod supplies.

use std::collections::{HashMap, HashSet};

use crate::{
    characters::{
        directories::{CharacterEntry, CharacterParts},
        inventory::Listings,
    },
    prelude::*,
};

/// The parts of every version of a library, for counting many operators at once.
pub struct Roster {
    library: PathBuf,
    /// Parts by the character's folder and whether a version of each is enabled.
    local: HashMap<PathBuf, Vec<(String, bool)>>,
    /// Story portraits by the operator they show, wherever they are filed.
    portraits: HashMap<String, Vec<(String, bool)>>,
}

impl Roster {
    pub fn new(library: &Path, listings: &Listings) -> Result<Self> {
        let _ = (library, listings);
        todo!()
    }

    /// The parts of one character, nothing for a character that is no operator. `originals` are
    /// the game's own parts by operator id, see [`super::preview::operator_catalogue`].
    pub fn parts(&self, entry: &CharacterEntry, aliases: &[String], originals: &HashMap<String, Vec<String>>) -> Option<CharacterParts> {
        let _ = (entry, aliases, originals, &self.library, &self.local, &self.portraits);
        todo!()
    }
}

/// Counts parts once each, the game's own with those of versions given by key and whether they
/// are enabled.
pub fn count<'a>(originals: &[String], versions: impl IntoIterator<Item = (&'a str, bool)>) -> (usize, usize) {
    let _ = (originals, versions.into_iter().count(), HashSet::<&str>::new());
    todo!()
}
