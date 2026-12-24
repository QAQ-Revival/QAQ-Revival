//! Names and tags for many Mods, one after the other.

use std::{
    collections::BTreeSet,
    sync::{Mutex, PoisonError},
};

use super::{
    metadata::{self, ModMetaPatch},
    naming::{self, MissingTags, NamingTarget},
    publish,
};
use crate::{
    mods::{library, metadata as store},
    prelude::*,
};

/// The Mods that were named since the program started. Those with tags count as done as well.
static NAMED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn named<R>(work: impl FnOnce(&mut BTreeSet<PathBuf>) -> R) -> R {
    work(&mut NAMED.lock().unwrap_or_else(PoisonError::into_inner))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NamingCandidate {
    pub target: NamingTarget,
    pub done: bool,
}

/// The Mods of some characters. A character that cannot be read has none.
pub fn candidates(game_id: &str, characters: &[String]) -> Vec<NamingCandidate> {
    let done = named(|named| named.clone());
    let mut found = Vec::new();
    for character in characters {
        let Ok(list) = library::list_mods(character) else { continue };
        found.extend(list.mods.into_iter().map(|listed| {
            let done = done.contains(&listed.path) || !listed.tags.is_empty();
            let target = NamingTarget {
                game_id: game_id.into(),
                character_name: character.clone(),
                mod_name: listed.name,
                path: listed.path,
            };
            NamingCandidate { target, done }
        }));
    }
    found
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NamedMod {
    /// The first suggestion.
    pub name: String,
    pub tags: Vec<String>,
    pub missing_tags: Option<MissingTags>,
}

/// Suggests names and tags for one Mod and adds the tags to it. Nothing when only Mods with a
/// picture are wanted and this one has none.
pub fn name_mod(target: &NamingTarget, pool: &[String], images_only: bool) -> Result<Option<NamedMod>> {
    let cover = publish::mod_preview(&target.path).unwrap_or_default();
    if images_only && cover.is_none() {
        return Ok(None);
    }
    let answer = naming::suggest_names(target, pool, cover)?;
    let tags = answer.suggestions.tags;
    if !tags.is_empty() {
        let mut all = store::read_mod_tags(&target.path);
        for tag in &tags {
            if !all.contains(tag) {
                all.push(tag.clone());
            }
        }
        metadata::set_mod_meta(&target.path, ModMetaPatch { tags: Some(all), ..Default::default() })?;
    }
    named(|named| named.insert(target.path.clone()));
    let name = answer.suggestions.groups.first().and_then(|group| group.items.first());
    let name = name.map(|name| name.full_name.clone()).unwrap_or_default();
    Ok(Some(NamedMod { name, tags, missing_tags: answer.missing_tags }))
}

/// Counts Mods without tags as not done again.
pub fn forget_named() {
    named(BTreeSet::clear);
}

pub fn any_named() -> bool {
    named(|named| !named.is_empty())
}
