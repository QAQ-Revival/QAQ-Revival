//! Tags, notes, titles and pins of installed Mods.
//!
//! A Mod's own `tags.json` gives the author's values. Edits are kept in the store and win, also
//! when they are empty. The Mod's folder is never written to.

use std::collections::BTreeMap;

use super::{arknights_import_labels as labels, store};
use crate::{characters::directories, prelude::*};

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
        // Other managers write each tag as an object with a name.
        let name = |tag: &Value| tag.as_str().or_else(|| tag.get("name")?.as_str()).map(str::to_owned);
        let tags = self.0.get("tags").and_then(Value::as_array);
        tags.into_iter().flatten().filter_map(name).filter(|tag| !tag.is_empty()).collect()
    }
    /// Names for keys, by ini section.
    pub fn hotkey_aliases(&self) -> BTreeMap<String, String> {
        let aliases = self.0.get("hotkeyAliases").and_then(Value::as_object);
        aliases
            .into_iter()
            .flatten()
            .filter_map(|(section, alias)| Some((section.clone(), alias.as_str()?.to_owned())))
            .filter(|(_, alias)| !alias.trim().is_empty())
            .collect()
    }
    /// The manager's own block, `qaqm`.
    pub fn manager(&self) -> Option<&Map<String, Value>> {
        self.0.get("qaqm").and_then(Value::as_object)
    }
}

/// The field of the store with what the user entered.
const EDITS: &str = "metadata";
/// The hash of a `tags.json` that an import took out of the Mod's folder.
pub(crate) const TAGS_SOURCE: &str = "tagsSource";

/// `tags.json` of a Mod and its hash.
fn author_values(mod_dir: &Path, owner: &str) -> Option<(Value, String)> {
    let file = mod_dir.join("tags.json");
    let (bytes, hash) = if file.exists() {
        let bytes = std::fs::read(file).ok()?;
        let hash = store::digest(&bytes);
        (bytes, hash)
    } else {
        let hash = store::text(owner, TAGS_SOURCE).ok()??;
        (store::load_bytes(&hash).ok()?, hash)
    };
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.is_object().then_some((value, hash))
}

fn edits(owner: &str) -> Map<String, Value> {
    store::json(owner, EDITS).unwrap_or_default()
}

/// Never fails: what cannot be read is missing.
pub fn read_mod_metadata(mod_dir: &Path) -> Metadata {
    let owner = store::owner(mod_dir);
    let mut labels = labels::Labels::default();
    let mut fields = Map::new();
    if let Some((author, hash)) = author_values(mod_dir, &owner) {
        if labels::known_batch(&author)
            && let Some(rule) = store::json(&owner, labels::FIELD)
        {
            labels = labels::present(&author, &hash, &labels::folder_name(mod_dir), &rule);
        }
        if let Value::Object(author) = author {
            fields = author;
        }
    }
    if labels.hide_tags {
        fields.insert("tags".into(), json!([]));
    }
    if labels.hide_notes {
        fields.insert("notes".into(), json!(""));
    }
    // What the user entered always wins, also when it is empty.
    fields.extend(edits(&owner));
    // These two belong to the verified import receipt alone. Neither tags.json nor an edit can
    // supply a substitute title.
    fields.shift_remove("importDisplayName");
    fields.shift_remove("importNameConflict");
    if !fields.contains_key("displayName") {
        if let Some(title) = labels.import_display_name {
            fields.insert("importDisplayName".into(), title.into());
        }
        if labels.import_name_conflict {
            fields.insert("importNameConflict".into(), true.into());
        }
    }
    Metadata(fields)
}

/// Sets fields; the others stay as they are. `json!({ "notes": "…" })`.
pub fn update_metadata(mod_dir: &Path, patch: Value) -> Result<()> {
    let Value::Object(patch) = patch else { bail!("Mod metadata has to be an object") };
    let owner = store::owner(mod_dir);
    store::transaction(|| {
        let mut edits = edits(&owner);
        edits.extend(patch);
        store::set_json(&owner, EDITS, &edits)
    })
}

pub fn read_mod_tags(mod_dir: &Path) -> Vec<String> {
    read_mod_metadata(mod_dir).tags()
}

/// Saves the tags without empty ones and returns them.
pub fn write_mod_tags(mod_dir: &Path, tags: &[String]) -> Result<Vec<String>> {
    let tags: Vec<String> = tags.iter().filter(|tag| !tag.is_empty()).cloned().collect();
    update_metadata(mod_dir, json!({ "tags": tags }))?;
    Ok(tags)
}

const PINNED: &str = "pinnedMods";

