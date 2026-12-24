//! The Arknights tools: `ArkLoader.exe` starts the game and talks to it, `ArknightsTools.exe`
//! reads and builds game bundles. Every program is checked against the package's manifest.

use std::collections::BTreeMap;

use crate::prelude::*;

pub const SOURCE: &str = "https://github.com/QAQ-Revival/Arknights-Mod-Tools";

#[derive(Clone, Debug)]
pub struct Package {
    pub root: PathBuf,
    pub manifest: Value,
}

impl Package {
    pub fn has(&self, capability: &str) -> bool {
        self.manifest["capabilities"].as_array().is_some_and(|all| all.iter().any(|name| name == capability))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentState {
    pub loader: PathBuf,
    pub loader_ready: bool,
    pub worker_ready: bool,
    pub single_mod_reload_supported: bool,
    pub source: String,
    /// Source commits by project.
    pub dependencies: BTreeMap<String, String>,
    pub experimental: bool,
    pub component_error: Option<String>,
}

pub fn package() -> Result<Package> {
    todo!()
}

/// Whether the installed tools can do something. False without tools.
pub fn supports(capability: &str) -> bool {
    package().is_ok_and(|package| package.has(capability))
}

/// A program of the package by its path in the manifest, verified.
pub fn resolve_file(_relative: &str) -> Result<PathBuf> {
    todo!()
}

pub fn state() -> ComponentState {
    todo!()
}

/// The error code of a build the loader refuses to start from.
pub const INVALID_MANIFEST: &str = "INVALID_MANIFEST";

/// Runs `ArkLoader.exe` and returns its answer. The error's code is [`INVALID_MANIFEST`] when it
/// refuses the bundles.
pub fn run_native(_arguments: &[&str]) -> Result<Value> {
    todo!()
}
