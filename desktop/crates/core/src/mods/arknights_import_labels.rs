//! Hides the tags, notes and names our own Arknights converters once generated.
//!
//! The rule is tied to the exact `tags.json` it was made for, and only changes what is shown:
//! what the user entered wins, and no package or resource is renamed.

use crate::prelude::*;

/// The store field that holds the rule.
pub const FIELD: &str = "arknights-import-labels";

/// Everything a decision is based on. The JSON values are `Null` when there is none.
#[derive(Clone, Debug, Default)]
pub struct Evidence<'a> {
    /// The parsed `tags.json`.
    pub author: Value,
    /// What the user entered.
    pub metadata: Value,
    /// The folder's name without the prefix.
    pub name: &'a str,
    /// The hash of `tags.json`.
    pub source_hash: &'a str,
    pub source: Value,
    pub ownership: Value,
    pub conversion: Value,
    pub resources: Vec<BoundResource>,
    pub pending: bool,
    /// The name the package had when it was installed.
    pub original_name: Option<&'a str>,
}

/// A file of the package and the game resource it replaces.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundResource {
    pub file: String,
    pub bundle: String,
    pub target: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LabelRule {
    pub version: u32,
    pub source_hash: String,
    #[serde(skip_serializing_if = "is_false")]
    pub hide_tags: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub hide_notes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Another Mod beside it would show the same title.
    #[serde(skip_serializing_if = "is_false")]
    pub collision: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

/// What a rule puts over the author's values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Labels {
    pub hide_tags: bool,
    pub hide_notes: bool,
    pub import_display_name: Option<String>,
    pub import_name_conflict: bool,
}

/// The name of a Mod folder without `DISABLED_` or `DISABLE_`.
pub fn folder_name(_dir: &Path) -> String {
    todo!()
}

/// True when one of the two converters wrote this `tags.json`.
pub fn known_batch(_author: &Value) -> bool {
    todo!()
}

/// The rule for a package, when the evidence proves what was generated.
pub fn decide(_evidence: &Evidence) -> Option<LabelRule> {
    todo!()
}

/// What to show for a package under its rule.
pub fn present(_author: &Value, _hash: &str, _name: &str, _rule: &LabelRule) -> Labels {
    todo!()
}
