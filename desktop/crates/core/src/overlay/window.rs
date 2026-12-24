//! The rules of the in-game window. It is drawn by the `ui-overlay` crate; what it shows comes
//! from [`api::overlay`](crate::api::overlay), and when, where and how it stands over the game
//! is decided here.
//!
//! # How the window uses this
//!
//! There are two native windows, both without a frame, a shadow and a taskbar entry, neither
//! resizable: the main one, which the user can move, and the side panel left of it, which he
//! cannot. They are transparent unless [`is_opaque`]. The crate that owns them
//!
//! 1. listens to [`REQUESTS`] and carries each out on its own thread, where [`present`],
//!    [`withdraw`] and [`present_side`] do the native part;
//! 2. tells this module about its windows with [`opened`], [`side_opened`] and [`closed`], and
//!    about each loss of activation (`WM_ACTIVATE` with `WA_INACTIVE`) with [`deactivated`];
//! 3. creates the main window hidden, [`PREWARM_DELAY`] after the manager started, unless
//!    [`compatibility_level`](crate::config::compatibility_level) is above 0. The hotkey creates
//!    it otherwise. It stays alive when hidden and refreshes its content when shown again.
//!
//! ```ignore
//! match request {
//!     Request::Show(mode) => {
//!         if overlay.mode() != mode { overlay.recreate(mode) }   // window::opened(handle, mode)
//!         overlay.draw_once();                                   // no stale frame over the game
//!         window::present();
//!     }
//!     Request::Hide { return_focus } => window::withdraw(return_focus),
//!     Request::HideSide => window::withdraw_side(),
//!     Request::Place => window::place(),
//!     Request::PlaceSide => window::place_side(),
//!     Request::Close => overlay.close(),                         // window::closed(handle)
//! }
//! ```
//!
//! # The rules
//!
//! - **Which window follows which.** The window opens at the right edge of the screen the pointer
//!   is on, which is the game's while it plays. The user may move it; it is back there next time.
//! - **Topmost** only while visible. It takes clicks and the keyboard, it is never click-through:
//!   the game gets nothing until the window is left.
//! - **Leaving.** Activating any other window hides both, a little later and not in the first
//!   moments, since a game may take the foreground back once while the window opens. A pin
//!   ([`set_pinned`]) keeps them. Going from one of the two to the other does not count.
//! - **Focus.** Hiding by hotkey or button gives the foreground back to the window that had it
//!   when the overlay opened. Keys for the game are pressed after [`hand_focus_to_game`].
//! - **Modes.** Arknights has a window of its own, taller and with other pages. The mode is
//!   looked at when the window is shown, not when the game is changed.

use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use anyhow::{Error, Result};
use serde::{Deserialize, Serialize};

use super::{
    global_hotkeys::{self, Accelerator, Registration},
    window_handles::{self as native, Handle},
};
use crate::{
    games::{definitions, settings},
    support::{
        config::{self, Fields},
        events::Topic,
        task::Timer,
    },
};

const WIDTH: f64 = 420.;
const HEIGHT: f64 = 720.;
const LIBRARY_HEIGHT: f64 = 910.;
const TOP_MARGIN: f64 = 20.;
const RIGHT_MARGIN: f64 = 10.;
const SIDE_GAP: f64 = 8.;

pub const MIN_SCALE: f64 = 0.85;
pub const MAX_SCALE: f64 = 1.45;
/// What the zoom buttons add or take away.
pub const SCALE_STEP: f64 = 0.15;
pub const MIN_SIDE_WIDTH: f64 = 200.;
pub const MAX_SIDE_WIDTH: f64 = 550.;

pub const PREWARM_DELAY: Duration = Duration::from_millis(1200);
/// A held hotkey does not make the window flicker.
const TOGGLE_COOLDOWN: Duration = Duration::from_millis(320);
/// Time in which a window that just opened stays, whatever happens.
const SHOW_GUARD: Duration = Duration::from_millis(750);
/// Time in which it does not mind losing the foreground.
const BLUR_GUARD: Duration = Duration::from_millis(1000);
/// Closing the side panel moves the activation between the two windows for a moment.
const SIDE_CLOSING: Duration = Duration::from_millis(300);
/// Activation is looked at again after this, when it arrived where it was going.
const MAIN_BLUR_DELAY: Duration = Duration::from_millis(200);
const SIDE_BLUR_DELAY: Duration = Duration::from_millis(150);
/// The game has read its new foreground state after this.
const FOCUS_SETTLES: Duration = Duration::from_millis(150);

