//! OptiScaler inside a game that has DLSS of its own: it takes the game's DLSS calls and answers them with
//! DLSS or XeSS, and can run NVIDIA's DLSS 5 model over the result, before the interface is drawn.

use super::dlss5::{Dlss5Hotkey, Dlss5Parameter, Dlss5Values};
use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Upscaler {
    #[default]
    Dlss,
    Xess,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptiScalerSettings {
    pub upscaler: Upscaler,
    /// DLSS 5.
    pub neural: bool,
    pub values: Dlss5Values,
}

/// What to change. An empty field stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptiScalerChange {
    pub upscaler: Option<Upscaler>,
    pub neural: Option<bool>,
    pub values: Vec<(Dlss5Parameter, f64)>,
}

/// How OptiScaler reaches the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HostKind {
    /// EFMR's loader takes the DLL along. Nothing is written beside the game.
    Loader,
    /// The DLL sits beside the game's executable under the name of a system library.
    Proxy,
}

/// Why OptiScaler cannot be used, `backend.enhance.<name>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Blocked {
    PackageMissing,
    NeedsEfmr,
    GameMissing,
}

/// Why DLSS 5 cannot run, `backend.enhance.neural.<name>`, in the order a user can do something about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NeuralBlocked {
    Card,
    Driver,
    Model,
}

/// The first driver that runs the DLSS 5 model.
pub const MODEL_DRIVER: &str = "616.56";

impl Blocked {
    pub fn message(self) -> String {
        t!(match self {
            Self::PackageMissing => "backend.enhance.packageMissing",
            Self::NeedsEfmr => "backend.enhance.needsEfmr",
            Self::GameMissing => "backend.enhance.gameMissing",
        })
    }
}

impl NeuralBlocked {
    pub fn message(self) -> String {
        match self {
            Self::Card => t!("backend.enhance.neural.card"),
            Self::Driver => t!("backend.enhance.neural.driver", driver = MODEL_DRIVER),
            Self::Model => t!("backend.enhance.neural.model"),
        }
    }
}

/// The DLSS 5 model in use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFile {
    pub path: PathBuf,
    pub version: Option<String>,
}

/// What the running game last said about DLSS 5.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveState {
    pub enabled: bool,
    pub running: bool,
    /// Milliseconds a frame.
    pub cost: f64,
    /// Why it does not run, empty otherwise.
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NeuralRun {
    On,
    Off,
    Failed,
}

/// What the last launch did, from OptiScaler's log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastRun {
    /// Milliseconds since 1970.
    pub time: f64,
    pub upscaler: Option<Upscaler>,
    pub neural: NeuralRun,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptiScalerStatus {
    pub kind: HostKind,
    pub enabled: bool,
    pub blocked: Option<Blocked>,
    pub settings: OptiScalerSettings,
    pub version: Option<String>,
    /// The short source commit.
    pub build: Option<String>,
    pub model: Option<ModelFile>,
    pub neural_blocked: Option<NeuralBlocked>,
    /// Nothing while no game runs with DLSS 5.
    pub live: Option<LiveState>,
    pub hotkey: Dlss5Hotkey,
    pub last_run: Option<LastRun>,
    pub folder: PathBuf,
}

/// What the overlay shows, without asking the driver.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dlss5Panel {
    pub available: bool,
    pub live: Option<LiveState>,
    pub hotkey: Dlss5Hotkey,
    /// Nothing for a game OptiScaler does not support.
    pub settings: Option<OptiScalerSettings>,
}
