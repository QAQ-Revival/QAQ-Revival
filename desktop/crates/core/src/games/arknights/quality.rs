//! Which Mods are built with enhanced pictures, chosen for everything, by operator or by part.

use super::resource_groups::selection_key;
use crate::prelude::*;

/// Saved as `arknightsQuality` of the game. The worker reads the same names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quality {
    pub enabled: bool,
    pub disabled_operators: Vec<String>,
    pub disabled_parts: Vec<String>,
}

impl Default for Quality {
    fn default() -> Self {
        Self { enabled: true, disabled_operators: Vec::new(), disabled_parts: Vec::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "scope")]
pub enum QualityChange {
    Global { enabled: bool },
    /// The operator of [`QualityRequest::character_name`].
    Operator { enabled: bool },
    Part { enabled: bool, part: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityRequest {
    pub character_name: Option<String>,
    /// Nothing to only read the choice.
    pub change: Option<QualityChange>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityState {
    #[serde(flatten)]
    pub quality: Quality,
    /// The ids of the operator that was asked about.
    pub operators: Vec<String>,
}

/// The choice as saved, without entries that name nothing.
pub fn normalize(_saved: &Value) -> Quality {
    let _ = selection_key;
    todo!()
}

pub fn permits(_quality: &Quality, _key: &str) -> bool {
    todo!()
}

/// The choice in use.
pub fn read() -> Quality {
    todo!()
}

pub fn state(_request: &QualityRequest) -> Result<QualityState> {
    todo!()
}
