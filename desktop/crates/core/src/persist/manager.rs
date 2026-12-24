//! Lists, removes and restores remembered values, one operation per game at a time.

use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersistGame {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// The game has a Mod folder.
    pub configured: bool,
    /// Saved states; `None` before the game's were read for the first time.
    pub count: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StateKind {
    /// Declared by a file older managers made for the Mod.
    Bridge,
    /// Declared by the Mod itself.
    #[default]
    Local,
    /// Written by the first managers, by Mod name.
    Legacy,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Variable {
    pub name: String,
    pub value: String,
    /// The value other loaders use, where the native one has its own.
    pub shared: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedState {
    pub id: String,
    pub kind: StateKind,
    pub name: String,
    pub namespace: String,
    pub title: String,
    /// `None` when no installed Mod uses it.
    pub character_name: Option<String>,
    pub mod_name: Option<String>,
    pub ini_path: String,
    pub mod_exists: bool,
    /// The Mod is enabled.
    pub active: bool,
    /// Empty when only metadata was asked for.
    pub variables: Vec<Variable>,
    /// Milliseconds since 1970.
    pub modified_at: Option<i64>,
}

/// Values that were removed and can be put back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemovedStates {
    pub id: i64,
    /// Milliseconds since 1970.
    pub created: i64,
    pub count: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StateList {
    pub game: PersistGame,
    pub entries: Vec<SavedState>,
    pub backups: Vec<RemovedStates>,
    /// Files of older managers that are kept for an export.
    pub archived: u64,
    /// States older managers left in two versions.
    pub conflicts: u64,
}

/// The remembered values of one Mod.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModStates {
    pub list: StateList,
    pub character_name: String,
    pub mod_name: String,
    pub mod_exists: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListOptions {
    /// Leave the variables out, for an overview.
    pub metadata_only: bool,
    pub ids: Option<Vec<String>>,
    /// Read the scripts of every Mod again.
    pub refresh: bool,
}

/// What a removal or a restoration did. The game has to be restarted to see it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateChange {
    pub count: usize,
    /// Restores what was removed.
    pub backup_id: Option<i64>,
}
