//! The tags a model suggested, collected per game for the people who keep the tag pool.

use std::collections::BTreeMap;

use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SuggestedTags {
    pub all_tags: Vec<String>,
    pub pool_tags: Vec<String>,
    pub new_tags: Vec<String>,
    pub timestamp: String,
}

/// Suggested tags by character and Mod.
pub type SuggestedTagsOfGame = BTreeMap<String, BTreeMap<String, SuggestedTags>>;

pub fn load_suggested_tags(_game_id: &str) -> SuggestedTagsOfGame {
    todo!()
}

pub fn save_suggested_tags(_game_id: &str, _character_name: &str, _mod_name: &str, _tags: SuggestedTags) -> Result<()> {
    todo!()
}
