//! Which Mods of the current game are on screen.

use std::sync::LazyLock;

pub use super::activity_tracker::{ActiveMod, Activity, ActivityStatus};
use super::activity_tracker::ActivityTracker;
use crate::{
    characters::{directories, hidden},
    games::{environment, settings},
    prelude::*,
};

static TRACKER: LazyLock<ActivityTracker> = LazyLock::new(ActivityTracker::default);

pub fn is_enabled() -> bool {
    config::read(|config| config.flag("overlayActivityEnabled", true))
}

/// Writes the observers for the current game when its Mods changed. Problems are logged only.
/// `entries` are the characters when the caller just read them.
pub fn prepare(entries: Option<Vec<directories::CharacterEntry>>) {
    let game_id = settings::active_game_id();
    let Some(loader) = environment::loader_environment(&game_id) else { return };
    let characters = || {
        let mut entries = match entries {
            Some(entries) => entries,
            None => {
                directories::read_character_inventory(&settings::configured_mods_path(&game_id)?, &game_id)?.entries
            }
        };
        entries.retain(|entry| !hidden::is_character_hidden(&entry.display_name, &game_id));
        Ok(entries)
    };
    if let Err(error) = TRACKER.prepare(&loader.root, characters, is_enabled()) {
        warn!("activity detection was not prepared: {error:#}");
    }
}

/// Mods were switched, added or removed. The next [`prepare`] looks at them again.
pub fn invalidate() {
    TRACKER.invalidate();
}

/// The Mods on screen now. Cheap enough to call every second.
pub fn read() -> Activity {
    match environment::loader_environment(&settings::active_game_id()) {
        Some(loader) => TRACKER.read(&loader.root),
        None => Activity::default(),
    }
}

/// Removes the observers from every game after the setting was switched off.
pub fn disable() {
    for game in config::read(|config| config.games()) {
        let Some(loader) = environment::loader_environment(&game.id()) else { continue };
        if let Err(error) = TRACKER.prepare(&loader.root, || Ok(Vec::new()), false) {
            warn!("activity detection was not switched off: {error:#}");
        }
    }
}
