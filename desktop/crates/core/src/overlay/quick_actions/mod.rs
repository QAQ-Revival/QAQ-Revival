//! Pausing every Mod of the game, and putting one character back in its original look. Both are
//! temporary and change no preset.
//!
//! EFMR hides all Mods itself; that state lives only in the game, and a reload or a new game shows
//! them again. The manager asks it through its control pipe, which also reports the real state, and
//! presses its shortcut only when the pipe cannot be reached. For every other loader the enabled
//! Mods are switched off through the regular Mod switch after the list of them was written down, and
//! a restore switches on exactly those again. A list that is still there when the manager starts (it
//! quit or crashed while paused) is restored then; what cannot be restored stays listed and the
//! overlay says so.
//!
//! Switching a Mod off must not cost its saved choices. EFMR keeps the values of disabled Mods, and
//! Arknights and Pak Mods have none in a loader file. 3DMigoto drops the variables of unloaded Mods
//! when it next saves, so there the manager has to be remembering them.

mod manager;
pub mod outfits;
mod store;
#[cfg(test)]
mod tests;

use std::{
    collections::HashSet,
    sync::{LazyLock, Mutex, PoisonError},
};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use self::{
    manager::Manager,
    store::{Entry, PausedMod, Slot, Store},
};
use crate::{
    characters::{directories, skins},
    games::{
        definitions,
        endfield::control_pipe::{ControlError, Failure, prefer_channel},
        settings,
    },
    support::{
        error::{Error, coded},
        paths,
    },
};

const EFMR: &str = "efmr";

/// How pausing all Mods works for the current game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PauseMode {
    /// EFMR hides them and reports the state.
    Channel,
    /// EFMR's key is pressed; the state is not known.
    Key,
    /// The Mods are switched off and on again.
    #[default]
    Files,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickStatus {
    pub game_id: String,
    pub all_mode: PauseMode,
    pub key: Option<String>,
    pub paused: bool,
    pub paused_count: usize,
    /// Characters in their original look.
    pub characters: Vec<String>,
    /// Mods an earlier pause switched off that could not be switched on again, or not now.
    pub interrupted: usize,
    /// Mods of this game can offer controls, see [`mod_controls`](super::mod_controls).
    pub controls: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickOutcome {
    /// EFMR hides or shows its Mods now.
    Channel { paused: bool },
    /// The key was pressed.
    Key { key: String },
    Paused { count: usize, failed: usize },
    /// `missing` Mods were removed or renamed since.
    Restored { count: usize, missing: usize },
}

/// What decides how a game is paused.
#[derive(Clone, Debug, Default)]
struct Info {
    loader_id: Option<String>,
    /// EFMR's shortcut that hides all Mods, or nothing when its options cannot be read.
    mods_key: Option<String>,
    /// Mods keep their choices while they are switched off.
    keeps_state: bool,
    running: bool,
}

/// What a pause does for the game's current loader.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Route {
    Key(String),
    KeyOff,
    KeyUnknown,
    Files,
    NeedsPersist,
}

impl Info {
    fn route(&self) -> Route {
        if self.loader_id.as_deref() == Some(EFMR) {
            return match self.mods_key.as_deref() {
                None => Route::KeyUnknown,
                Some("off") => Route::KeyOff,
                Some(key) => Route::Key(key.to_uppercase()),
            };
        }
        if self.keeps_state { Route::Files } else { Route::NeedsPersist }
    }
}

#[derive(Default)]
struct Switched {
    done: Vec<PausedMod>,
    missing: Vec<PausedMod>,
    failed: Vec<(PausedMod, Error)>,
}

type ControlResult<T> = std::result::Result<T, ControlError>;

/// EFMR or EFF in the running game.
trait Runtime {
    fn hidden(&self) -> ControlResult<bool>;
    /// Returns the state afterwards.
    fn set_hidden(&self, hidden: bool) -> ControlResult<bool>;
}

