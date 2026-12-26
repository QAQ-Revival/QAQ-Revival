//! What the pages of the in-game window share: its settings, the temporary pauses, which Mods are
//! on screen now, and the few actions that work from everywhere.

use std::time::Duration;

use qaqr_core::{
    api::overlay::{
        self as api, Activity, ActivityStatus, OverlaySettings, OverlaySettingsUpdate, PauseMode, QuickOutcome,
        QuickStatus, Reload, ReloadReport,
    },
    api::graphics,
    overlay::{
        activity,
        window::{self as rules, Panel},
    },
    prefs, task,
};
use qaqr_ui::prelude::*;

use crate::say;

const OPACITY_KEY: &str = "qaqr.overlay.libraryOpacity";
pub const MIN_OPACITY: f64 = 50.;
const DEFAULT_OPACITY: f64 = 84.;

const POLL: Duration = Duration::from_secs(1);

/// An action that runs. Only one does at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    PauseAll,
    Original,
    Outfit,
    Reload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateEvent {
    Shown,
    Hidden,
    /// Other Mods or characters are on screen.
    ActivityChanged,
    /// A pause switched Mods.
    ModsSwitched,
    /// The game has read its scripts again.
    Reloaded,
}

pub struct OverlayState {
    settings: Option<OverlaySettings>,
    quick: QuickStatus,
    activity: Activity,
    has_dlss: bool,
    pinned: bool,
    opacity: f64,
    visible: bool,
    /// What the side panel shows while it is open.
    side: Option<Panel>,
    running: Option<Action>,
    _poll: Task<()>,
}

impl EventEmitter<StateEvent> for OverlayState {}