const DEFAULT_HOTKEY: &str = "Alt+F";
const FALLBACK_HOTKEY: &str = "Ctrl+Shift+M";

/// What the window shows. The two modes are different windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Characters and their Mods.
    Classic,
    /// The category browser of Arknights.
    Library,
}

/// Where a window is, in physical pixels of the virtual screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// One of the two windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Main,
    Side,
}

/// What the side panel shows. Each has its own width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Detail,
    Characters,
}

impl Panel {
    const fn name(self) -> &'static str {
        match self {
            Self::Detail => "detail",
            Self::Characters => "characters",
        }
    }
    const fn default_width(self) -> f64 {
        match self {
            Self::Detail => 300.,
            Self::Characters => 220.,
        }
    }
}

/// What the window has to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Create the window when there is none of this mode, then [`present`] it.
    Show(Mode),
    /// [`withdraw`] the window and its side panel.
    Hide { return_focus: bool },
    /// [`withdraw_side`].
    HideSide,
    /// [`place`]: the scale changed.
    Place,
    /// [`place_side`]: the user dragged its edge.
    PlaceSide,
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

#[derive(Default)]
struct State {
    main: Option<Handle>,
    side: Option<Handle>,
    panel: Panel,
    pinned: bool,
    shown_at: Option<Instant>,
    toggled_at: Option<Instant>,
    side_closed_at: Option<Instant>,
    /// The window in front when ours opened.
    previous: Option<Handle>,
}

