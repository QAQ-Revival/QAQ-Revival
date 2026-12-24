//! Tags, notes, titles and pins of installed Mods.
//!
//! A Mod's own `tags.json` gives the author's values. Edits are kept in the store and win, also
//! when they are empty. The Mod's folder is never written to.

use std::collections::BTreeMap;

use crate::prelude::*;

/// What is known about a Mod. The fields are those of `tags.json`; ones without a reader below
/// are reached through [`Metadata::fields`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metadata(pub Map<String, Value>);

impl Metadata {
    pub fn fields(&self) -> &Map<String, Value> {
        &self.0
    }
    /// The text of a field, empty when it is missing or not text.
    pub fn text(&self, name: &str) -> &str {
        self.0.get(name).and_then(Value::as_str).unwrap_or_default()
    }
    /// The title the user or the author gave.
    pub fn display_name(&self) -> &str {
        self.text("displayName")
    }
    /// A shorter title for a package one of our converters named, `importDisplayName`.
    pub fn import_display_name(&self) -> &str {
        self.text("importDisplayName")
    }
    pub fn notes(&self) -> &str {
        self.text("notes")
    }
    pub fn tags(&self) -> Vec<String> {
        todo!()
    }
    /// Names for keys, by ini section.
    pub fn hotkey_aliases(&self) -> BTreeMap<String, String> {
        todo!()
    }
    /// The manager's own block, `qaqm`.
    pub fn manager(&self) -> Option<&Map<String, Value>> {
        self.0.get("qaqm").and_then(Value::as_object)
    }
}

/// Never fails: what cannot be read is missing.
pub fn read_mod_metadata(_mod_dir: &Path) -> Metadata {
    todo!()
}

/// Sets fields; the others stay as they are. `json!({ "notes": "…" })`.
pub fn update_metadata(_mod_dir: &Path, _patch: Value) -> Result<()> {
    todo!()
}

pub fn read_mod_tags(mod_dir: &Path) -> Vec<String> {
    read_mod_metadata(mod_dir).tags()
}

/// Saves the tags without empty ones and returns them.
pub fn write_mod_tags(_mod_dir: &Path, _tags: &[String]) -> Result<Vec<String>> {
    todo!()
}

/// The pinned Mods of a character, the last pinned first.
pub fn pinned_mods(_character_name: &str, _game_id: &str) -> Vec<String> {
    todo!()
}

pub fn set_pinned_mods(_character_name: &str, _names: &[String], _game_id: &str) -> Result<()> {
    todo!()
}