impl OverlayState {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let mut scales = api::SCALE_CHANGED.stream();
            while let Some(scale) = scales.latest().await {
                if this.update(cx, |this, cx| this.scaled(scale, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let opacity = prefs::get(OPACITY_KEY).and_then(|text| text.parse().ok());
        cx.subscribe(&cx.session(), |this, _, event: &SessionEvent, cx| {
            if *event == SessionEvent::GameSwitched {
                this.activity = Activity::default();
                this.quick = QuickStatus::default();
                this.has_dlss = false;
                this.read(None, cx);
            }
        })
        .detach();
        Self {
            settings: None,
            quick: QuickStatus::default(),
            activity: Activity::default(),
            has_dlss: false,
            pinned: false,
            opacity: opacity.filter(|opacity| (MIN_OPACITY..=100.).contains(opacity)).unwrap_or(DEFAULT_OPACITY),
            visible: false,
            side: None,
            running: None,
            _poll: cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(POLL).await;
                    let Ok((detects, visible)) = this.read_with(cx, |this, _| (this.detects(), this.visible)) else { break };
                    // A hidden window keeps asking: only two different answers tell that the game draws.
                    if detects {
                        look(&this, visible, cx).await;
                    }
                }
            }),
        }
    }

    /// Nothing until they were read for the first time.
    pub fn settings(&self) -> Option<&OverlaySettings> {
        self.settings.as_ref()
    }
    pub fn quick(&self) -> &QuickStatus {
        &self.quick
    }
    /// DLSS 5 can be set for this game.
    pub fn has_dlss(&self) -> bool {
        self.has_dlss
    }
    pub fn is_pinned(&self) -> bool {
        self.pinned
    }
    pub fn is_visible(&self) -> bool {
        self.visible
    }
    pub fn side(&self) -> Option<Panel> {
        self.side
    }
    pub fn set_side(&mut self, side: Option<Panel>, cx: &mut Context<Self>) {
        self.side = side;
        cx.notify();
    }
    pub fn is_running(&self, action: Action) -> bool {
        self.running == Some(action)
    }

    fn detects(&self) -> bool {
        self.settings.as_ref().is_some_and(|settings| settings.activity_enabled)
    }
    pub fn locates(&self) -> bool {
        self.settings.as_ref().is_some_and(|settings| settings.activity_enabled && settings.auto_locate_enabled)
    }
    pub fn activity(&self) -> &Activity {
        &self.activity
    }
    pub fn is_on_screen(&self, character: &str) -> bool {
        self.activity.mods.iter().any(|item| item.character_name == character)
    }
    /// The Mods of a character that are on screen.
    pub fn mods_on_screen(&self, character: &str) -> impl Iterator<Item = &str> {
        let own = self.activity.mods.iter().filter(move |item| item.character_name == character);
        own.map(|item| item.mod_name.as_str())
    }
    /// What the detection found, empty when it is off.
    pub fn activity_text(&self) -> String {
        if !self.detects() {
            return String::new();
        }
        match self.activity.status {
            ActivityStatus::Unsupported => t!("overlay.activity.noMarkers"),
            ActivityStatus::Waiting => t!("overlay.activity.waiting"),
            ActivityStatus::Live => {
                let mut names: Vec<_> = self.activity.mods.iter().map(|item| &item.character_name).collect();
                names.sort_unstable();
                names.dedup();
                match names.len() {
                    0 => t!("overlay.activity.noneDetected"),
                    size => t!("overlay.activity.detectedCount", size = size),
                }
            }
        }
    }

    /// How much of the window's own colour lies over the game, from 0 to 1.
    pub fn opacity(&self) -> f32 {
        (self.opacity / 100.) as f32
    }
    pub fn opacity_percent(&self) -> f64 {
        self.opacity
    }
    pub fn set_opacity(&mut self, percent: f64, cx: &mut Context<Self>) {
        self.opacity = percent.clamp(MIN_OPACITY, 100.);
        cx.notify();
    }
    pub fn save_opacity(&self) {
        prefs::set(OPACITY_KEY, format!("{:.0}", self.opacity));
    }

    pub fn shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visible = true;
        self.pinned = rules::is_pinned();
        self.read(Some(window), cx);
        cx.emit(StateEvent::Shown);
        cx.notify();
    }

    pub fn hidden(&mut self, cx: &mut Context<Self>) {
        self.visible = false;
        self.pinned = rules::is_pinned();
        cx.emit(StateEvent::Hidden);
        cx.notify();
    }

    /// Reads the settings and the state of the game. With a window it says what an earlier pause
    /// left behind.
    fn read(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let settings = task::attempt(|| Ok(api::get_settings())).await;
            let _ = this.update(cx, |this, cx| {
                match settings {
                    Ok(settings) => this.settings = Some(settings),
                    Err(error) => log::error!("in-game window: {error:#}"),
                }
                cx.notify();
            });
        })
        .detach();
        self.read_dlss(cx);
        cx.spawn(async move |this, cx| look(&this, true, cx).await).detach();
        let handle = window.map(|window| window.window_handle());
        cx.spawn(async move |this, cx| {
            let quick = task::attempt(api::get_quick_status).await;
            let interrupted = this.update(cx, |this, cx| this.receive_quick(quick, cx)).unwrap_or_default();
            if let Some(handle) = handle
                && interrupted > 0
            {
                let _ = handle.update(cx, |_, window, cx| {
                    say::note(t!("overlay.quick.interrupted", count = interrupted), window, cx);
                });
            }
        })
        .detach();
    }

    /// Returns how many Mods an earlier pause left switched off.
    fn receive_quick(&mut self, quick: anyhow::Result<QuickStatus>, cx: &mut Context<Self>) -> usize {
        match quick {
            Ok(quick) => self.quick = quick,
            Err(error) => log::warn!("in-game window: {error:#}"),
        }
        cx.notify();
        self.quick.interrupted
    }

    fn read_dlss(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let panel = task::attempt(|| Ok(graphics::get_dlss5())).await;
            let _ = this.update(cx, |this, cx| {
                this.has_dlss = panel.is_ok_and(|panel| panel.available);
                cx.notify();
            });
        })
        .detach();
    }

    fn receive_activity(&mut self, activity: Activity, cx: &mut Context<Self>) {
        let moved = self.activity.mods != activity.mods;
        let changed = moved || self.activity.status != activity.status;
        self.activity = activity;
        if moved {
            cx.emit(StateEvent::ActivityChanged);
        }
        if changed {
            cx.notify();
        }
    }

    pub fn toggle_pin(&mut self, cx: &mut Context<Self>) {
        self.pinned = !self.pinned;
        rules::set_pinned(self.pinned);
        cx.notify();
    }

    /// Changes settings and says `saved`.
    pub fn update_settings(
        &mut self,
        update: OverlaySettingsUpdate,
        saved: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let settings = task::attempt(move || api::update_settings(update)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                match settings {
                    Ok(settings) => {
                        if !settings.activity_enabled {
                            this.activity = Activity::default();
                            cx.emit(StateEvent::ActivityChanged);
                        }
                        this.settings = Some(settings);
                        say::done(saved, window, cx);
                    }
                    Err(error) => say::failed(&error, window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The window has another size now.
    pub fn scaled(&mut self, scale: f64, cx: &mut Context<Self>) {
        if let Some(settings) = &mut self.settings {
            settings.overlay_scale = scale;
            cx.notify();
        }
    }

    /// Runs an action and says what became of it.
    fn act<T: Send + 'static>(
        &mut self,
        action: Action,
        work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
        finish: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.running.is_some() {
            return;
        }
        self.running = Some(action);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task::attempt(work).await;
            let quick = task::attempt(api::get_quick_status).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.running = None;
                this.receive_quick(quick, cx);
                match result {
                    Ok(result) => finish(this, result, window, cx),
                    Err(error) => say::failed(&error, window, cx),
                }
            });
        })
        .detach();
    }

    /// Hides every Mod of the game to see the original, or shows them again.
    pub fn toggle_pause(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let done = |this: &mut Self, outcome, window: &mut Window, cx: &mut Context<Self>| {
            this.finish_pause(&outcome, paused_text(&outcome), window, cx);
        };
        self.act(Action::PauseAll, api::toggle_quick_pause_all, done, window, cx);
    }

    /// Puts a character back in its original look, or gives it its Mods again.
    pub fn toggle_original(&mut self, character: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let name = character.to_string();
        let done = move |this: &mut Self, outcome, window: &mut Window, cx: &mut Context<Self>| {
            let text = match &outcome {
                QuickOutcome::Restored { count, .. } => {
                    t!("overlay.quick.characterRestored", character = character, count = count)
                }
                _ => t!("overlay.quick.characterPaused", character = character),
            };
            this.finish_pause(&outcome, text, window, cx);
        };
        self.act(Action::Original, move || api::toggle_quick_character(&name), done, window, cx);
    }

    fn finish_pause(&mut self, outcome: &QuickOutcome, text: String, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(outcome, QuickOutcome::Paused { .. } | QuickOutcome::Restored { .. }) {
            cx.emit(StateEvent::ModsSwitched);
        }
        say::done(text, window, cx);
    }

    pub fn wear(&mut self, character: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let text = t!("desktop.overlay.outfit.worn", character = character, name = name);
        let work = move || api::outfits(&character, &api::OutfitAction::Wear(name));
        self.act(Action::Outfit, work, move |_, _, window, cx| {
            say::done(text, window, cx);
            cx.emit(StateEvent::ModsSwitched);
            cx.emit(StateEvent::Reloaded);
        }, window, cx);
    }

    /// Reloads the Mods of the running game.
    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let done = |_: &mut Self, reload, window: &mut Window, cx: &mut Context<Self>| {
            match &reload {
                Reload::None => return say::note(t!("desktop.overlay.reload.atStart"), window, cx),
                Reload::Keys => say::done(t!("desktop.overlay.reload.pressed"), window, cx),
                Reload::Channel(report) => say::done(reload_text(report), window, cx),
            }
            cx.emit(StateEvent::Reloaded);
        };
        self.act(Action::Reload, api::trigger_reload, done, window, cx);
    }
}