static STATE: Mutex<State> = Mutex::new(State {
    main: None,
    side: None,
    panel: Panel::Detail,
    pinned: false,
    shown_at: None,
    toggled_at: None,
    side_closed_at: None,
    previous: None,
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn within(since: Option<Instant>, now: Instant, time: Duration) -> bool {
    since.is_some_and(|since| now.saturating_duration_since(since) < time)
}

impl State {
    fn handles(&self) -> Vec<Handle> {
        self.main.into_iter().chain(self.side).collect()
    }

    fn toggle(&mut self, now: Instant, visible: bool, mode: Mode) -> Option<Request> {
        if within(self.toggled_at, now, TOGGLE_COOLDOWN) || visible && within(self.shown_at, now, SHOW_GUARD) {
            return None;
        }
        self.toggled_at = Some(now);
        Some(if visible { Request::Hide { return_focus: true } } else { Request::Show(mode) })
    }

    /// Whether losing the activation to `front` hides the windows.
    fn is_left(&self, pane: Pane, now: Instant, front: Handle) -> bool {
        if self.pinned || within(self.side_closed_at, now, SIDE_CLOSING) || self.main == Some(front) {
            return false;
        }
        match pane {
            Pane::Main => !within(self.shown_at, now, BLUR_GUARD) && self.side != Some(front),
            Pane::Side => true,
        }
    }
}

/// How the current game's window looks.
pub fn wanted_mode() -> Mode {
    if settings::active_game_id() == definitions::ARKNIGHTS { Mode::Library } else { Mode::Classic }
}

/// The windows are drawn without transparency, on `#17161c` and with a shadow.
pub fn is_opaque() -> bool {
    config::compatibility_level() >= 3
}

fn clamped_scale(scale: Option<f64>) -> f64 {
    scale.filter(|scale| scale.is_finite()).map_or(1., |scale| scale.clamp(MIN_SCALE, MAX_SCALE))
}

pub fn scale() -> f64 {
    clamped_scale(config::read(|config| config.number("overlayWindowScale")))
}

/// Saves the scale and has the window placed again. Returns the scale that is used.
pub fn set_scale(scale: f64) -> Result<f64> {
    let scale = clamped_scale(Some(scale));
    config::update(|config| {
        config.set("overlayWindowScale", scale);
        Ok(())
    })?;
    SCALE_CHANGED.emit(scale);
    REQUESTS.emit(Request::Place);
    Ok(scale)
}

/// At the top right of `screen`. `density` is its pixels for one logical pixel.
fn main_bounds(mode: Mode, scale: f64, screen: Bounds, density: f64) -> Bounds {
    let pixels = |length: f64| (length * density).round() as i32;
    let width = pixels((WIDTH * scale).round());
    let height = match mode {
        Mode::Classic => pixels((HEIGHT * scale).round()),
        Mode::Library => pixels((LIBRARY_HEIGHT * scale).round()).min(screen.height - 2 * pixels(TOP_MARGIN)),
    };
    Bounds {
        x: screen.x + (screen.width - width - pixels(RIGHT_MARGIN)).max(0),
        y: screen.y + pixels(TOP_MARGIN),
        width,
        height,
    }
}

/// Left of the main window and as high.
fn beside(main: Bounds, width: f64, density: f64) -> Bounds {
    let width = (width * density).round() as i32;
    Bounds { x: main.x - width - (SIDE_GAP * density).round() as i32, width, ..main }
}

/// Where the main window opens now, for creating it there.
pub fn bounds() -> Bounds {
    let (screen, density) = native::screen_at_pointer();
    main_bounds(wanted_mode(), scale(), screen, density)
}

/// The width of a side panel in logical pixels.
pub fn side_width(panel: Panel) -> f64 {
    config::read(|config| config.value("sidePanelWidths")[panel.name()].as_f64()).unwrap_or(panel.default_width())
}

/// The bounds of the side panel beside the main window as it stands now.
pub fn side_bounds(panel: Panel) -> Bounds {
    let main = state().main;
    let (main, density) = match main.and_then(|main| Some((native::bounds(main)?, native::scale_factor(main)))) {
        Some(found) => found,
        None => (bounds(), native::screen_at_pointer().1),
    };
    beside(main, side_width(panel), density)
}

/// Saves the width of the panel that is shown and has it placed again. Returns the width used.
pub fn resize_side(width: f64) -> Result<f64> {
    let width = width.clamp(MIN_SIDE_WIDTH, MAX_SIDE_WIDTH);
    let panel = state().panel;
    config::update(|config| {
        let mut widths = match config.value("sidePanelWidths") {
            serde_json::Value::Object(widths) => widths.clone(),
            _ => [Panel::Detail, Panel::Characters]
                .map(|panel| (panel.name().to_owned(), panel.default_width().into()))
                .into_iter()
                .collect(),
        };
        widths.insert(panel.name().to_owned(), width.into());
        config.set("sidePanelWidths", widths);
        Ok(())
    })?;
    REQUESTS.emit(Request::PlaceSide);
    Ok(width)
}

/// The main window exists, still hidden. A window of the other mode is replaced by this one.
pub fn opened(window: isize) {
    state().main = Some(window);
}

pub fn side_opened(window: isize) {
    state().side = Some(window);
}

/// One of the windows is gone.
pub fn closed(window: isize) {
    let mut state = state();
    if state.side == Some(window) {
        state.side = None;
    }
    if state.main == Some(window) {
        state.main = None;
        drop(state);
        REQUESTS.emit(Request::HideSide);
    }
}

pub fn is_visible() -> bool {
    let main = state().main;
    main.is_some_and(native::is_visible)
}

/// Shows the main window over the game and gives it the keyboard.
pub fn present() {
    let bounds = bounds();
    let mut state = state();
    let Some(main) = state.main else { return };
    let front = native::front();
    if front != 0 && !state.handles().contains(&front) {
        state.previous = Some(front);
    }
    state.shown_at = Some(Instant::now());
    // Activation messages arrive while the window is shown, and end up in `deactivated`.
    drop(state);
    native::show(main, bounds, true);
}

/// Shows the side panel without taking the keyboard from where it is.
pub fn present_side(panel: Panel) {
    let bounds = side_bounds(panel);
    let mut state = state();
    state.panel = panel;
    let Some(side) = state.side else { return };
    drop(state);
    native::show(side, bounds, false);
}

/// Gives both windows the current scale. The main one goes back to its place, too.
pub fn place() {
    let main = state().main;
    if let Some(main) = main {
        native::place(main, bounds());
    }
    place_side();
}

pub fn place_side() {
    let (side, panel) = {
        let state = state();
        (state.side, state.panel)
    };
    if let Some(side) = side {
        native::place(side, side_bounds(panel));
    }
}

/// Hides both windows.
pub fn withdraw(return_focus: bool) {
    let (windows, previous) = {
        let state = state();
        (state.handles(), state.previous)
    };
    if return_focus && windows.contains(&native::front()) {
        native::give_focus(previous, &windows);
    }
    windows.into_iter().for_each(native::hide);
}

pub fn withdraw_side() {
    let side = state().side;
    if let Some(side) = side {
        native::hide(side);
    }
}

/// The window lost the activation. Hides both when the user went elsewhere.
pub fn deactivated(pane: Pane) {
    let delay = match pane {
        Pane::Main => MAIN_BLUR_DELAY,
        Pane::Side => SIDE_BLUR_DELAY,
    };
    Timer::after("overlay blur", delay, move || {
        let front = native::front();
        let state = state();
        let window = match pane {
            Pane::Main => state.main,
            Pane::Side => state.side,
        };
        let left = window.is_some_and(native::is_visible) && state.is_left(pane, Instant::now(), front);
        drop(state);
        if left {
            REQUESTS.emit(Request::Hide { return_focus: false });
        }
    })
    .forget();
}

/// Keeps the window open while the user plays.
pub fn set_pinned(pinned: bool) {
    state().pinned = pinned;
}

pub fn is_pinned() -> bool {
    state().pinned
}

/// Shows or hides the window, as the hotkey does.
pub fn toggle() {
    let (visible, mode) = (is_visible(), wanted_mode());
    let request = state().toggle(Instant::now(), visible, mode);
    if let Some(request) = request {
        REQUESTS.emit(request);
    }
}

/// Closes the window with its own button, which also takes the pin out.
pub fn hide() {
    set_pinned(false);
    REQUESTS.emit(Request::Hide { return_focus: true });
}

/// Hides the side panel; the character it shows was hidden or its Mods are gone.
pub fn hide_side() {
    REQUESTS.emit(Request::HideSide);
}

/// The user closed the side panel. The main window stays.
pub fn close_side() {
    state().side_closed_at = Some(Instant::now());
    hide_side();
}

/// Leaves the game for the manager's main window, which has to show `target` and come to the
/// front.
pub fn open_manager(target: ManagerTarget) {
    state().side_closed_at = Some(Instant::now());
    REQUESTS.emit(Request::Hide { return_focus: false });
    OPEN_MANAGER_TARGET.emit(target);
}

/// The windows are made again: the compatibility level changed how they are drawn.
pub fn reset() {
    set_pinned(false);
    REQUESTS.emit(Request::Close);
}

/// Gives the keyboard back to the game when the overlay has it, and waits until the game has it.
/// EFMR takes keys only while its window is in front, and 3DMigoto too unless
/// [background keys](super::keypress) are on.
pub fn hand_focus_to_game() {
    let (windows, side, previous) = {
        let state = state();
        (state.handles(), state.side, state.previous)
    };
    if !windows.contains(&native::front()) {
        return;
    }
    if side.is_some_and(native::is_visible) {
        hide_side();
    }
    native::give_focus(previous, &windows);
    native::wait_for_other_front(&windows, FOCUS_SETTLES);
    std::thread::sleep(FOCUS_SETTLES);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyState {
    /// The key that works now, empty when every one was taken.
    pub hotkey: String,
    /// The key the user chose.
    pub configured: String,
}

static HOTKEY: Mutex<Option<Registration>> = Mutex::new(None);

fn current_hotkey() -> MutexGuard<'static, Option<Registration>> {
    HOTKEY.lock().unwrap_or_else(PoisonError::into_inner)
}

fn configured_hotkey() -> String {
    Some(config::read(|config| config.text("overlayHotkey"))).filter(|key| !key.is_empty()).unwrap_or(DEFAULT_HOTKEY.into())
}

/// Takes the configured key, or another one when it is taken.
pub(super) fn start_hotkey() {
    let configured = configured_hotkey();
    for key in [configured.as_str(), FALLBACK_HOTKEY] {
        match key.parse().and_then(|key| global_hotkeys::register(key, toggle)) {
            Ok(registration) => {
                log::info!("overlay hotkey: {}", registration.accelerator);
                *current_hotkey() = Some(registration);
                return;
            }
            Err(error) => log::warn!("overlay hotkey: {error:#}"),
        }
    }
}

pub(super) fn stop_hotkey() {
    *current_hotkey() = None;
}

pub fn hotkey() -> HotkeyState {
    let hotkey = current_hotkey().as_ref().map(|key| key.accelerator.to_string()).unwrap_or_default();
    HotkeyState { hotkey, configured: configured_hotkey() }
}

/// Takes a key that opens the window and remembers it. When another program holds it, the key
/// that worked before stays. Returns the key as it is saved.
pub fn set_hotkey(hotkey: &str) -> Result<String> {
    let accelerator: Accelerator = hotkey.parse()?;
    {
        let mut current = current_hotkey();
        if current.as_ref().is_none_or(|current| current.accelerator != accelerator) {
            *current = Some(global_hotkeys::register(accelerator, toggle).map_err(|error| refused(&error, accelerator, &current))?);
        }
    }
    config::update(|config| {
        config.set("overlayHotkey", accelerator.to_string());
        Ok(())
    })?;
    Ok(accelerator.to_string())
}

fn refused(error: &Error, wanted: Accelerator, current: &Option<Registration>) -> Error {
    log::warn!("overlay hotkey {wanted}: {error:#}");
    let current = current.as_ref().map(|key| key.accelerator.to_string()).unwrap_or_default();
    Error::msg(crate::t!("backend.overlay.window.hotkeyRegistrationFailed", accelerator = wanted, currentOverlayHotkey = current))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_stands_at_the_top_right_and_fits_the_screen() {
        let screen = Bounds { x: 1920, y: 0, width: 2560, height: 1400 };
        let classic = main_bounds(Mode::Classic, 1., screen, 1.);
        assert_eq!(classic, Bounds { x: 1920 + 2560 - 430, y: 20, width: 420, height: 720 });
        let dense = main_bounds(Mode::Library, 1.15, screen, 1.5);
        assert_eq!((dense.width, dense.height), (725, 1340));
        assert_eq!(main_bounds(Mode::Library, 1., screen, 1.).height, 910);
        // A screen narrower than the window shows its left part.
        assert_eq!(main_bounds(Mode::Classic, 1., Bounds { width: 300, ..screen }, 1.).x, 1920);
        assert_eq!(beside(classic, 300., 1.), Bounds { x: classic.x - 308, y: 20, width: 300, height: 720 });
    }

    #[test]
    fn a_held_hotkey_and_a_fresh_window_are_left_alone() {
        let start = Instant::now();
        let at = |time| start + Duration::from_millis(time);
        let mut state = State::default();
        assert_eq!(state.toggle(at(0), false, Mode::Classic), Some(Request::Show(Mode::Classic)));
        state.shown_at = Some(at(50));
        assert_eq!(state.toggle(at(100), true, Mode::Classic), None);
        assert_eq!(state.toggle(at(700), true, Mode::Classic), None);
        // The mode of a visible window does not matter: it is hidden first.
        assert_eq!(state.toggle(at(900), true, Mode::Library), Some(Request::Hide { return_focus: true }));
        assert_eq!(state.toggle(at(1000), false, Mode::Library), None);
        assert_eq!(state.toggle(at(1300), false, Mode::Library), Some(Request::Show(Mode::Library)));
    }

    #[test]
    fn leaving_both_windows_hides_them_unless_pinned() {
        let start = Instant::now();
        let at = |time| start + Duration::from_millis(time);
        let (main, side, game) = (1, 2, 3);
        let mut state = State { main: Some(main), side: Some(side), shown_at: Some(start), ..Default::default() };
        assert!(!state.is_left(Pane::Main, at(900), game));
        assert!(state.is_left(Pane::Main, at(1100), game));
        assert!(!state.is_left(Pane::Main, at(1100), side));
        assert!(!state.is_left(Pane::Side, at(1100), main));
        assert!(state.is_left(Pane::Side, at(1100), game));
        state.side_closed_at = Some(at(1000));
        assert!(!state.is_left(Pane::Side, at(1100), game));
        assert!(state.is_left(Pane::Main, at(1400), game));
        state.pinned = true;
        assert!(!state.is_left(Pane::Main, at(1400), game));
    }

    #[test]
    fn scales_stay_in_range() {
        assert_eq!([None, Some(f64::NAN), Some(0.1), Some(9.), Some(1.15)].map(clamped_scale), [1., 1., 0.85, 1.45, 1.15]);
    }
}
