//! What the in-game window does. See [`window`] for how the window itself uses this.

pub mod activity;
pub mod activity_channel;
pub mod activity_tracker;
pub mod global_hotkeys;
pub mod helper;
pub mod helper_paths;
pub mod hotkey_expression;
pub mod hotkey_translation;
pub mod keypress;
pub mod mod_controls;
pub mod quick_actions;
pub mod window;
mod window_handles;

/// Call once when the manager is up: takes the hotkey, lets loaders read keys without the game in
/// front when the settings ask for it, and gives back the Mods a pause left switched off.
pub fn start() {
    window::start_hotkey();
    keypress::set_background_keypress(keypress::wants_background_keypress());
    crate::task::detach("quick restore", quick_actions::restore_pending);
}

/// Call when the manager quits: loaders go back to reading keys only from the game's window.
pub fn stop() {
    keypress::set_background_keypress(false);
    window::stop_hotkey();
}
