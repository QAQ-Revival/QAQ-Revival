//! A private folder an import is completed in before it appears in the library.
//!
//! It lies beside the `Mods` folder, on the same drive, so publishing is one rename. Whatever goes
//! wrong before that leaves nothing in the library.

use crate::prelude::*;

pub struct Stage {
    root: PathBuf,
}

impl Stage {
    pub fn create(_mods: &Path) -> Result<Self> {
        todo!()
    }

    /// The folder to fill. It does not exist yet.
    pub fn payload(&self) -> PathBuf {
        self.root.join("package")
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// What a package is published as.
#[derive(Clone, Copy, Debug, Default)]
pub struct PublishOptions<'a> {
    pub game_id: &'a str,
    pub character_name: &'a str,
    pub loader: &'a str,
}

/// Another loader than the one in use holds the Mod now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adopted {
    pub framework: String,
    pub mod_name: String,
    pub target_path: PathBuf,
}

/// Fails when a Mod of this name exists, switched on or off.
pub fn check_destination(_target: &Path) -> Result<()> {
    todo!()
}

/// Moves a completed package into the library. Backups and choices older managers kept inside it
/// go to the manager's store first. A package with links is refused.
pub fn publish(_payload: &Path, _destination: &Path, _options: PublishOptions) -> Result<Option<Adopted>> {
    todo!()
}

/// Copies a folder into the library through a stage. The source stays as it is.
pub fn copy_package(
    _source: &Path,
    _target: &Path,
    _mods: &Path,
    _options: PublishOptions,
    _cancel: &task::CancelToken,
) -> Result<Option<Adopted>> {
    todo!()
}

/// Copies a folder with several threads. Links are copied as links.
pub fn copy_tree(_source: &Path, _target: &Path, _cancel: &task::CancelToken) -> Result<()> {
    todo!()
}