/// Asks which Mods are on screen. With `prepare` the scripts that tell it are written first, which
/// costs nothing while the Mods are the same.
async fn look(this: &WeakEntity<OverlayState>, prepare: bool, cx: &mut AsyncApp) {
    let activity = task::attempt(move || {
        if prepare {
            activity::prepare(None);
        }
        Ok(api::get_activity())
    });
    if let Ok(activity) = activity.await {
        let _ = this.update(cx, |this, cx| this.receive_activity(activity, cx));
    }
}

fn paused_text(outcome: &QuickOutcome) -> String {
    match outcome {
        QuickOutcome::Channel { paused: true } => t!("overlay.quick.channelHidden"),
        QuickOutcome::Channel { paused: false } => t!("overlay.quick.channelShown"),
        QuickOutcome::Key { key } => t!("overlay.quick.keySent", key = key),
        QuickOutcome::Paused { count, failed: 0 } => t!("overlay.quick.allPaused", count = count),
        QuickOutcome::Paused { count, failed } => t!("overlay.quick.pausedPartial", count = count, failed = failed),
        QuickOutcome::Restored { count, .. } => t!("overlay.quick.allRestored", count = count),
    }
}

/// What the pause button does now.
pub fn pause_hint(quick: &QuickStatus) -> String {
    match quick.all_mode {
        PauseMode::Key => t!("overlay.quick.keyToggle", key = quick.key.as_deref().unwrap_or_default()),
        PauseMode::Channel if quick.paused => t!("overlay.quick.channelShow"),
        PauseMode::Channel => t!("overlay.quick.channelHide"),
        PauseMode::Files if quick.paused => t!("overlay.quick.resumeAll", count = quick.paused_count),
        PauseMode::Files => t!("overlay.quick.pauseAll"),
    }
}

/// `已刷新`, with what failed to load.
pub fn reload_text(report: &ReloadReport) -> String {
    let mut text = match report.failures {
        0 => t!("overlay.reload.completedSuffix"),
        count => t!("overlay.reload.completedWithFailures", count = count),
    };
    if let Some(count) = report.eff_failed.filter(|count| *count > 0) {
        text += &t!("overlay.reload.effRefreshFailed", count = count);
    }
    text.trim_start_matches([' ', '·']).to_owned()
}
