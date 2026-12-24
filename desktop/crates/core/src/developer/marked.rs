//! Mods a developer marked, kept in `markedMods` by game, character and Mod.

use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MarkedMod {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_name: Option<String>,
    pub character_name: String,
    pub game_id: String,
    pub path: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marked_at: Option<String>,
}

/// Sent when marks changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkedModsChanged {
    pub game_id: String,
    pub character_name: String,
    /// Set by the overlay, which marks one Mod at a time.
    pub mod_name: Option<String>,
}

pub static MARKED_MODS_CHANGED: Topic<MarkedModsChanged> = Topic::new();

/// One mark as the configuration holds it. The overlay and older versions wrote fewer fields.
fn entry(game_id: &str, character_name: &str, key: &str, value: &Value) -> MarkedMod {
    let mut entry: MarkedMod = serde_json::from_value(value.clone()).unwrap_or_default();
    for (field, fallback) in [(&mut entry.name, key), (&mut entry.character_name, character_name), (&mut entry.game_id, game_id)] {
        if field.is_empty() {
            *field = fallback.to_owned();
        }
    }
    if entry.path.as_os_str().is_empty() {
        entry.path = entry.original_path.clone().unwrap_or_default();
    }
    entry
}

fn is_same_mod(key: &str, value: &Value, mod_name: &str) -> bool {
    key == mod_name || value["name"] == mod_name || value["originalName"] == mod_name
}

fn entries(config: &Config, game_id: &str) -> Vec<MarkedMod> {
    let characters = config.value("markedMods")[game_id].as_object().into_iter().flatten();
    characters
        .flat_map(|(character, mods)| mods.as_object().into_iter().flatten().map(move |item| (character, item)))
        .map(|(character, (key, value))| entry(game_id, character, key, value))
        .collect()
}

/// The marked Mods of a game that have a path, in the order they were marked.
pub fn marked_mods(game_id: &str) -> Vec<MarkedMod> {
    let mut entries = config::read(|config| entries(config, game_id));
    entries.retain(|entry| !entry.path.as_os_str().is_empty());
    entries
}

/// True when the name is a marked Mod's key, name or original name.
pub fn is_mod_marked(game_id: &str, character_name: &str, mod_name: &str) -> bool {
    config::read(|config| match config.value("markedMods")[game_id][character_name].as_object() {
        Some(mods) => mods.contains_key(mod_name) || mods.iter().any(|(key, value)| is_same_mod(key, value, mod_name)),
        None => false,
    })
}

fn object<'a>(parent: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let value = parent.entry(key).or_insert_with(|| json!({}));
    if !value.is_object() {
        *value = json!({});
    }
    value.as_object_mut().expect("made an object above")
}

fn add(config: &mut Config, entry: &MarkedMod) -> Result<()> {
    let games = object(config.fields_mut(), "markedMods");
    let mods = object(object(games, &entry.game_id), &entry.character_name);
    mods.insert(entry.name.clone(), serde_json::to_value(entry)?);
    Ok(())
}

fn remove(config: &mut Config, game_id: &str, character_name: &str, mod_name: &str) {
    let Some(games) = config.fields_mut().get_mut("markedMods").and_then(Value::as_object_mut) else { return };
    let Some(characters) = games.get_mut(game_id).and_then(Value::as_object_mut) else { return };
    let Some(mods) = characters.get_mut(character_name).and_then(Value::as_object_mut) else { return };
    mods.retain(|key, value| !is_same_mod(key, value, mod_name));
    if mods.is_empty() {
        characters.shift_remove(character_name);
    }
    if characters.is_empty() {
        games.shift_remove(game_id);
    }
}

fn notify(game_id: &str, character_name: &str, mod_name: Option<&str>) {
    MARKED_MODS_CHANGED.emit(MarkedModsChanged {
        game_id: game_id.into(),
        character_name: character_name.into(),
        mod_name: mod_name.map(str::to_owned),
    });
}

/// Marks a Mod now standing at `path` and tells the windows. The overlay names the Mod in the
/// event, so that only its card changes.
pub fn mark(game_id: &str, character_name: &str, mod_name: &str, path: &Path, from_overlay: bool) -> Result<()> {
    let entry = MarkedMod {
        name: mod_name.into(),
        original_name: None,
        character_name: character_name.into(),
        game_id: game_id.into(),
        path: path.into(),
        original_path: Some(path.into()),
        marked_at: Some(super::now()),
    };
    config::update(|config| add(config, &entry))?;
    notify(game_id, character_name, from_overlay.then_some(mod_name));
    Ok(())
}

pub fn unmark(game_id: &str, character_name: &str, mod_name: &str, from_overlay: bool) -> Result<()> {
    config::update(|config| {
        remove(config, game_id, character_name, mod_name);
        Ok(())
    })?;
    notify(game_id, character_name, from_overlay.then_some(mod_name));
    Ok(())
}

