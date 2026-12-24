//! The Steam bridge: asks the external program for the state of a game and lets it install or remove itself.

use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LaunchMethod {
    Official,
    #[default]
    Qaqr,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelId {
    #[default]
    Official,
    Bilibili,
}

/// What the user chose. A missing field leaves the choice to the program.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamBridgeOptions {
    pub launch_method: Option<LaunchMethod>,
    pub channel_id: Option<ChannelId>,
    pub launcher: Option<String>,
    pub qaqr_steam_managed: Option<bool>,
    pub auto_sync: Option<bool>,
}

/// One game as the program reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamGameStatus {
    pub game_id: String,
    pub game_path: Option<String>,
    pub steam_root: Option<String>,
    pub installed: bool,
    /// `enabled` once everything is in place.
    pub phase: Option<String>,
    pub account_known: bool,
    pub owned: bool,
    pub account_error: Option<String>,
    pub client_ready: bool,
    pub client_status: Option<String>,
    pub metadata_ready: bool,
    pub options: SteamBridgeOptions,
    pub error: Option<String>,
}

/// The last automatic synchronisation that had something to say.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamAutomation {
    pub success: bool,
    pub changed: bool,
    pub deferred: bool,
    pub message: Option<String>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    /// Milliseconds since 1970.
    pub checked_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamBridgeStatus {
    pub game: SteamGameStatus,
    pub automation: Option<SteamAutomation>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamBridgeChange {
    pub message: Option<String>,
    pub warnings: Vec<String>,
}
