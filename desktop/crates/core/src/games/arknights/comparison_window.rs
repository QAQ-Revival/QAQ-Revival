//! Two versions of a part side by side, in a window of its own.

use std::sync::{Arc, OnceLock};

use super::preview::{ItemKind, Role};
use crate::prelude::*;

/// A version of a part in the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComparedVersion {
    pub character_name: String,
    pub mod_name: String,
    /// The Mod's name when empty.
    pub title: String,
}

#[derive(Clone, Debug, Default)]
pub struct ComparisonRequest {
    /// The part.
    pub key: String,
    /// The operator the part is of. The game's own version is then read from the operator's
    /// files, otherwise from the bundle.
    pub character_name: Option<String>,
    /// The game's own version follows after these.
    pub versions: Vec<ComparedVersion>,
    /// Indexes of the two sides at the start, the first two when missing.
    pub initial: Option<[usize; 2]>,
    /// Compares the second side with itself, before and after high resolution.
    pub quality: bool,
    pub title: String,
}

/// Sizes of the pictures an import was compared by: existing and incoming.
pub type ReviewSizes = Vec<[[u32; 2]; 2]>;

#[derive(Clone, Debug)]
pub struct ComparisonInfo {
    pub title: String,
    /// One per version, the game's own last.
    pub titles: Vec<String>,
    pub initial: [usize; 2],
    pub quality: bool,
    /// Set when an import waits for the answer.
    pub review: Option<ReviewSizes>,
}

/// Which of two pictures of one outfit an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plate {
    Main,
    /// The cropped copy.
    Companion,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComparedItem {
    pub name: String,
    pub role: Option<Role>,
    pub kind: ItemKind,
    pub plate: Option<Plate>,
}

/// Files of one side.
#[derive(Clone, Debug, PartialEq)]
pub enum ComparedContent {
    Image(PathBuf),
    /// A model for [`super::view::spine_model`].
    Model(PathBuf),
}

/// How the files of two versions differ.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PartDifference {
    pub files: usize,
    pub different: usize,
    pub same_plate: bool,
    pub changes: Vec<FileDifference>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileDifference {
    pub name: String,
    /// `base` or `other`: only that side has the file.
    pub only: Option<String>,
    pub sizes: Option<[[u32; 2]; 2]>,
    /// Pixels that differ.
    pub changed: u64,
    /// The largest difference of a channel.
    pub peak: u32,
    /// Where a small local edit is.
    pub at: Option<[u32; 2]>,
    /// The difference is spread like the noise of another encoder.
    pub noise: bool,
}

/// Versions that look alike.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PreviewGroup {
    /// The index of the version the others look like.
    pub base: usize,
    pub others: Vec<GroupMember>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupMember {
    pub index: usize,
    #[serde(rename = "match")]
    pub similarity: Similarity,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Similarity {
    Same,
    Near,
    Resized,
    Coverage,
    Repacked,
    #[default]
    #[serde(other)]
    Other,
}

/// A comparison a window shows. It can only ask for the versions and items its opener chose.
#[derive(Clone)]
pub struct Comparison(#[allow(dead_code)] Arc<ComparisonInfo>);

impl Comparison {
    pub fn open(request: ComparisonRequest) -> Result<Self> {
        let _ = request;
        todo!()
    }

    pub fn info(&self) -> &ComparisonInfo {
        &self.0
    }

    /// The pictures and models a version has of the part.
    pub fn items(&self, version: usize) -> Result<Vec<ComparedItem>> {
        let _ = version;
        todo!()
    }

    /// Unpacks one item of [`Comparison::items`].
    pub fn load(&self, version: usize, item: usize) -> Result<ComparedContent> {
        let _ = (version, item);
        todo!()
    }

    /// Compares the files of two versions of the library.
    pub fn details(&self, left: usize, right: usize) -> Result<PartDifference> {
        let _ = (left, right);
        todo!()
    }
}

/// Shows an import beside the version it resembles. Blocks until the user answers, and returns
/// whether to keep the import.
pub trait ReviewHost: Send + Sync {
    fn review(&self, comparison: Comparison) -> bool;
}

static REVIEW_HOST: OnceLock<Box<dyn ReviewHost>> = OnceLock::new();

pub fn set_review_host(host: impl ReviewHost + 'static) {
    let _ = REVIEW_HOST.set(Box::new(host));
}

/// Asks whether to keep an import that resembles a version of the library or the game. Fails
/// without a window to ask in.
pub fn review_import(request: ComparisonRequest, sizes: ReviewSizes) -> Result<bool> {
    let _ = (request, sizes, REVIEW_HOST.get());
    todo!()
}

/// Which of the versions of a part look alike. Nothing for kinds that are not compared.
pub fn group_previews(key: &str, versions: &[ComparedVersion]) -> Result<Vec<PreviewGroup>> {
    let _ = (key, versions);
    todo!()
}
