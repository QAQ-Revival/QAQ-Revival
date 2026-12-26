//! `config.json`, shared with the Electron manager.
//!
//! The file is kept as it was read: fields this version does not know survive a save. Typed
//! readers below cover the common fields; use [`Fields::value`] and [`Fields::set`] for the rest.
//!
//! ```ignore
//! let path = config::read(|config| config.active_game().map(|game| game.text("gamePath")));
//! config::update(|config| {
//!     config.set("uiZoom", 1.25);
//!     Ok(())
//! })?;
//! ```

use std::sync::{Arc, Mutex, PoisonError, RwLock};

use anyhow::Result;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use super::events::Topic;

/// Sent after a save, with the new configuration.
pub static CONFIG_CHANGED: Topic<Arc<Config>> = Topic::new();

/// Readers shared by the configuration and by one game's part of it.
pub trait Fields {
    fn fields(&self) -> &Map<String, Value>;
    fn fields_mut(&mut self) -> &mut Map<String, Value>;

    fn value(&self, name: &str) -> &Value {
        self.fields().get(name).unwrap_or(&Value::Null)
    }
    /// The text of a field, empty when it is missing or not text.
    fn text(&self, name: &str) -> String {
        self.value(name).as_str().unwrap_or_default().to_owned()
    }
    fn flag(&self, name: &str, default: bool) -> bool {
        self.value(name).as_bool().unwrap_or(default)
    }
    fn number(&self, name: &str) -> Option<f64> {
        self.value(name).as_f64()
    }
    /// The field as a type, or its default when missing or of another shape.
    fn get<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        T::deserialize(self.value(name)).unwrap_or_default()
    }
    fn has(&self, name: &str) -> bool {
        !self.value(name).is_null()
    }
    fn set(&mut self, name: &str, value: impl Serialize) {
        match serde_json::to_value(value) {
            Ok(value) => {
                self.fields_mut().insert(name.to_owned(), value);
            }
            Err(error) => log::error!("config field {name}: {error}"),
        }
    }
    fn unset(&mut self, name: &str) {
        self.fields_mut().shift_remove(name);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config(pub Map<String, Value>);

impl Fields for Config {
    fn fields(&self) -> &Map<String, Value> {
        &self.0
    }
    fn fields_mut(&mut self) -> &mut Map<String, Value> {
        &mut self.0
    }
}

/// One entry of `games`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameConfig(pub Map<String, Value>);

impl Fields for GameConfig {
    fn fields(&self) -> &Map<String, Value> {
        &self.0
    }
    fn fields_mut(&mut self) -> &mut Map<String, Value> {
        &mut self.0
    }
}

impl GameConfig {
    pub fn id(&self) -> String {
        self.text("id")
    }
}

impl Config {
    pub fn games(&self) -> Vec<GameConfig> {
        let games = self.value("games").as_array().map(Vec::as_slice).unwrap_or_default();
        games.iter().filter_map(Value::as_object).cloned().map(GameConfig).collect()
    }
    pub fn game(&self, id: &str) -> Option<GameConfig> {
        self.value("games")
            .as_array()?
            .iter()
            .filter_map(Value::as_object)
            .find(|fields| fields.get("id").and_then(Value::as_str).unwrap_or_default() == id)
            .cloned()
            .map(GameConfig)
    }
    pub fn active_game_id(&self) -> Option<String> {
        Some(self.text("activeGameId")).filter(|id| !id.is_empty())
    }
    pub fn active_game(&self) -> Option<GameConfig> {
        self.game(&self.active_game_id()?)
    }
    /// Changes one game in place. False when there is no such game.
    pub fn update_game(&mut self, id: &str, change: impl FnOnce(&mut GameConfig)) -> bool {
        let Some(Value::Array(games)) = self.0.get_mut("games") else { return false };
        for game in games {
            if let Value::Object(fields) = game
                && fields.get("id").and_then(Value::as_str) == Some(id)
            {
                let mut entry = GameConfig(std::mem::take(fields));
                change(&mut entry);
                *fields = entry.0;
                return true;
            }
        }
        false
    }
}

static CURRENT: RwLock<Option<Arc<Config>>> = RwLock::new(None);
static WRITER: Mutex<()> = Mutex::new(());

/// The configuration as of now. It does not change under the caller.
pub fn current() -> Arc<Config> {
    if let Some(config) = CURRENT.read().unwrap_or_else(PoisonError::into_inner).as_ref() {
        return config.clone();
    }
    // Reached by tests and tools that never called `initialize`.
    let config = Arc::new(super::config_file::load());
    CURRENT.write().unwrap_or_else(PoisonError::into_inner).get_or_insert(config).clone()
}

pub fn read<R>(reader: impl FnOnce(&Config) -> R) -> R {
    reader(&current())
}

/// Changes the configuration and saves it. When `change` or the save fails nothing changes.
/// Changes run one after another; do not call this from inside `change`.
pub fn update<R>(change: impl FnOnce(&mut Config) -> Result<R>) -> Result<R> {
    let writer = WRITER.lock().unwrap_or_else(PoisonError::into_inner);
    let before = current();
    let mut next = (*before).clone();
    let result = change(&mut next)?;
    if next != *before {
        super::config_file::save(&mut next)?;
        let next = Arc::new(next);
        *CURRENT.write().unwrap_or_else(PoisonError::into_inner) = Some(next.clone());
        drop(writer);
        CONFIG_CHANGED.emit(next);
    }
    Ok(result)
}

/// Loads the file and migrates it. Call it once, before anything reads the configuration.
pub fn initialize() -> Result<()> {
    let config = super::config_file::initialize()?;
    *CURRENT.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(config));
    Ok(())
}

pub fn file() -> std::path::PathBuf {
    super::paths::profile_dir().join("config.json")
}

/// 0 is normal; 1 and 2 drop effects, 3 also drops blur, wallpaper and the prewarmed overlay.
pub fn compatibility_level() -> u8 {
    read(|config| match config.number("compatibilityLevel") {
        Some(level) => level.round().clamp(0., 3.) as u8,
        None if config.flag("compatibilityMode", false) => 3,
        None => 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_game_changes_in_place_and_keeps_unknown_fields() {
        let Value::Object(fields) = json!({ "future": 1, "games": [{ "id": "a", "x": 1 }, { "id": "b" }] }) else {
            unreachable!()
        };
        let mut config = Config(fields);
        assert!(config.update_game("a", |game| game.set("gamePath", "C:\\a.exe")));
        assert!(!config.update_game("c", |_| {}));
        assert_eq!(config.game("a").unwrap().text("gamePath"), "C:\\a.exe");
        assert_eq!(config.game("b").unwrap().id(), "b");
        assert_eq!(config.game("c"), None);
        assert_eq!(config.value("future"), &json!(1));
        assert_eq!(config.value("games"), &json!([{ "id": "a", "x": 1, "gamePath": "C:\\a.exe" }, { "id": "b" }]));
    }
}
