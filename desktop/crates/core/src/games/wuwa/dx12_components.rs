//! ReShade and the `wwmi-dx12` add-on: which versions there are, and which files in the game's
//! folder belong to the manager.

use std::collections::BTreeMap;

use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dx12Component {
    Reshade,
    Addon,
}

impl Dx12Component {
    pub const ALL: [Self; 2] = [Self::Reshade, Self::Addon];

    pub fn name(self) -> &'static str {
        match self {
            Self::Reshade => "ReShade",
            Self::Addon => "wwmi-dx12",
        }
    }
}

/// A download of a component. `versions.json` in the package folder keeps these.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageInfo {
    pub version: String,
    pub file: String,
    pub url: String,
    pub sha256: Option<String>,
}

/// The version this manager was made with, used until a newer one was installed.
pub fn default_package(_component: Dx12Component) -> PackageInfo {
    todo!()
}

/// Where the downloads are kept, `wuwa-dx12/packages` in the profile.
pub fn packages_dir() -> PathBuf {
    paths::profile_dir().join("wuwa-dx12").join("packages")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    #[default]
    Missing,
    /// Installed by the manager and unchanged since.
    Managed,
    /// The user's own file, which is never replaced or removed.
    User,
}

/// What is in the game's folder for one component.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dx12Source {
    pub origin: Origin,
    /// The file is there under the name the game loads.
    pub active: bool,
    pub path: Option<PathBuf>,
    pub sha256: Option<String>,
    pub version: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dx12Update {
    pub current_version: String,
    /// The version the next installation takes.
    pub bundled_version: String,
    /// What the last check found.
    pub available_version: Option<String>,
    pub update_available: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dx12Updates {
    pub checked_at: Option<String>,
    /// Why the last check of a component failed.
    pub errors: BTreeMap<Dx12Component, String>,
    /// The record of versions could not be read.
    pub storage_error: Option<String>,
    pub components: BTreeMap<Dx12Component, Dx12Update>,
}