/// What the actions are done with; replaced in tests.
trait Environment {
    type Runtime: Runtime;
    fn inspect(&self, game_id: &str) -> Info;
    fn enabled_mods(&self, game_id: &str, character_name: Option<&str>) -> Result<Vec<PausedMod>>;
    /// Switches Mods without reloading the game. `owner` is the primary loader they belong to.
    fn set_mods(&self, game_id: &str, mods: &[PausedMod], enable: bool, owner: Option<&str>) -> Result<Switched>;
    fn reload(&self, game_id: &str) -> Result<()>;
    fn press_key(&self, key: &str) -> Result<()>;
    /// EFMR, when it is the game's loader.
    fn control(&self, game_id: &str) -> Option<Self::Runtime>;
    /// EFF beside it. One pause hides and shows both.
    fn companion(&self, game_id: &str) -> Option<Self::Runtime>;
    /// Asks whether Mods paused by an older version belong to this loader.
    fn confirm_owner(&self, loader: &str, mods: &[PausedMod]) -> bool;
    fn now(&self) -> String;
}

fn problem(code: &'static str) -> Error {
    coded(code, t!(format!("overlay.quick.errors.{code}")))
}

fn loader_changed() -> Error {
    coded("loaderChanged", t!("mods.presets.changedLoader"))
}

fn has_several_primaries(game_id: &str) -> bool {
    definitions::primary_loaders(game_id).nth(1).is_some()
}

struct QuickActions<E> {
    environment: E,
    store: Store,
    /// One action at a time.
    turn: Mutex<()>,
}

/// An answer that is needed before a toggle can go on.
struct Question {
    owner: String,
    label: &'static str,
    entry: Entry,
}

enum Toggle {
    Done(QuickOutcome),
    Ask(Question),
}

impl<E: Environment> QuickActions<E> {
    fn owner(&self, game_id: &str) -> Option<String> {
        if has_several_primaries(game_id) { self.environment.inspect(game_id).loader_id } else { None }
    }

