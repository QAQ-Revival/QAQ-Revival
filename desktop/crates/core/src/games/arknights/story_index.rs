//! What the game's scripts show in which story, and the game's own names of things.
//!
//! The tools read it once per version of the game and of the tools. The result is kept in
//! `Manager/cache/arknights/story-index-v1.json`.

use std::sync::Arc;

use indexmap::IndexMap;

use super::{appearance::Subject, resource_groups::BundlePart};
use crate::prelude::*;

/// The stories each picture of an album appears in, by the texture's name.
pub type Album = IndexMap<String, Vec<String>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoryCatalogue {
    pub stories: IndexMap<String, Story>,
    /// By bundle.
    pub refs: IndexMap<String, StoryRef>,
    /// By bundle.
    pub albums: IndexMap<String, Album>,
    /// By bundle: titles of stories and how often each one shows it.
    pub titles: IndexMap<String, IndexMap<String, u32>>,
    pub names: GameNames,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StoryKind {
    Main,
    Activity,
    Rogue,
    Record,
    #[default]
    #[serde(other)]
    Other,
}

impl StoryKind {
    pub const ALL: [Self; 5] = [Self::Main, Self::Activity, Self::Rogue, Self::Record, Self::Other];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Activity => "activity",
            Self::Rogue => "rogue",
            Self::Record => "record",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Story {
    pub id: String,
    pub title: String,
    pub kind: StoryKind,
    /// Its place among the stories of its kind. Without one it comes last.
    pub order: Option<f64>,
}

/// Where a bundle is shown and whose portrait it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoryRef {
    pub story_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portrait_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator_id: Option<String>,
}

/// The game's names, by the file or id each table is about.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameNames {
    pub namecards: IndexMap<String, String>,
    pub themes: IndexMap<String, String>,
    pub home_backgrounds: IndexMap<String, String>,
    pub music: IndexMap<String, String>,
    pub tokens: IndexMap<String, String>,
    pub enemies: IndexMap<String, String>,
    pub operators: IndexMap<String, OperatorName>,
    pub bundles: IndexMap<String, String>,
    /// What a bundle holds when it is more than one thing.
    pub members: IndexMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OperatorName {
    pub name: String,
    pub en: String,
    pub rarity: u8,
    pub profession: String,
}

/// What is known without waiting.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// Identifies the version of the game and of the tools, empty without a game.
    pub key: String,
    pub index: Option<Arc<StoryCatalogue>>,
}

pub fn snapshot() -> Snapshot {
    todo!()
}

/// The catalogue, read by the tools when there is none for this version of the game. Callers at
/// the same time share one reading. Empty without a game or when the tools fail.
pub fn read() -> Arc<StoryCatalogue> {
    todo!()
}

/// Where the resources a version supplies of a bundle are shown.
pub fn story_ref(index: &StoryCatalogue, key: &str, targets: &[String]) -> StoryRef {
    let _ = (index, key, targets);
    todo!()
}

/// [`story_ref`] of every story subject of a Mod, by the subject's key.
pub fn subject_refs(index: &StoryCatalogue, subjects: &[Subject], bundles: &[BundlePart]) -> IndexMap<String, StoryRef> {
    let _ = (index, subjects, bundles);
    todo!()
}