/// The names once each, without empty ones and those `keep` refuses.
fn clean_names<'a>(names: impl IntoIterator<Item = &'a str>, keep: impl Fn(&str) -> bool) -> Vec<String> {
    let mut clean: Vec<String> = Vec::new();
    for name in names.into_iter().map(str::trim) {
        if !name.is_empty() && keep(name) && !clean.iter().any(|known| known == name) {
            clean.push(name.to_owned());
        }
    }
    clean
}

/// Reads the pins, drops the ones `keep` refuses for good and returns the rest.
fn read_pinned(character_name: &str, game_id: &str, keep: impl Fn(&str) -> bool) -> Vec<String> {
    let saved = match directories::config_value(PINNED, character_name, game_id) {
        Ok((key, value)) => value.map(|value| (key, value)),
        Err(error) => {
            warn!("pinned Mods: {error:#}");
            None
        }
    };
    let Some((key, saved)) = saved else { return Vec::new() };
    let names = clean_names(saved.as_array().into_iter().flatten().filter_map(Value::as_str), keep);
    if saved != json!(names)
        && let Err(error) = save_pinned(&key, &names)
    {
        warn!("pinned Mods: {error:#}");
    }
    names
}

fn save_pinned(key: &str, names: &[String]) -> Result<()> {
    config::update(|config| {
        let mut pinned: Map<String, Value> = config.get(PINNED);
        if names.is_empty() {
            pinned.shift_remove(key);
        } else {
            pinned.insert(key.to_owned(), json!(names));
        }
        config.set(PINNED, pinned);
        Ok(())
    })
}

/// The pinned Mods of a character, the last pinned first.
pub fn pinned_mods(character_name: &str, game_id: &str) -> Vec<String> {
    read_pinned(character_name, game_id, |_| true)
}

/// Like [`pinned_mods`] for the Mods that are there. Pins of others are dropped for good.
pub(super) fn pinned_mods_among(character_name: &str, game_id: &str, available: &[&str]) -> Vec<String> {
    read_pinned(character_name, game_id, |name| available.contains(&name))
}

pub fn set_pinned_mods(character_name: &str, names: &[String], game_id: &str) -> Result<()> {
    let names = clean_names(names.iter().map(String::as_str), |_| true);
    if pinned_mods(character_name, game_id) == names {
        return Ok(());
    }
    let (key, _) = directories::config_value(PINNED, character_name, game_id)?;
    save_pinned(&key, &names)
}

/// Unpins a Mod that is gone from its character.
pub(super) fn unpin(character_name: &str, mod_name: &str, game_id: &str) -> Result<()> {
    let mut names = pinned_mods(character_name, game_id);
    if !names.iter().any(|name| name == mod_name) {
        return Ok(());
    }
    names.retain(|name| name != mod_name);
    set_pinned_mods(character_name, &names, game_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_win_over_the_authors_file_and_survive_a_switch() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path().join("DISABLED_Pack");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tags.json"), r#"{"tags":["a",{"name":"b"},""],"notes":"author","displayName":"Pack!","importDisplayName":"no"}"#).unwrap();
        let metadata = read_mod_metadata(&dir);
        assert_eq!((metadata.tags(), metadata.notes(), metadata.display_name()), (vec!["a".into(), "b".into()], "author", "Pack!"));
        assert_eq!(metadata.import_display_name(), "");
        update_metadata(&dir, json!({ "notes": "", "hotkeyAliases": { "Swap": "hair", "Empty": " " } })).unwrap();
        write_mod_tags(&dir, &["c".into(), String::new()]).unwrap();
        let enabled = folder.path().join("Pack");
        std::fs::rename(&dir, &enabled).unwrap();
        let metadata = read_mod_metadata(&enabled);
        assert_eq!((metadata.tags(), metadata.notes(), metadata.display_name()), (vec!["c".to_owned()], "", "Pack!"));
        assert_eq!(metadata.hotkey_aliases().into_iter().collect::<Vec<_>>(), [("Swap".to_owned(), "hair".to_owned())]);
    }

    #[test]
    fn a_tags_file_an_import_took_out_is_read_from_the_store() {
        let folder = tempfile::tempdir().unwrap();
        let owner = store::owner(folder.path());
        let hash = store::archive(&owner, "tags.json", br#"{"notes":"kept"}"#).unwrap();
        store::set(&owner, TAGS_SOURCE, hash).unwrap();
        assert_eq!(read_mod_metadata(folder.path()).notes(), "kept");
        std::fs::write(folder.path().join("tags.json"), "broken").unwrap();
        assert_eq!(read_mod_metadata(folder.path()), Metadata::default());
    }

    #[test]
    fn pin_names_are_cleaned() {
        assert_eq!(clean_names([" a", "b", "a", "", "c"], |name| name != "c"), ["a", "b"]);
    }
}
