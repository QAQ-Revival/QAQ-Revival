//! The names filing a package needs: operators by their id, each operator's outfits, and the
//! game's story index with its tables where it has been read.

use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use indexmap::IndexMap;
use regex::Regex;

use super::{GAME, operators, story_index::StoryCatalogue};
use crate::characters::{
    catalog::{self, CharacterConfig},
    skins,
};

#[derive(Clone, Debug, Default)]
pub struct Outfit {
    pub name_zh: String,
    pub name: String,
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Names {
    /// Display names by `char_…` id.
    pub operators: IndexMap<String, String>,
    /// Outfits by display name.
    pub sections: IndexMap<String, Vec<Outfit>>,
    pub index: Option<Arc<StoryCatalogue>>,
}

impl Names {
    fn learn(&mut self, id: String, name: String) {
        if id.is_empty() || name.is_empty() || self.operators.contains_key(&id) {
            return;
        }
        self.sections.entry(name.clone()).or_insert_with(|| {
            let sections = skins::official_sections(&name, GAME).into_iter();
            sections.map(|it| Outfit { name_zh: it.name_zh, name: it.name, aliases: it.aliases }).collect()
        });
        self.operators.insert(id, name);
    }
}

fn build(config: &CharacterConfig, index: Option<Arc<StoryCatalogue>>) -> Names {
    static ID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^char_[0-9]+_[a-z0-9]+$").expect("a valid pattern"));
    let mut names = Names::default();
    for pair in &config.character_name_map.pairs {
        for alias in std::iter::once(&pair.en).chain(&pair.aliases).filter(|alias| ID.is_match(alias)) {
            let known = catalog::mapping_entry(alias, GAME).map(|entry| entry.display_name);
            names.learn(alias.to_lowercase(), known.filter(|name| !name.is_empty()).unwrap_or_else(|| pair.zh.clone()));
        }
    }
    for (name, ids) in operators::EXTRA {
        for id in *ids {
            names.learn((*id).to_owned(), (*name).to_owned());
        }
    }
    // The game itself knows operators the catalogue has not been updated for.
    for (id, entry) in index.iter().flat_map(|index| &index.names.operators) {
        names.learn(id.clone(), entry.name.clone());
    }
    names.index = index;
    names
}

/// The names as of now. `index` is the game's catalogue where it has been read. The same `Arc`
/// until that or the roster changes.
pub fn context(index: Option<Arc<StoryCatalogue>>) -> Arc<Names> {
    static LAST: Mutex<Option<(Arc<CharacterConfig>, Arc<Names>)>> = Mutex::new(None);
    let config = catalog::character_config(GAME);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((roster, names)) = &*last {
        let same = match (&names.index, &index) {
            (Some(known), Some(index)) => Arc::ptr_eq(known, index),
            (None, None) => true,
            _ => false,
        };
        if same && Arc::ptr_eq(roster, &config) {
            return names.clone();
        }
    }
    let names = Arc::new(build(&config, index));
    *last = Some((config, names.clone()));
    names
}
