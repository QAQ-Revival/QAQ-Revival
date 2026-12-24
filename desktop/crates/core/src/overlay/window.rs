//! The rules of the in-game window. The window itself is drawn elsewhere.

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::support::events::Topic;

/// What the window shows. The two modes are different windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Characters and their Mods.
    Classic,
    /// The category browser of Arknights.
    Library,
}

/// Where the window goes, in physical pixels of the virtual screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Detail,
    Characters,
}

/// What the window has to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Create the window when there is none of this mode, then [`present`] it.
    Show(Mode),
    /// [`withdraw`] the window and its side panel.
    Hide { return_focus: bool },
    HideSide,
    /// Destroy the windows; the next `Show` makes them again.
    Close,
}

pub static REQUESTS: Topic<Request> = Topic::new();

/// The user wants to see a character, and a Mod if one is named, in the manager's main window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagerTarget {
    pub character_name: String,
    pub mod_name: Option<String>,
}

pub static OPEN_MANAGER_TARGET: Topic<ManagerTarget> = Topic::new();

/// Sent with the new scale.
pub static SCALE_CHANGED: Topic<f64> = Topic::new();

pub fn wanted_mode() -> Mode {
    todo!()
}

/// Shows or hides the window, as the hotkey does.
pub fn toggle() {
    todo!()
}

/// Hides the side panel; the character it shows was hidden or its Mods are gone.
pub fn hide_side() {
    todo!()
}

/// The windows are made again: the compatibility level changed how they are drawn.
pub fn reset() {
    todo!()
}

/// Gives the keyboard back to the game when the overlay has it, and waits until the game has it.
pub fn hand_focus_to_game() {
    todo!()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyState {
    /// The key that works now.
    pub hotkey: String,
    /// The key the user chose.
    pub configured: String,
}

pub fn hotkey() -> HotkeyState {
    todo!()
}

/// Takes a key that opens the window and remembers it. When another program holds it,
/// `Ctrl+Shift+M` is taken instead and the error names both.
pub fn set_hotkey(_hotkey: &str) -> Result<String> {
    todo!()
}
