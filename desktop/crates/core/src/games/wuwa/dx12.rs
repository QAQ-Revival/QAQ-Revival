//! Mods on Direct3D 12: the `wwmi-dx12` add-on in ReShade in place of the importer.

use std::collections::BTreeMap;

use super::dx12_components::{Dx12Component, Dx12Source, Dx12Updates};
use crate::{install::component_updates::PackageUpdates, prelude::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dx12Channel {
    /// The add-on as its author releases it.
    Official,
    /// The build of the organization fork.
    Fork,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dx12Check {
    pub id: &'static str,
    pub title: String,
    pub ok: bool,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dx12Paths {
    pub game_root: Option<PathBuf>,
    /// `Client/Binaries/Win64`, where ReShade and the add-on go.
    pub win64: Option<PathBuf>,
    /// The importer's folder.
    pub wwmi: Option<PathBuf>,
    pub mods: Option<PathBuf>,
    /// Where ReShade looks for add-ons.
    pub addon_dir: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkBuild {
    pub version: String,
    pub build: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dx12ChannelState {
    pub current: Dx12Channel,
    pub fork: Option<ForkBuild>,
    pub fork_updates: PackageUpdates,
}

/// What [`update_fork`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkUpdate {
    pub version: String,
    /// The add-on in the game's folder was replaced, so the game has to start again. Otherwise the
    /// new build only waits to be used.
    pub applied: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dx12Status {
    pub enabled: bool,
    pub ready: bool,
    pub checks: Vec<Dx12Check>,
    pub paths: Dx12Paths,
    pub sources: BTreeMap<Dx12Component, Dx12Source>,
    pub updates: Dx12Updates,
    pub channel: Dx12ChannelState,
    /// What to tell the user after a change.
    pub message: Option<String>,
    pub fork_update: Option<ForkUpdate>,
}

/// A start that was handed to the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dx12Launch {
    pub notice: String,
    /// The folder with the configuration files as they were.
    pub backup: PathBuf,
}

/// Where everything is, from the game's program and its Mods folder. `addon_dir` stays empty here:
/// it depends on `ReShade.ini`.
pub fn resolve_paths(_game_path: Option<&Path>, _mods: Option<&Path>) -> Dx12Paths {
    todo!()
}

pub fn status() -> Result<Dx12Status> {
    todo!()
}

/// Asks for new versions of ReShade, the add-on and its fork. Failures are part of the answer.
pub fn check_updates(_force: bool) -> Result<Dx12Status> {
    todo!()
}

/// Starts the game with `-dx12`. `args` are the user's own.
pub fn launch(_args: &[String]) -> Result<Dx12Launch> {
    todo!()
}

/// Installs what is missing or takes the manager's files out, and remembers the choice.
pub fn set_enabled(_enabled: bool) -> Result<Dx12Status> {
    todo!()
}

pub fn set_channel(_channel: Dx12Channel) -> Result<Dx12Status> {
    todo!()
}

pub fn update_component(_component: Dx12Component) -> Result<Dx12Status> {
    todo!()
}

pub fn update_fork() -> Result<Dx12Status> {
    todo!()
}
