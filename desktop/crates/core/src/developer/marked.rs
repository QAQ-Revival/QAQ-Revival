//! Mods a developer marked, kept in `markedMods` by game, character and Mod.

use std::fs;

use crate::{dialogs, prelude::*};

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

/// A Mod that [`migrate`] moved out of the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MigratedMod {
    pub game_id: String,
    pub character_name: String,
    pub mod_name: String,
    pub original_path: PathBuf,
    pub current_path: PathBuf,
}

/// How one Mod of a migration went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Migration {
    pub mod_name: String,
    pub destination: Option<PathBuf>,
    pub error: Option<String>,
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

/// Asks for the folder [`migrate`] moves to and remembers it.
pub fn select_migration_folder() -> Result<Option<PathBuf>> {
    let last = config::read(|config| config.text("lastMigrateTarget"));
    let desktop = std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Desktop"));
    let folder = dialogs::pick_folder(&dialogs::PickOptions {
        title: t!("backend.developer.marked.chooseMigrationDestination"),
        default_path: if last.is_empty() { desktop } else { Some(last.into()) },
        ..Default::default()
    });
    if let Some(folder) = &folder {
        config::update(|config| {
            config.set("lastMigrateTarget", folder);
            Ok(())
        })?;
    }
    Ok(folder)
}

/// Moves the marked Mods of a game into a folder and forgets the marks.
pub fn migrate(game_id: &str, destination: &Path) -> Result<Vec<Migration>> {
    let mut moved = Vec::new();
    let mut results = Vec::new();
    for entry in config::read(|config| entries(config, game_id)) {
        let source = entry.original_path.filter(|source| source.exists());
        let result = match source.as_deref().and_then(|source| Some((source, source.file_name()?))) {
            None => Err(t!("backend.developer.marked.sourcePathMissing")),
            Some((source, name)) => {
                let target = destination.join(name);
                fs::rename(source, &target).map(|()| (source.to_owned(), target)).map_err(|error| error.to_string())
            }
        };
        let mut migration = Migration { mod_name: entry.name.clone(), ..Default::default() };
        match result {
            Ok((original_path, current_path)) => {
                migration.destination = Some(current_path.clone());
                let (character_name, mod_name) = (entry.character_name, entry.name);
                moved.push(MigratedMod { game_id: game_id.into(), character_name, mod_name, original_path, current_path });
            }
            Err(error) => migration.error = Some(error),
        }
        results.push(migration);
    }
    config::update(|config| {
        let mut migrated = config.value("migratedMods").as_array().cloned().unwrap_or_default();
        for entry in &moved {
            migrated.push(serde_json::to_value(entry)?);
        }
        config.set("migratedMods", migrated);
        if let Some(games) = config.fields_mut().get_mut("markedMods").and_then(Value::as_object_mut) {
            games.shift_remove(game_id);
        }
        Ok(())
    })?;
    Ok(results)
}

fn restore(entry: &MigratedMod) -> Result<()> {
    ensure!(entry.current_path.exists(), t!("backend.developer.marked.currentPathMissing"));
    if let Some(folder) = entry.original_path.parent() {
        fs::create_dir_all(folder)?;
    }
    Ok(fs::rename(&entry.current_path, &entry.original_path)?)
}

/// Moves migrated Mods back, of one game or of all.
pub fn migrate_back(game_id: Option<&str>) -> Result<Vec<Migration>> {
    let mut restored = Vec::new();
    let mut results = Vec::new();
    for entry in migrated_mods(game_id) {
        let error = restore(&entry).err().map(|error| error.to_string());
        let destination = error.is_none().then(|| entry.original_path.clone());
        results.push(Migration { mod_name: entry.mod_name.clone(), destination, error });
        if results.last().is_some_and(|result| result.error.is_none()) {
            restored.push(entry);
        }
    }
    if !restored.is_empty() {
        config::update(|config| {
            if let Some(entries) = config.fields_mut().get_mut("migratedMods").and_then(Value::as_array_mut) {
                entries.retain(|entry| MigratedMod::deserialize(entry).map_or(true, |entry| !restored.contains(&entry)));
            }
            Ok(())
        })?;
    }
    Ok(results)
}

pub fn migrated_mods(game_id: Option<&str>) -> Vec<MigratedMod> {
    let mut entries: Vec<MigratedMod> = config::read(|config| {
        let entries = config.value("migratedMods").as_array().into_iter().flatten();
        entries.filter_map(|entry| MigratedMod::deserialize(entry).ok()).collect()
    });
    entries.retain(|entry| game_id.is_none_or(|game_id| entry.game_id == game_id));
    entries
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
}
