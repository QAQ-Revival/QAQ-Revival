//! Which Mods of the current game are on screen.

pub use super::activity_tracker::{ActiveMod, Activity, ActivityStatus, CharacterFolder};

/// Writes the observers for the current game when its Mods changed. Problems are logged only.
/// `folders` are the character folders when the caller just read them.
pub fn prepare(_folders: Option<Vec<CharacterFolder>>) {
    todo!()
}

/// Mods were switched, added or removed. The next [`prepare`] looks at them again.
pub fn invalidate() {
    todo!()
}

/// The Mods on screen now. Cheap enough to call every second.
pub fn read() -> Activity {
    todo!()
}

/// Removes the observers from every game after the setting was switched off.
pub fn disable() {
    todo!()
}
