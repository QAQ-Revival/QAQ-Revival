//! The Mod loaders `games::definitions` declares, at work: which are there and switched on, what
//! their Mods count to, and the service behind every loader that does not own the game's Mod
//! folder right now.
//!
//! A game may declare several primary loaders (Endfield: EFMR and EFMI). The game configuration's
//! `primaryLoader` names the *current* one: it owns the game's Mod folder
//! (`games::settings::mods_path` follows it), the game's own launch starts it and its switch is the
//! `disabledLoaders` entry. The others are *parked*: listed with their switch off, their Mods shown
//! on the Mods page like a companion loader's through a folder service made here, and left out of
//! launches. Switching a parked one on makes it the current one.

use std::{collections::BTreeMap, sync::Arc};

use super::preview_gallery::PreviewOptions;
use crate::{
    characters::directories::{CharacterEntry, LoaderCounts, ModCounts},
    prelude::*,
};

/// A Mod of a loader other than the current one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoaderMod {
    /// The folder's name without a prefix.
    pub folder: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub eff: Option<EffMod>,
}

/// What `mod.ini` of an EFF Mod says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffMod {
    pub id: Option<String>,
    pub format: Option<String>,
    pub keys: Vec<String>,
    pub key_switch: bool,
}

/// Files a loader keeps beside a Mod, by their path below it, as presets record them.
pub type ModState = BTreeMap<String, String>;

/// A Mod another loader took over from an import.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdoptedMod {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RestoredStates {
    pub restored: usize,
    /// Left alone because the game is running.
    pub skipped: usize,
}

/// Offered to loaders that can start the game themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartGame {
    /// The official launcher's `Games.exe`, which has to be the game's parent.
    pub launch_parent: PathBuf,
}

/// The service behind a loader. A *companion* (a loader that is not primary) implements all of it;
/// a primary one only [`activate`](Self::activate).
pub trait LoaderService: Send + Sync {
    /// Runs before a parked primary loader becomes the current one. EFMR installs itself here.
    fn activate(&self) -> Result<()> {
        Ok(())
    }
    fn installed(&self) -> bool {
        true
    }
    fn is_enabled(&self) -> bool {
        false
    }
    fn set_enabled(&self, _enabled: bool) -> Result<()> {
        Ok(())
    }
    /// Fails for a name this loader cannot hold.
    fn character_mods(&self, _character_name: &str) -> Result<Vec<LoaderMod>> {
        Ok(Vec::new())
    }
    /// The Mod of that name, which may end in `suffix` where another loader has one of the same name.
    fn resolve_character_mod(&self, _character_name: &str, _name: &str, _suffix: &str) -> Result<Option<LoaderMod>> {
        Ok(None)
    }
    fn set_character_mod_enabled(&self, _item: &LoaderMod, _enabled: bool) -> Result<()> {
        Ok(())
    }
    /// Moves the Mod to the recycle bin.
    fn remove_character_mod(&self, _item: &LoaderMod) -> Result<()> {
        Ok(())
    }
    /// Takes an imported Mod into this loader's own folder when it recognises it.
    fn adopt_imported(&self, _character_name: &str, _dir: &Path, _name: &str) -> Result<Option<AdoptedMod>> {
        Ok(None)
    }
    /// The state a preset records beside an enabled Mod; empty when there is none.
    fn read_mod_state(&self, _item: &LoaderMod) -> ModState {
        ModState::new()
    }
    fn restore_mod_states(&self, _states: &[(LoaderMod, ModState)]) -> Result<RestoredStates> {
        Ok(RestoredStates::default())
    }
    /// Gets ready for a launch; does nothing while it is off. True when it started the game itself,
    /// which it may do only when `start_game` is offered.
    fn prepare_launch(&self, _start_game: Option<&StartGame>) -> Result<bool> {
        Ok(false)
    }
    fn cancel_launch(&self) {}
}

/// Puts the service of a declared loader to work. Register at start-up; a second registration
/// replaces the first.
pub fn register(_game_id: &str, _loader_id: &str, _service: impl LoaderService + 'static) -> Result<()> {
    todo!()
}

/// Where a loader keeps its Mods, whether or not it is the current one. Empty when it is not set.
pub fn loader_mods_root(_game_id: &str, _loader_id: &str) -> PathBuf {
    todo!()
}

/// A loader as the interface lists it. One entry means there is nothing to tell apart.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LoaderInfo {
    pub id: String,
    pub label: String,
    /// The current primary loader.
    pub primary: bool,
    pub switchable: bool,
    pub enabled: bool,
}

/// The loaders of a game that are there, in the order the interface lists them.
pub fn describe(_game_id: &str) -> Vec<LoaderInfo> {
    todo!()
}

/// Whether a launch loads the current primary loader.
pub fn primary_enabled(_game_id: &str) -> bool {
    todo!()
}

