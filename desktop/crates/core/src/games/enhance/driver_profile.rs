//! The NVIDIA driver's own profile of a game: DLSS model, quality and frame generation overrides, the
//! settings the NVIDIA App writes. Nothing is loaded into the game. The driver is the only record of a
//! choice, so what is shown is always what the next launch gets, whoever changed it last.

use crate::prelude::*;

/// Which DLSS model upscales.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DlssModel {
    /// The game's profile says nothing, the global one decides.
    Inherit,
    Game,
    Latest,
    K,
    L,
    M,
    /// A value another tool wrote. It cannot be chosen.
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DlssQuality {
    Inherit,
    Game,
    Dlaa,
    Quality,
    Balanced,
    Performance,
    Ultra,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DlssFrames {
    Inherit,
    Game,
    /// Frames shown per rendered one, 2 to 6.
    Fixed(u32),
    Dynamic,
    Custom,
}

/// What following the global profile amounts to. The driver only tells while the game has no value
/// of its own; otherwise a field is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalChoices {
    pub model: Option<GlobalModel>,
    /// `Game`, `Dynamic` or `Fixed`.
    pub frames: Option<DlssFrames>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GlobalModel {
    Game,
    Latest,
    /// The letter NVIDIA gives the preset.
    Preset(char),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverChoices {
    pub model: DlssModel,
    pub quality: DlssQuality,
    pub frames: DlssFrames,
    pub global: GlobalChoices,
}

/// What to write. An empty field stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverChange {
    pub model: Option<DlssModel>,
    pub quality: Option<DlssQuality>,
    pub frames: Option<DlssFrames>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverState {
    /// False without an NVIDIA card.
    pub supported: bool,
    pub gpu: Option<String>,
    /// NVIDIA's own number of the driver, `621.47`.
    pub driver: Option<String>,
    /// 50 for an RTX 5080, 0 when unknown.
    pub series: u32,
    /// How many frames DLSS can show per rendered one on this card.
    pub max_frames: u32,
    /// Nothing when the driver has no profile of the game.
    pub profile: Option<DriverChoices>,
}

pub fn read(_executable: &str) -> Result<DriverState> {
    todo!()
}

/// Writes and reads back from the driver: a value it did not keep is an error.
pub fn write(_executable: &str, _change: &DriverChange) -> Result<DriverState> {
    todo!()
}