/// Takes over marks that older managers kept with the interface only. Those of other games wait
/// until their game is opened.
pub fn adopt_interface_marks(game_id: &str) -> Result<()> {
    const KEY: &str = "qaqm-marked-mods";
    let Some(mut kept) = prefs::json::<Map<String, Value>>(KEY) else { return Ok(()) };
    let known = marked_mods(game_id);
    let mut adopted = Vec::new();
    for (path, value) in &kept {
        let mark: MarkedMod = serde_json::from_value(value.clone()).unwrap_or_default();
        if mark.game_id != game_id {
            continue;
        }
        let is_known = known.iter().any(|entry| entry.path == Path::new(path));
        if !is_known && !mark.character_name.is_empty() && !mark.name.is_empty() {
            let path = PathBuf::from(path);
            adopted.push(MarkedMod { original_path: Some(path.clone()), path, ..mark });
        }
    }
    if !adopted.is_empty() {
        config::update(|config| adopted.iter().try_for_each(|entry| add(config, entry)))?;
    }
    let before = kept.len();
    kept.retain(|_, value| value["gameId"] != game_id);
    if kept.len() != before {
        prefs::set_json(KEY, &kept);
    }
    Ok(())
}

/// Removes the marks of Mods that were moved away, or of every Mod of a game.
pub fn forget(game_id: &str, names: Option<&[(String, String)]>) -> Result<()> {
    config::update(|config| {
        match names {
            Some(names) => names.iter().for_each(|(character, name)| remove(config, game_id, character, name)),
            None => {
                if let Some(games) = config.fields_mut().get_mut("markedMods").and_then(Value::as_object_mut) {
                    games.shift_remove(game_id);
                }
            }
        }
        Ok(())
    })?;
    notify(game_id, "__all__", None);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_found_by_any_of_their_names_and_leave_no_empty_containers() {
        let mut config = Config(Map::new());
        let entry = |name: &str| MarkedMod {
            name: name.into(),
            character_name: "陈千语".into(),
            game_id: "endfield".into(),
            path: format!("C:\\Mods\\{name}").into(),
            ..Default::default()
        };
        add(&mut config, &entry("a")).unwrap();
        add(&mut config, &entry("b")).unwrap();
        object(object(object(&mut config.0, "markedMods"), "endfield"), "陈千语")
            .insert("old".into(), json!({ "originalName": "DISABLED_old", "originalPath": "C:\\Mods\\old" }));
        let found = entries(&config, "endfield");
        assert_eq!(found.iter().map(|entry| entry.name.as_str()).collect::<Vec<_>>(), ["a", "b", "old"]);
        assert_eq!(found[2].path, Path::new("C:\\Mods\\old"));
        assert_eq!(config.value("markedMods")["endfield"]["陈千语"]["a"], json!({
            "name": "a", "characterName": "陈千语", "gameId": "endfield", "path": "C:\\Mods\\a"
        }));

        remove(&mut config, "endfield", "陈千语", "DISABLED_old");
        remove(&mut config, "endfield", "陈千语", "a");
        assert_eq!(entries(&config, "endfield").len(), 1);
        remove(&mut config, "endfield", "nobody", "b");
        remove(&mut config, "endfield", "陈千语", "b");
        assert_eq!(config.value("markedMods"), &json!({}));
    }

    #[test]
    fn marks_older_managers_kept_with_the_interface_are_taken_over_once() {
        let _exclusive = crate::support::testing::exclusive();
        let mark = |name: &str, game: &str| json!({ "name": name, "characterName": "C", "gameId": game, "markedAt": "T" });
        let stored = json!({ "C:\\a": mark("a", "marks-x"), "C:\\b": mark("b", "marks-y"), "C:\\c": { "gameId": "marks-x" } });
        prefs::set_json("qaqm-marked-mods", &stored);
        adopt_interface_marks("marks-x").unwrap();
        let found = marked_mods("marks-x");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].path.as_path(), found[0].marked_at.as_deref()), (Path::new("C:\\a"), Some("T")));
        let left: Map<String, Value> = prefs::json("qaqm-marked-mods").unwrap();
        assert_eq!(left.keys().collect::<Vec<_>>(), ["C:\\b"], "other games wait for their turn");

        mark_and_check();
        forget("marks-x", None).unwrap();
        assert!(marked_mods("marks-x").is_empty());
        prefs::remove("qaqm-marked-mods");
    }

    fn mark_and_check() {
        mark("marks-x", "C", "new", Path::new("C:\\new"), false).unwrap();
        assert!(is_mod_marked("marks-x", "C", "new") && !is_mod_marked("marks-x", "D", "new"));
        unmark("marks-x", "C", "a", false).unwrap();
        assert_eq!(marked_mods("marks-x").len(), 1);
    }
}