/// Switches a loader. A parked primary one that is switched on takes over from the current one.
pub fn set_enabled(_game_id: &str, _loader_id: &str, _enabled: bool) -> Result<()> {
    todo!()
}

/// The marks of the current primary loader's Mods.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrimaryFields {
    /// Id and label, `None` while it is the only loader.
    pub loader: Option<(String, String)>,
    /// Its Mods are Unreal packages, which have no scripts.
    pub pak: bool,
}

pub fn primary_fields(_game_id: &str) -> PrimaryFields {
    todo!()
}

/// Counts the characters of one list. It looks at each loader's folder once, so make a new one
/// for every list.
#[derive(Clone, Debug, Default)]
pub struct CountPlan(());

impl CountPlan {
    pub fn new(_game_id: &str) -> Self {
        todo!()
    }

    /// A character's counts in total and per loader, from the current primary loader's `own`.
    /// The list is empty while the game has a single loader.
    pub fn counts(&self, _character_name: &str, _own: ModCounts) -> (ModCounts, Vec<LoaderCounts>) {
        todo!()
    }
}

/// The entries of a character list with the counts of all loaders, the form lists show and sort by.
pub fn with_counts(_entries: Vec<CharacterEntry>, _game_id: &str) -> Vec<CharacterEntry> {
    todo!()
}

/// A Mod of another loader that an action on the Mods page addresses.
#[derive(Clone)]
pub struct Route {
    pub loader_id: String,
    pub loader_label: String,
    pub service: Arc<dyn LoaderService>,
    pub item: LoaderMod,
}

/// The other loader's Mod a name means. A Mod of the current loader with that name wins.
/// `primary_character_dir` is the character's folder in the current library.
pub fn route(
    _game_id: &str,
    _character_name: &str,
    _mod_name: &str,
    _primary_character_dir: Option<&Path>,
) -> Option<Route> {
    todo!()
}

/// A Mod of another loader with the name it is listed under. One named like a Mod already listed
/// carries its loader's name as a suffix.
#[derive(Clone, Debug, PartialEq)]
pub struct CompanionMod {
    pub name: String,
    pub loader_id: String,
    pub loader_label: String,
    /// The loader is a parked primary one.
    pub parked: bool,
    pub item: LoaderMod,
}

/// A character's Mods of the other loaders. `taken` are the names already listed.
pub fn companion_mods(
    _game_id: &str,
    _character_name: &str,
    _primary_character_dir: Option<&Path>,
    _taken: impl IntoIterator<Item = String>,
) -> Vec<CompanionMod> {
    todo!()
}

/// A companion may check the files beside a Mod, so the choice of a picture is kept outside it.
pub fn preview_options(_loader_id: &str, _mod_dir: &Path) -> PreviewOptions {
    todo!()
}

/// An import that went to another loader.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdoptedImport {
    pub loader_id: String,
    pub loader_label: String,
    pub name: String,
    pub path: PathBuf,
}

/// Gives an imported Mod to the first companion that recognises it, or to the loader the user
/// picked, which must take it. `None` when the current loader keeps it.
pub fn adopt_imported(
    _game_id: &str,
    _character_name: &str,
    _dir: &Path,
    _name: &str,
    _loader_id: Option<&str>,
) -> Result<Option<AdoptedImport>> {
    todo!()
}

/// Gets every other loader that is on ready for a launch; when one fails none of them waits for
/// the game. `start_game` is offered until a loader started the game itself, and the answer says
/// whether one did.
pub fn prepare_launch(_game_id: &str, _start_game: Option<&StartGame>) -> Result<bool> {
    todo!()
}

pub fn cancel_launch(_game_id: &str) {
    todo!()
}

/// What a preset records of one loader beside the primary one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PresetLoader {
    pub label: String,
    pub mods: Vec<PresetLoaderMod>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PresetLoaderMod {
    pub character_name: String,
    pub mod_name: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub state: ModState,
}

/// The enabled Mods and their state of every installed companion, by loader id.
pub fn snapshot_preset_loaders(_game_id: &str) -> BTreeMap<String, PresetLoader> {
    todo!()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetLoaderResults {
    pub enabled: usize,
    pub disabled: usize,
    pub missing: usize,
    pub errors: Vec<String>,
    pub states_restored: usize,
    pub states_skipped: usize,
    /// Labels of the loaders whose state could not be restored now.
    pub skipped_loaders: Vec<String>,
    /// Label and count of the loaders that had Mods switched off.
    pub disabled_by_loader: Vec<(String, usize)>,
}

/// Puts each recorded companion's Mods back as recorded. Mods of a character for which `skip`
/// holds are switched off. `None` leaves every loader as it is; with `disable_all` every Mod of
/// every companion goes off and the state beside it stays.
pub fn apply_preset_loaders(
    _game_id: &str,
    _recorded: Option<&BTreeMap<String, PresetLoader>>,
    _skip: &dyn Fn(&str) -> bool,
    _disable_all: bool,
) -> Result<PresetLoaderResults> {
    todo!()
}
