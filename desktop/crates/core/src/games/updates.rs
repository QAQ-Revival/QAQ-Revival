//! Whether a game's client and its components are up to date: checking them once an hour, and what there is to update.

use std::collections::BTreeMap;

use crate::{
    install::xxmi::{ComponentSource, Variant},
    prelude::*,
};

/// Sent with the record of a game when a check begins or ends, or its settings change.
pub static GAME_UPDATES_CHANGED: Topic<GameUpdates> = Topic::new();

/// Whose version of the client counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientRegion {
    #[default]
    Auto,
    Cn,
    Global,
    Bilibili,
}

impl ClientRegion {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Cn, Self::Global, Self::Bilibili];

    /// Its key below `games.updates.regions`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Cn => "cn",
            Self::Global => "global",
            Self::Bilibili => "bilibili",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClientState {
    #[default]
    Unchecked,
    Unconfigured,
    RegionRequired,
    Unsupported,
    Incomplete,
    Current,
    Available,
    /// The installed version is newer than the published one.
    Ahead,
    Unknown,
    Verify,
    Error,
}

impl ClientState {
    /// Its key below `games.updates.states`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Unchecked => "unchecked",
            Self::Unconfigured => "unconfigured",
            Self::RegionRequired => "regionRequired",
            Self::Unsupported => "unsupported",
            Self::Incomplete => "incomplete",
            Self::Current => "current",
            Self::Available => "available",
            Self::Ahead => "ahead",
            Self::Unknown => "unknown",
            Self::Verify => "verify",
            Self::Error => "error",
        }
    }
}

/// The game's client, installed and published.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClientVersion {
    /// Empty when it could not be read.
    pub installed: String,
    pub latest: String,
    pub pre_download: String,
    /// Nothing while the server is not known.
    pub region: Option<ClientRegion>,
    pub state: ClientState,
    pub update_available: bool,
}

/// What the last check of a game found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameUpdates {
    pub game_id: String,
    /// Check by itself, once an hour.
    pub enabled: bool,
    pub region: ClientRegion,
    pub checking: bool,
    /// The file with the settings could not be read and is left as it is.
    pub storage_error: bool,
    /// Milliseconds since 1970, nothing before the first check of this installation.
    pub last_checked_at: Option<i64>,
    pub client: ClientVersion,
    /// The importer's packages could not be checked completely.
    pub importer_failed: bool,
    /// Some part could not be checked, the client among them.
    pub partial: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UpdateSource {
    /// The game itself, which its own launcher updates.
    Client,
    Component(ComponentSource),
}

/// One thing with a newer version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateItem {
    /// The id of its version row, such as `runtime-official`.
    pub id: String,
    pub source: UpdateSource,
    pub name: String,
    /// The renderer it belongs to, for a component there is one of for each: `DX11`, `DX12`, `Vulkan over DX12`.
    pub backend: Option<&'static str>,
    pub variant: Option<Variant>,
    pub installed: Option<String>,
    pub latest: Option<String>,
    /// [`update`] can install it. Otherwise its page has a question first.
    pub updatable: bool,
    /// The settings page it is on.
    pub page: &'static str,
}

pub fn state(_game_id: &str) -> Result<GameUpdates> {
    todo!()
}

/// Checks the client and every component. Without `manual` nothing happens within an hour of the last check or while
/// the user turned the checks off. Failures are part of the record.
pub fn check(_game_id: &str, _manual: bool) -> Result<GameUpdates> {
    todo!()
}

pub fn configure(_game_id: &str, _enabled: bool, _region: ClientRegion) -> Result<GameUpdates> {
    todo!()
}

/// What can be updated, from the files on disk and the last check. Nothing is asked for. Never empty by mistake: a
/// component that cannot be read is left out and said in the log.
pub fn available(_game_id: &str) -> Vec<UpdateItem> {
    todo!()
}

/// How many updates the last checks found, by game. Reads the stored records only.
pub fn stored_counts() -> BTreeMap<String, usize> {
    todo!()
}

/// Installs one item of [`available`]. The client's opens its launcher.
pub fn update(_game_id: &str, _item: &str) -> Result<()> {
    todo!()
}
