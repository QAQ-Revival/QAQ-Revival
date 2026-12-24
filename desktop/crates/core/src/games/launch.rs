//! Starting a game.

use crate::prelude::*;

/// What the user asked to start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LaunchRequest {
    /// The game with the loaders that are on.
    #[default]
    #[serde(rename = "DIRECT")]
    Direct,
    /// The publisher's launcher, without anything of the manager's.
    #[serde(rename = "OFFICIAL")]
    Official,
    /// The mode the game is configured for.
    #[serde(rename = "CONFIGURED")]
    Configured,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchResult {
    /// Something to say once about a start that went through.
    pub notice: Option<String>,
}

/// Starts the active game. `game_id` is the one the page showed; when another one is active nothing starts.
pub fn launch(_request: LaunchRequest, _game_id: Option<&str>) -> Result<LaunchResult> {
    todo!()
}
