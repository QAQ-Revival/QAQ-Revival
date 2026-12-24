//! The picture enhancement page and what a launch takes from it.

use super::{
    dlss5::{Dlss5Hotkey, Dlss5Parameter},
    driver_profile::{DriverChange, DriverState},
    optiscaler::{Dlss5Panel, OptiScalerChange, OptiScalerStatus},
};
use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverView {
    #[serde(flatten)]
    pub state: DriverState,
    /// Why the driver could not be read.
    pub error: Option<String>,
}

/// Which parts of DLSS the game ships.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameFiles {
    pub upscaling: bool,
    pub frame_generation: bool,
}

/// The release of the DLSS 5 model the manager can fetch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOffer {
    pub version: String,
    pub page: String,
    /// A download is running.
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnhanceView {
    pub game_id: String,
    pub driver: DriverView,
    pub files: GameFiles,
    /// Nothing for a game OptiScaler does not support.
    pub injection: Option<OptiScalerStatus>,
    pub download: ModelOffer,
}

/// What a launch takes along, and what to say when it goes without OptiScaler.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchFiles {
    /// DLLs for the loader, in order.
    pub libraries: Vec<PathBuf>,
    pub notice: Option<String>,
}

pub fn status(_game_id: &str) -> Result<EnhanceView> {
    todo!()
}

pub fn recommend(_game_id: &str) -> Result<EnhanceView> {
    todo!()
}

pub fn set_driver(_game_id: &str, _change: &DriverChange) -> Result<EnhanceView> {
    todo!()
}

pub fn set_options(_game_id: &str, _change: &OptiScalerChange) -> Result<EnhanceView> {
    todo!()
}

pub fn import_model(_game_id: &str) -> Result<Option<EnhanceView>> {
    todo!()
}

pub fn download_model(_game_id: &str) -> Result<EnhanceView> {
    todo!()
}

pub fn cancel_download() {
    todo!()
}

pub fn set_live(_game_id: &str, _enabled: bool) -> Result<Dlss5Panel> {
    todo!()
}

pub fn set_hotkey(_game_id: &str, _hotkey: Dlss5Hotkey) -> Result<EnhanceView> {
    todo!()
}

pub fn panel(_game_id: &str) -> Dlss5Panel {
    todo!()
}

/// Changes values of DLSS 5 alone, which a running game takes within a fifth of a second. It asks
/// neither the driver nor the game's folder, so a slider may call it while it moves.
pub fn set_values(_game_id: &str, _values: &[(Dlss5Parameter, f64)]) -> Result<Dlss5Panel> {
    todo!()
}

pub fn overlay_panel() -> Dlss5Panel {
    todo!()
}

pub fn overlay_set(_live: Option<bool>, _values: &[(Dlss5Parameter, f64)]) -> Result<Dlss5Panel> {
    todo!()
}

/// Called before a game starts. Enhancement never keeps a game from starting: a failure becomes the notice.
pub fn prepare_launch(_game_id: &str) -> LaunchFiles {
    todo!()
}
