//! Unreal Engine packages inside a Mod folder: which files belong together, and what each package replaces.

use std::collections::BTreeMap;

use crate::prelude::*;

/// A package: the files that share a name. The game mounts the `.pak`; with IoStore data beside it, both the table
/// (`.utoc`) and the data (`.ucas`) have to be there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    /// The folder below the Mod's.
    pub folder: PathBuf,
    /// Relative paths by extension, `.pak` and so on.
    pub files: BTreeMap<&'static str, PathBuf>,
    pub complete: bool,
}

/// The name without the `.disabled` other managers append to switch a package off.
pub fn plain_name(name: &str) -> &str {
    match name.len().checked_sub(9).filter(|at| name.is_char_boundary(*at)) {
        Some(at) if name[at..].eq_ignore_ascii_case(".disabled") => &name[..at],
        _ => name,
    }
}

pub fn is_package_file(_name: &str) -> bool {
    todo!()
}

pub fn packages(_folder: &Path) -> Vec<Package> {
    todo!()
}

/// Whether the folder holds a package the game can load.
pub fn has_packages(folder: &Path) -> bool {
    packages(folder).iter().any(|package| package.complete)
}

/// The ids of the assets a Mod replaces. Two Mods with one in common replace the same asset.
pub fn assets(_folder: &Path) -> Vec<String> {
    todo!()
}
