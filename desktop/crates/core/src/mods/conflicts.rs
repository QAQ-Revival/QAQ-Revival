//! Enabled Mods of one character that replace the same thing.

use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Conflict {
    /// The buffer hash both replace, or `pak:` and the asset's id.
    pub hash: String,
    pub mods: Vec<String>,
    /// How many Unreal assets the same packages share.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets: Option<usize>,
    /// Names the conflict for a confirmation, where a loader asks for one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// The conflicts of one character.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CharacterConflicts {
    pub character_name: String,
    pub conflicts: Vec<Conflict>,
}

/// Forgets what was found for a character, or for all of them.
pub fn clear_conflict_cache(_character_name: Option<&str>, _game_id: &str) {
    todo!()
}

/// The conflicts between the enabled Mods in a character's folder.
pub fn detect_conflicts(_character_dir: &Path) -> Result<Vec<Conflict>> {
    todo!()
}

/// Like [`detect_conflicts`], as if `selected` were enabled too.
pub fn detect_conflicts_with(_character_dir: &Path, _selected: &[String]) -> Result<Vec<Conflict>> {
    todo!()
}

/// The conflicts of one character of the current game, or of every character that has some.
pub fn detect_mod_conflicts(_character_name: Option<&str>) -> Result<Vec<CharacterConflicts>> {
    todo!()
}
