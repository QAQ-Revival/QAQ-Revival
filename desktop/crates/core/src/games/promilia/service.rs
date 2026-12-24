//! APMI, the 3DMigoto importer of Azur Promilia. This holds what is particular to the game: which client it is, the
//! arguments it wants, and when it cannot be started.

use crate::{games::pak::Check, prelude::*};

/// A part of an importer on disk. `build` names the package it came from and is missing for other files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentVersion {
    pub version: Option<String>,
    pub build: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApmiPaths {
    pub root: PathBuf,
    pub mods: PathBuf,
    pub game: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApmiStatus {
    pub installed: bool,
    /// The files differ from the packages the manager ships.
    pub outdated: bool,
    pub runtime: ComponentVersion,
    pub core: ComponentVersion,
    pub paths: ApmiPaths,
    pub checks: Vec<Check>,
}