    /// EFF and whether it hides its Mods. Nothing when it is not in this game. One without a pipe is
    /// an error, and the pause then goes by the key, which EFF obeys too.
    fn companion(&self, game_id: &str) -> ControlResult<Option<(E::Runtime, bool)>> {
        let Some(companion) = self.environment.companion(game_id) else { return Ok(None) };
        match companion.hidden() {
            Ok(hidden) => Ok(Some((companion, hidden))),
            Err(error) if error.failure == Failure::NotRunning => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Whether everything is hidden right now.
    fn hidden(&self, game_id: &str, control: &E::Runtime) -> ControlResult<bool> {
        let companion = self.companion(game_id)?;
        Ok(control.hidden()? && companion.is_none_or(|companion| companion.1))
    }

    fn status(&self, game_id: &str) -> Result<QuickStatus> {
        let record = self.store.game(game_id)?;
        let info = self.environment.inspect(game_id);
        // The restore stays offered while another loader is current; using it explains what to do.
        let control = if record.all.is_some() { None } else { self.environment.control(game_id) };
        // Without an answer the button falls back to the key and shows no state.
        let live = control.and_then(|control| self.hidden(game_id, &control).ok());
        let key = match info.route() {
            Route::Key(key) => Some(key),
            _ => None,
        };
        let elsewhere =
            |entry: &&Entry| entry.interrupted || has_several_primaries(game_id) && entry.primary_loader != info.loader_id;
        Ok(QuickStatus {
            game_id: game_id.to_owned(),
            all_mode: match live {
                Some(_) => PauseMode::Channel,
                None if record.all.is_none() && key.is_some() => PauseMode::Key,
                None => PauseMode::Files,
            },
            key,
            paused: live.unwrap_or(record.all.is_some()),
            paused_count: record.all.as_ref().map_or(0, |entry| entry.mods.len()),
            interrupted: record.entries().filter(elsewhere).map(|entry| entry.mods.len()).sum(),
            controls: info.loader_id.as_deref() == Some(EFMR) || self.environment.companion(game_id).is_some(),
            characters: record.characters.into_keys().collect(),
        })
    }

    fn pause_by_key(&self, info: &Info) -> Result<QuickOutcome> {
        let key = match info.route() {
            Route::Key(key) => key,
            Route::KeyOff => return Err(problem("keyOff")),
            Route::KeyUnknown => return Err(problem("keyUnknown")),
            Route::NeedsPersist | Route::Files => return Err(problem("needsPersist")),
        };
        if !info.running {
            return Err(problem("notRunning"));
        }
        self.environment.press_key(&key)?;
        Ok(QuickOutcome::Key { key })
    }

    fn pause_by_channel(&self, game_id: &str, control: &E::Runtime) -> ControlResult<QuickOutcome> {
        let companion = self.companion(game_id)?;
        let hide = !(control.hidden()? && companion.as_ref().is_none_or(|companion| companion.1));
        let paused = control.set_hidden(hide)?;
        if let Some((companion, _)) = companion {
            companion.set_hidden(hide)?;
        }
        Ok(QuickOutcome::Channel { paused })
    }

    fn pause(&self, game_id: &str, slot: Slot) -> Result<QuickOutcome> {
        let owner = self.owner(game_id);
        let character = match slot {
            Slot::All => None,
            Slot::Character(name) => Some(name),
        };
        let mods = self.environment.enabled_mods(game_id, character)?;
        if self.owner(game_id) != owner {
            return Err(loader_changed());
        }
        if mods.is_empty() {
            return Err(problem("nothing"));
        }
        // Written down before any switch moves, so an interrupted pause can still be undone.
        let mut entry = Entry {
            since: self.environment.now(),
            primary_loader: owner.clone(),
            mods,
            interrupted: false,
        };
        self.store.set(game_id, slot, Some(entry.clone()))?;
        let mut result = self.environment.set_mods(game_id, &entry.mods, false, owner.as_deref())?;
        let failed: HashSet<PausedMod> = result.failed.iter().map(|item| item.0.clone()).collect();
        entry.mods.retain(|item| !failed.contains(item));
        if entry.mods.is_empty() {
            self.store.set(game_id, slot, None)?;
            return Err(result.failed.swap_remove(0).1);
        }
        let count = entry.mods.len();
        if !failed.is_empty() {
            self.store.set(game_id, slot, Some(entry))?;
        }
        if self.owner(game_id) != owner {
            return Err(loader_changed());
        }
        self.environment.reload(game_id)?;
        Ok(QuickOutcome::Paused { count, failed: failed.len() })
    }

    /// `answer` is the question the user agreed to. At the start of the manager nobody is asked and
    /// the game, which reads its Mods when it starts, is not reloaded.
    fn restore(
        &self,
        game_id: &str,
        slot: Slot,
        mut entry: Entry,
        at_start: bool,
        answer: Option<Question>,
    ) -> Result<Toggle> {
        let owner = self.owner(game_id);
        if has_several_primaries(game_id) {
            let owner = owner.as_deref().unwrap_or_default();
            let Some(current) = definitions::game_loader(game_id, owner).filter(|loader| loader.primary) else {
                return Err(loader_changed());
            };
            match (entry.primary_loader.as_deref(), answer) {
                (Some(recorded), _) if recorded == owner => {}
                (Some(recorded), _) => {
                    let label = definitions::game_loader(game_id, recorded).map_or(recorded, |loader| loader.label);
                    let text = t!("mods.presets.quickWrongLoader", owner = label, current = current.label);
                    return Err(coded("wrongLoader", text));
                }
                // Never guessed, not even when just one library has Mods of these names today.
                (None, None) if at_start => return Err(coded("unbound", t!("mods.presets.quickUnbound"))),
                (None, None) => {
                    return Ok(Toggle::Ask(Question { owner: owner.to_owned(), label: current.label, entry }));
                }
                (None, Some(answer)) if answer.owner == owner && answer.entry == entry => {
                    entry.primary_loader = Some(owner.to_owned());
                    self.store.set(game_id, slot, Some(entry.clone()))?;
                }
                (None, Some(_)) => return Err(loader_changed()),
            }
        }
        let result = self.environment.set_mods(game_id, &entry.mods, true, owner.as_deref())?;
        let failed: HashSet<&PausedMod> = result.failed.iter().map(|item| &item.0).collect();
        entry.mods.retain(|item| failed.contains(item));
        entry.interrupted |= at_start;
        let left = entry.mods.len();
        self.store.set(game_id, slot, Some(entry).filter(|_| left > 0))?;
        if self.owner(game_id) != owner {
            return Err(loader_changed());
        }
        if !at_start && !result.done.is_empty() {
            self.environment.reload(game_id)?;
        }
        if left > 0 {
            for (item, error) in &result.failed {
                log::warn!("{} / {} stays switched off: {error:#}", item.character_name, item.mod_name);
            }
            return Err(coded("partial", t!("overlay.quick.errors.partial", count = left)));
        }
        Ok(Toggle::Done(QuickOutcome::Restored { count: result.done.len(), missing: result.missing.len() }))
    }

    fn toggle_once(&self, game_id: &str, slot: Slot, answer: Option<Question>) -> Result<Toggle> {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = self.store.game(game_id)?.entry(slot) {
            return self.restore(game_id, slot, entry.clone(), false, answer);
        }
        if answer.is_some() {
            // Restored from another window while the user was asked.
            return Err(loader_changed());
        }
        let info = self.environment.inspect(game_id);
        let outcome = match slot {
            Slot::Character(_) if !info.keeps_state => Err(problem("needsPersist")),
            Slot::Character(_) => self.pause(game_id, slot),
            Slot::All => match (self.environment.control(game_id), info.route()) {
                (Some(control), _) => prefer_channel(
                    || self.pause_by_channel(game_id, &control),
                    |error| match error.failure {
                        Failure::NotRunning => Err(problem("notRunning")),
                        _ => self.pause_by_key(&info),
                    },
                ),
                (None, Route::Files) => self.pause(game_id, slot),
                (None, _) => self.pause_by_key(&info),
            },
        };
        outcome.map(Toggle::Done)
    }

    /// Asking the user happens between two turns; what was found is looked at again after it.
    fn toggle(&self, game_id: &str, slot: Slot) -> Result<QuickOutcome> {
        let question = match self.toggle_once(game_id, slot, None)? {
            Toggle::Done(outcome) => return Ok(outcome),
            Toggle::Ask(question) => question,
        };
        if self.environment.confirm_owner(question.label, &question.entry.mods)
            && let Toggle::Done(outcome) = self.toggle_once(game_id, slot, Some(question))?
        {
            return Ok(outcome);
        }
        Err(coded("unbound", t!("mods.presets.quickUnbound")))
    }

    fn restore_pending(&self) -> Result<()> {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        for (game_id, record) in self.store.games()? {
            let all = record.all.iter().map(|entry| (Slot::All, entry));
            let characters = record.characters.iter().map(|(name, entry)| (Slot::Character(name), entry));
            for (slot, entry) in all.chain(characters) {
                if let Err(error) = self.restore(&game_id, slot, entry.clone(), true, None) {
                    log::warn!("a pause left Mods switched off ({game_id}, {slot:?}): {error:#}");
                }
            }
        }
        Ok(())
    }
}

static ACTIONS: LazyLock<QuickActions<Manager>> = LazyLock::new(|| QuickActions {
    environment: Manager,
    store: Store::new(paths::profile_dir().join("overlay-quick-restore.json")),
    turn: Mutex::new(()),
});

/// Asks a running EFMR for its state, which takes a moment.
pub fn status() -> Result<QuickStatus> {
    ACTIONS.status(&settings::active_game_id())
}

pub fn toggle_all() -> Result<QuickOutcome> {
    ACTIONS.toggle(&settings::active_game_id(), Slot::All)
}

pub fn toggle_character(character_name: &str) -> Result<QuickOutcome> {
    let game_id = settings::active_game_id();
    let name = skins::assert_safe_path_segment(character_name, &t!("backend.validation.characterName"))?;
    let name = directories::resolve_character_folder(&name, &game_id).map_or(name, |entry| entry.display_name);
    ACTIONS.toggle(&game_id, Slot::Character(&name))
}

/// Switches on what a pause left off when the manager quit. The game is not reloaded.
pub fn restore_pending() {
    if let Err(error) = ACTIONS.restore_pending() {
        log::warn!("paused Mods were not restored: {error:#}");
    }
}
