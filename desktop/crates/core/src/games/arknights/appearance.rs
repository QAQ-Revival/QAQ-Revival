//! What a Mod is of: outfits, kinds of content, languages, and the subjects of a library.

use std::collections::HashSet;

use super::resource_groups::BundlePart;
use crate::{characters::skins::AppearanceSection, prelude::*};

/// The section of resources several outfits use.
pub const SHARED_SECTION: &str = "arknights:shared";

/// The forms of Amiya. Every other operator has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Form {
    Caster,
    Warrior,
    Medic,
    /// One this version does not know.
    #[serde(other)]
    Other,
}

impl Form {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Caster => "caster",
            Self::Warrior => "warrior",
            Self::Medic => "medic",
            Self::Other => "other",
        }
    }
}

/// A kind of content, in the order kinds are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ContentType {
    BaseIllustration,
    SkinIllustration,
    Illustration,
    Dynamic,
    BaseChibi,
    SkinChibi,
    Chibi,
    StoryPortrait,
    Avatar,
    Portrait,
    Cg,
    Background,
    Voice,
    Music,
    Sound,
    Effect,
    Enemy,
    Summon,
    BattleObject,
    Namecard,
    Ui,
    Map,
    Video,
    Other,
}

impl ContentType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BaseIllustration => "baseIllustration",
            Self::SkinIllustration => "skinIllustration",
            Self::Illustration => "illustration",
            Self::Dynamic => "dynamic",
            Self::BaseChibi => "baseChibi",
            Self::SkinChibi => "skinChibi",
            Self::Chibi => "chibi",
            Self::StoryPortrait => "storyPortrait",
            Self::Avatar => "avatar",
            Self::Portrait => "portrait",
            Self::Cg => "cg",
            Self::Background => "background",
            Self::Voice => "voice",
            Self::Music => "music",
            Self::Sound => "sound",
            Self::Effect => "effect",
            Self::Enemy => "enemy",
            Self::Summon => "summon",
            Self::BattleObject => "battleObject",
            Self::Namecard => "namecard",
            Self::Ui => "ui",
            Self::Map => "map",
            Self::Video => "video",
            Self::Other => "other",
        }
    }
}

/// The outfits some resources belong to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResourceScope {
    /// The one outfit, or [`SHARED_SECTION`].
    pub section_id: String,
    pub section_ids: Vec<String>,
    /// Some resources could not be told apart.
    pub uncertain: bool,
}

/// What one Mod holds, for its card.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppearanceScope {
    #[serde(flatten)]
    pub scope: ResourceScope,
    pub content_types: Vec<ContentType>,
    /// Some files name no game bundle.
    pub unbound: bool,
    /// `voice`, `voice_cn`, `voice_en`, `voice_kr`, `topolect`, …
    pub languages: Vec<String>,
    pub forms: Vec<Form>,
    /// Sections of outfits with recordings of their own.
    pub voice_skins: Vec<String>,
    pub bundles: Vec<BundlePart>,
    pub needs_conversion: bool,
}

/// A resource to classify: a file's name, and its route in the game where it is known.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScopedResource<'a> {
    pub resource: &'a str,
    pub bundle: &'a str,
    pub aliases: Option<&'a [String]>,
}

/// The category a subject is listed under.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubjectCategory {
    Operators,
    Story,
    Cg,
    /// Name cards are listed apart from the interface on the category pages only.
    Namecards,
    Interface,
    Audio,
    #[default]
    Other,
}

/// One thing of the game a Mod replaces: a bundle, or `?` and a file's name when the bundle is
/// not known. Empty for a Mod nothing is known of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Subject {
    pub key: String,
    pub category: SubjectCategory,
    /// Known once the story index was read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub story_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portrait_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator_id: Option<String>,
}

/// What can be done with a Mod that has no parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackageMode {
    /// It holds the author's bundles and has to be converted.
    Convert,
    /// It can only be used as a whole.
    Whole,
    /// Nothing in it can be loaded.
    Preview,
}

/// A Mod whose subjects are asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubjectEntry {
    pub directory: PathBuf,
    /// The character is an operator, not a category's folder.
    pub has_operator: bool,
    pub character_name: String,
    pub mod_name: String,
    pub enabled: bool,
}

/// A Mod of the library as the category pages list it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LibraryMod {
    pub character_name: String,
    pub mod_name: String,
    pub enabled: bool,
    pub display_name: String,
    /// The package a version was cut from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_name: Option<String>,
    pub subjects: Vec<Subject>,
    pub bundles: Vec<BundlePart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_mode: Option<PackageMode>,
    /// The number of subjects when `package_mode` is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_count: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStats {
    pub reused: usize,
    pub scanned: usize,
    /// Kept results were used without looking at the files. Ask again to verify them.
    pub provisional: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ScanOptions<'a> {
    /// The library when `entries` is all of it: what is kept of other folders in it is dropped.
    pub library: Option<&'a Path>,
    /// Takes kept results without looking at the files.
    pub fast: bool,
}

/// The outfits resources belong to, by their names and routes.
pub fn classify_resources(resources: &[ScopedResource<'_>], sections: &[AppearanceSection]) -> ResourceScope {
    let _ = (resources, sections);
    todo!()
}

/// What each folder holds, in their order. Kept until something in a folder changes.
pub fn inspect_appearances(folders: &[PathBuf], sections: &[AppearanceSection]) -> Result<Vec<AppearanceScope>> {
    let _ = (folders, sections);
    todo!()
}

/// The subjects of every Mod that has any besides an operator's own.
pub fn inspect_library_subjects(entries: &[SubjectEntry], options: ScanOptions<'_>) -> Result<(Vec<LibraryMod>, ScanStats)> {
    let _ = (entries, options);
    todo!()
}

/// Whether a Mod may hold one of these bundles. False only when the last scan says it does not,
/// so it narrows what is shown and never what is deployed.
pub fn may_hold(folder: &Path, bundles: &HashSet<String>) -> bool {
    let _ = (folder, bundles);
    todo!()
}
