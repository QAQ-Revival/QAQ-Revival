//! The names filing a package needs: operators by their id, each operator's outfits, and the
//! game's story index with its tables where it has been read.

use std::{collections::BTreeMap, sync::Arc};

use super::story_index::StoryCatalogue;

#[derive(Clone, Debug, Default)]
pub struct Outfit {
    pub name_zh: String,
    pub name: String,
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Names {
    /// Display names by `char_…` id.
    pub operators: BTreeMap<String, String>,
    /// Outfits by display name.
    pub sections: BTreeMap<String, Vec<Outfit>>,
    pub index: Option<Arc<StoryCatalogue>>,
}

/// The names as of now. `index` is the game's catalogue where it has been read.
pub fn context(_index: Option<Arc<StoryCatalogue>>) -> Arc<Names> {
    todo!()
}
