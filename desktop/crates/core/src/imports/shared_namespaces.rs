//! Scripts several Mods of one folder share.
//!
//! A collection split into Mods can leave a controller behind: an INI in the parent folder whose
//! variables and commands the Mods refer to by namespace. It is found here and installed once.

use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SharedFiles {
    /// Relative to the collection.
    pub files: Vec<PathBuf>,
    /// The Mods that use them, as indices.
    pub users: Vec<usize>,
}

/// The files outside `mods` that these Mods, and the scripts found on the way, need.
pub fn find_shared_files(_root: &Path, _mods: &[PathBuf], _loader: &str) -> Result<SharedFiles> {
    todo!()
}

/// Whether a file of this name makes its folder a Mod.
pub fn is_script_entry(_name: &str) -> bool {
    todo!()
}

/// Fails when an EFMR manifest above `member` owns scripts inside it: such a package has to be
/// installed as one Mod.
pub fn assert_separate_entry(_root: &Path, _member: &Path, _loader: &str) -> Result<()> {
    todo!()
}
