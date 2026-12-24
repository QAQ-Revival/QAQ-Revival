//! What kinds of content a Mod has, from the names and bundles of its resources.

use super::appearance::{Subject, SubjectCategory};
use crate::prelude::*;

/// In the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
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

/// One resource of a Mod: its target or file name, its bundle if known, and its place.
#[derive(Clone, Copy, Debug, Default)]
pub struct ContentResource<'a> {
    pub resource: &'a str,
    pub bundle: &'a str,
    pub relative: &'a str,
}

/// `appearance` gives the section id of one resource, `base` or `skin:…` when it is one outfit's.
pub fn classify_content_types(
    _resources: &[ContentResource<'_>],
    _appearance: impl Fn(&ContentResource<'_>) -> String,
) -> Vec<ContentType> {
    todo!()
}

/// The things a Mod changes: a subject is a game bundle, or a loose file without one.
pub fn classify_subjects(_resources: &[ContentResource<'_>], _has_operator: bool) -> Vec<Subject> {
    let _ = SubjectCategory::Other;
    todo!()
}
