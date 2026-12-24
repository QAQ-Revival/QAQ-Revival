//! The in-game keys of a game's Mod loaders, for keyboards without F10, F11 or Insert.

use crate::prelude::*;

/// Whose keys: those of `d3dx.ini`, or EFF's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HotkeyLoader {
    Xxmi,
    Eff,
}

/// A key and the modifiers held with it. `key` is a `KeyboardEvent.code`: `KeyR`, `F10`, `Numpad0`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    #[serde(rename = "code")]
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HotkeyGroup {
    Common,
    Debug,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyRow {
    pub id: String,
    /// The name of a key only the file names; the others are `settings.hotkeys.rows.<id>`.
    pub name: Option<String>,
    pub group: HotkeyGroup,
    pub value: String,
    pub default_value: String,
    pub customized: bool,
    /// False for a hunting key while hunting is off.
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderHotkeys {
    pub loader: HotkeyLoader,
    pub available: bool,
    pub file: PathBuf,
    /// The file the manager writes changes of `d3dx.ini`'s keys to.
    pub overrides: Option<PathBuf>,
    pub hunting: bool,
    pub rows: Vec<HotkeyRow>,
}

pub fn status(_game_id: &str, _loader: HotkeyLoader) -> Result<LoaderHotkeys> {
    todo!()
}

/// Binds a key, or restores the loader's own one.
pub fn set(_game_id: &str, _loader: HotkeyLoader, _id: &str, _chord: Option<&Chord>) -> Result<LoaderHotkeys> {
    todo!()
}

/// The keys that reload the game's Mods in 3DMigoto's words, when they are not plain F10, which is pressed by default.
/// `loaded_key` is the key a running EFMR reports. Fails when EFMR's options cannot be read or its key not be pressed.
pub fn custom_reload_keys(_game_id: &str, _loaded_key: Option<&str>) -> Result<Option<String>> {
    todo!()
}

/// The keys that reload EFF's Mods, in 3DMigoto's words.
pub fn companion_reload_keys() -> Option<String> {
    todo!()
}
