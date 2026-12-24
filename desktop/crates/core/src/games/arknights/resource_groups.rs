//! Parts: which resources of a game bundle belong together and are switched together.
//!
//! A part is known by its key. A whole bundle is its logical path, `avg/characters/x.ab`. Inside
//! the bundles that hold several, the key goes on with a role and an outfit,
//! `chararts/char_377_gdglow.ab::illustration::char_377_gdglow_2`, or in an album of story
//! pictures with a texture's name, `avg/imgs/avg_img_40_0.ab::picture::40_i01`.

use std::{collections::HashMap, sync::LazyLock};

use regex::Regex;

use super::art;
use crate::prelude::*;

macro_rules! pattern {
    ($name:ident, $text:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("a valid pattern"));
    };
}

pattern!(OUTFIT, r"^char_[0-9]+_[a-z0-9]+(?:_[a-z0-9]+#[0-9]+)?$");
// The default look has one picture per elite stage. Each is a choice of its own; a key without a
// stage is the older spelling for all of them.
pattern!(STAGED, r"^(char_[0-9]+_[a-z0-9]+)_(1\+?|2)$");
// An album is one bundle with many story pictures. A picture that has a bundle to itself is
// that bundle.
pattern!(ALBUM, r"^avg/(?:imgs|bg)/[^/]+\.ab$");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PartKind {
    Illustration,
    /// The front and the back of the battle model.
    Battle,
    /// The model in the base.
    Base,
    Dynamic,
    /// A picture of an album.
    Picture,
    /// A whole bundle.
    #[default]
    Bundle,
}

impl PartKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Illustration => "illustration",
            Self::Battle => "battle",
            Self::Base => "base",
            Self::Dynamic => "dynamic",
            Self::Picture => "picture",
            Self::Bundle => "bundle",
        }
    }

    /// The kinds an outfit is made of.
    fn of_outfit(role: &str) -> Option<Self> {
        [Self::Illustration, Self::Battle, Self::Base, Self::Dynamic].into_iter().find(|kind| kind.as_str() == role)
    }
}

/// The elite stage a picture of the default look belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Stage {
    #[serde(rename = "1")]
    Default,
    #[serde(rename = "1+")]
    Elite1,
    #[serde(rename = "2")]
    Elite2,
}

impl Stage {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "1",
            Self::Elite1 => "1+",
            Self::Elite2 => "2",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Default, Self::Elite1, Self::Elite2].into_iter().find(|stage| stage.as_str() == text)
    }
}

/// A resource as grouping looks at it. `target` is the name the loader gives it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Resource<'a> {
    pub bundle: &'a str,
    pub target: &'a str,
    /// The outfits whose prefabs use the resource, empty when that is not known.
    pub aliases: &'a [String],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceGroup {
    pub key: String,
    pub bundle: String,
    pub kind: PartKind,
    pub skin: String,
    pub stage: Option<Stage>,
    pub picture: Option<String>,
    /// Indexes of the resources that were given.
    pub resources: Vec<usize>,
}

/// What a version holds of one part.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BundlePart {
    pub key: String,
    pub bundle: String,
    pub kind: PartKind,
    pub skin: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<Stage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    pub enabled: bool,
    pub targets: Vec<String>,
    /// The game's own name of the bundle, once names are known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_name: Option<String>,
}

/// A bundle and the name a loose file has in it, inferred from the file's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LooseBinding {
    pub bundle: String,
    pub target: String,
}

/// A bundle's path in the one spelling it is compared in, without the content mark of its file
/// name. Nothing for text that is no path of a bundle.
pub fn logical_key(bundle: &str) -> Option<String> {
    let _ = bundle;
    todo!()
}

/// A part's key in its one spelling, nothing when it is not valid.
pub fn selection_key(value: &str) -> Option<String> {
    let _ = value;
    todo!()
}

/// The bundle of a part's key.
pub fn bundle_of(key: &str) -> Option<String> {
    let mut key = selection_key(key)?;
    key.truncate(key.find("::").unwrap_or(key.len()));
    Some(key)
}

/// The key that stood for every stage of the default look's artwork before the stages had keys
/// of their own. Nothing for any other key.
pub fn merged_key(key: &str) -> Option<String> {
    let _ = key;
    todo!()
}

/// The picture of an album a texture belongs to. Its mask is part of the same picture.
pub fn picture_name(target: &str) -> String {
    art::without_mask(&art::texture_name(target)).to_owned()
}

/// The route of a loose file by its name, for older folders without a manifest. Only for
/// recognizable resources.
pub fn loose_binding(target: &str) -> Option<LooseBinding> {
    let _ = target;
    todo!()
}

/// Sorts resources into parts, in the order their bundles and parts first appear.
pub fn group_resources(resources: &[Resource<'_>]) -> Vec<ResourceGroup> {
    let _ = (resources, &*OUTFIT, &*STAGED, &*ALBUM, HashMap::<String, usize>::new());
    todo!()
}
