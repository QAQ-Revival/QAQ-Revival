//! How many parts an operator has and how many of them a Mod supplies.

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use regex::Regex;

use super::layout;
use crate::{
    characters::{
        directories::{CharacterEntry, CharacterParts},
        inventory::Listings,
    },
    mods::store,
    prelude::*,
};

/// A part's key and whether a version of it is enabled.
type Version = (String, bool);

/// The parts of every version of a library, for counting many operators at once.
pub struct Roster {
    library: PathBuf,
    /// By the character's folder.
    local: HashMap<PathBuf, Vec<Version>>,
    /// Story portraits by the operator they show, wherever they are filed.
    portraits: HashMap<String, Vec<Version>>,
}

impl Roster {
    pub fn new(library: &Path, listings: &Listings) -> Result<Self> {
        static PORTRAIT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^avg/characters/(?:avg(?:new)?|char)_([0-9]+_[a-z0-9]+)_[0-9]+\.ab$").expect("a valid pattern")
        });
        let keys: HashMap<String, String> = store::with(|database| {
            let mut query = database.prepare_cached("SELECT owner,value FROM preferences WHERE field='arknights-part'")?;
            let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })?;
        let mut portraits = HashMap::<String, Vec<Version>>::new();
        let mut local = HashMap::new();
        for (root, listing) in listings {
            let versions: Vec<Version> = listing
                .mods
                .iter()
                .map(|version| {
                    let key = keys.get(&store::owner(&version.path)).filter(|key| !key.is_empty()).cloned();
                    (key.unwrap_or_else(|| format!("?{}", layout::part_label(&version.mod_name))), version.enabled)
                })
                .collect();
            for version in &versions {
                if let Some(found) = PORTRAIT.captures(&version.0) {
                    portraits.entry(format!("char_{}", &found[1])).or_default().push(version.clone());
                }
            }
            local.insert(root.clone(), versions);
        }
        Ok(Self { library: library.to_owned(), local, portraits })
    }

    /// The parts of one character, nothing for a character that is no operator. `originals` are
    /// the game's own parts by operator id, see [`super::preview::operator_catalogue`].
    pub fn parts(&self, entry: &CharacterEntry, aliases: &[String], originals: &HashMap<String, Vec<String>>) -> Option<CharacterParts> {
        static OPERATOR: LazyLock<Regex> =
            LazyLock::new(|| Regex::new("char_[0-9]+_[a-z0-9]+").expect("a valid pattern"));
        if entry.root.parent() != Some(&layout::operator_base(&self.library)) {
            return None;
        }
        let mut seen = HashSet::new();
        let ids: Vec<String> = aliases
            .iter()
            .flat_map(|alias| OPERATOR.find_iter(&alias.to_lowercase()).map(|id| id.as_str().to_owned()).collect::<Vec<_>>())
            .filter(|id| seen.insert(id.clone()))
            .collect();
        let mut seen = HashSet::new();
        let original_parts: Vec<String> =
            ids.iter().filter_map(|id| originals.get(id)).flatten().filter(|key| seen.insert(*key)).cloned().collect();
        let own = self.local.get(&entry.root).into_iter();
        let versions = own.chain(ids.iter().filter_map(|id| self.portraits.get(id))).flatten();
        let (part_count, enabled_part_count) =
            count(&original_parts, versions.map(|(key, enabled)| (key.as_str(), *enabled)));
        Some(CharacterParts { part_count, enabled_part_count, original_parts })
    }
}

/// Counts parts once each: the game's own with those of versions, given by key and whether they
/// are enabled, and those a version supplies. One enabled version occupies one part, whatever
/// number of pages it has.
pub fn count<'a>(originals: &'a [String], versions: impl IntoIterator<Item = (&'a str, bool)>) -> (usize, usize) {
    let mut all: HashSet<&str> = originals.iter().map(String::as_str).collect();
    let mut enabled = HashSet::new();
    for (key, active) in versions {
        all.insert(key);
        // What the loader cannot take supplies nothing.
        if active && !key.starts_with('?') && !key.starts_with("audio/") {
            enabled.insert(key);
        }
    }
    (all.len(), enabled.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_counts_once_and_unknown_ones_are_never_in_use() {
        let originals = ["a".to_owned(), "b".to_owned()];
        let versions = [("a", true), ("a", false), ("c", true), ("?raw", true), ("audio/x", true)];
        assert_eq!(count(&originals, versions), (5, 2));
    }
}
