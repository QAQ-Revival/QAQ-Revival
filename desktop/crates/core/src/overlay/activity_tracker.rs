//! Finds out which Mods are drawn right now by observing flags that Mods already keep, without
//! rewriting a Mod's own scripts.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A character's folder of Mods.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterFolder {
    pub display_name: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveMod {
    pub character_name: String,
    pub mod_name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityStatus {
    /// No loader or no Mod that reports.
    #[default]
    Unsupported,
    /// The game is not running or has not reloaded its scripts yet.
    Waiting,
    Live,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub status: ActivityStatus,
    pub mods: Vec<ActiveMod>,
    /// When the game last reported, in milliseconds since 1970.
    pub sampled_at: Option<i64>,
}
