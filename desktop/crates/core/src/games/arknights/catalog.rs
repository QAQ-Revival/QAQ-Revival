//! The game's outfit table as a skin catalogue, for `characters::skin_sources`.

use crate::{characters::catalog::CharacterConfig, prelude::*};

pub const SKIN_SOURCE: &str =
    "https://raw.githubusercontent.com/Kengxxiao/ArknightsGameData/master/zh_CN/gamedata/excel/skin_table.json";

/// The catalogue in the form `catalog.json` has on disk.
pub fn parse_skins(_table: &Value, _config: &CharacterConfig) -> Value {
    todo!()
}
