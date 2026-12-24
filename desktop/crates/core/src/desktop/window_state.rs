//! The place and size of the main window and the game that was open, `window-state.json`.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::support::{json_store, paths, task::Timer};

const DEFAULT: (u32, u32) = (1600, 900);
const DELAY: Duration = Duration::from_millis(250);

/// The size the window has when it is neither maximized nor minimized, in logical pixels.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    pub width: u32,
    pub height: u32,
    /// The upper left corner in physical pixels of the virtual screen. The Electron manager does not write it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    pub maximized: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
}

fn file() -> PathBuf {
    paths::profile_dir().join("window-state.json")
}

/// The saved state, made to fit a screen of this size.
pub fn read(work_area: (u32, u32)) -> WindowState {
    read_from(&file(), work_area)
}

fn read_from(file: &Path, work_area: (u32, u32)) -> WindowState {
    let saved: Value = json_store::read(file).unwrap_or_default();
    let size = |name: &str, usual: u32, most: u32| {
        let size = saved.get(name).and_then(Value::as_u64).filter(|size| *size > 0).and_then(|size| u32::try_from(size).ok());
        size.unwrap_or(usual).min(most)
    };
    let place = |name: &str| saved.get(name).and_then(Value::as_i64).and_then(|place| i32::try_from(place).ok());
    WindowState {
        width: size("width", DEFAULT.0, work_area.0),
        height: size("height", DEFAULT.1, work_area.1),
        x: place("x"),
        y: place("y"),
        maximized: saved.get("maximized") == Some(&Value::Bool(true)),
        game_id: saved.get("gameId").and_then(Value::as_str).map(str::to_owned),
    }
}

/// The game that was open last, known before the configuration is read.
pub fn last_game() -> Option<String> {
    json_store::read::<WindowState>(&file()).ok()?.game_id
}

/// Saves the state shortly after it stops changing.
pub struct Tracker {
    file: PathBuf,
    shared: Arc<Mutex<Tracked>>,
}

#[derive(Default)]
struct Tracked {
    current: Option<WindowState>,
    saved: Option<WindowState>,
    timer: Option<Timer>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self { file: file(), shared: Arc::default() }
    }
}

fn save(file: &Path, shared: &Mutex<Tracked>) {
    let mut tracked = shared.lock().unwrap_or_else(PoisonError::into_inner);
    if tracked.current.is_none() || tracked.current == tracked.saved {
        return;
    }
    match json_store::write(file, &tracked.current) {
        Ok(()) => tracked.saved = tracked.current.clone(),
        Err(error) => log::warn!("Failed to save window state: {error:#}"),
    }
}

impl Tracker {
    /// Call it when the window was resized, maximized or restored, and when the game changed.
    /// Give the restore size even while the window is maximized or minimized; a minimized
    /// window counts as maximized if it was before.
    pub fn update(&self, state: WindowState) {
        if state.width == 0 || state.height == 0 {
            return;
        }
        let mut tracked = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        tracked.current = Some(state);
        let (file, shared) = (self.file.clone(), self.shared.clone());
        tracked.timer = Some(Timer::after("window-state", DELAY, move || save(&file, &shared)));
    }

    /// Saves at once. Call it before the window closes or hides to the tray.
    pub fn flush(&self) {
        save(&self.file, &self.shared);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::testing;
    use std::fs;

    #[test]
    fn a_damaged_state_falls_back_and_a_saved_size_fits_the_screen() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("window-state.json");
        let screen = (1920, 1040);
        let usual = WindowState { width: 1600, height: 900, ..Default::default() };
        assert_eq!(read_from(&file, screen), usual);
        for text in ["{broken", r#"{"width":-1,"height":"700","maximized":"true"}"#] {
            fs::write(&file, text).unwrap();
            assert_eq!(read_from(&file, screen), usual);
        }
        fs::write(&file, r#"{"width":1500,"height":1000,"maximized":true,"gameId":"arknights"}"#).unwrap();
        let state = read_from(&file, (1280, 720));
        assert_eq!(state, WindowState { width: 1280, height: 720, maximized: true, game_id: Some("arknights".into()), ..Default::default() });
    }

    #[test]
    fn a_change_is_saved_after_a_moment_or_when_the_window_closes() {
        let folder = tempfile::tempdir().unwrap();
        let tracker = Tracker { file: folder.path().join("window-state.json"), shared: Arc::default() };
        let state = |width| WindowState { width, height: 760, ..Default::default() };
        tracker.update(state(1200));
        tracker.update(state(1240));
        let saved = || fs::read_to_string(&tracker.file).is_ok_and(|text| text == r#"{"width":1240,"height":760,"maximized":false}"#);
        testing::wait_until(saved);
        tracker.update(state(1300));
        tracker.flush();
        assert_eq!(read_from(&tracker.file, (1920, 1040)).width, 1300);
    }
}
