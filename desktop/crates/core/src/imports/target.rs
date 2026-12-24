//! Which library an import goes to.
//!
//! An import can name a loader that is not in use. Its own folder is resolved before names are
//! chosen, conflicts are looked for or anything is unpacked.

use crate::prelude::*;

/// Where the Mods of one loader go.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportTarget {
    pub game_id: String,
    /// The loader that was asked for, empty when none was.
    pub loader: String,
    /// The loader that is meant: `loader`, or the one in use.
    pub id: String,
    pub label: String,
    /// Empty while the game's Mod folder is not set.
    pub root: PathBuf,
    /// Another loader than the one in use.
    pub other: bool,
    /// A loader with a service of its own, which files its Mods itself.
    pub companion: bool,
}

/// Fails for a loader the game does not have or that is not installed.
pub fn resolve(_game_id: &str, _loader: &str) -> Result<ImportTarget> {
    todo!()
}

impl ImportTarget {
    /// The name and folder of the character in this library. Creates the folder in the library
    /// of the loader in use.
    pub fn character(&self, _name: &str) -> Result<(String, Option<PathBuf>)> {
        todo!()
    }

    /// Fails unless the companion loader can load every one of these packages. Changes nothing,
    /// so a group is refused before its first member is installed.
    pub fn check_members<'a>(&self, _members: impl IntoIterator<Item = &'a Path>) -> Result<()> {
        todo!()
    }

    /// The error for a package this loader cannot use.
    pub fn rejected(&self, _package: &Path) -> Error {
        todo!()
    }
}
