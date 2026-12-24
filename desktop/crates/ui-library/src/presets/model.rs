//! The presets of the current game, one list for all windows.

use qaqr_core::{
    api::presets::{self as api, PRESETS_CHANGED, Preset, PresetBinding, PresetList, PresetPrimary, PresetRequest},
    task,
    view::presets as view,
};
use qaqr_ui::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Load {
    #[default]
    Loading,
    Ready,
    Failed(SharedString),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresetsEvent {
    /// The list, a preset or the one in use changed.
    Changed,
    /// A preset was used. `complete` is false when Mods are missing or failed.
    Applied { id: SharedString, sentence: SharedString, complete: bool },
}

#[derive(Default)]
pub struct Presets {
    list: PresetList,
    state: Load,
    applying: Option<String>,
    reading: Option<Task<()>>,
}

impl EventEmitter<PresetsEvent> for Presets {}

struct Shared(Entity<Presets>);

impl Global for Shared {}

/// The presets of the current game. They are read at the first call and follow every change.
pub fn shared(cx: &mut App) -> Entity<Presets> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let presets = cx.new(Presets::new);
    cx.set_global(Shared(presets.clone()));
    presets
}

impl Presets {
    fn new(cx: &mut Context<Self>) -> Self {
        let session = cx.session();
        cx.subscribe(&session, |this, _, event, cx| match event {
            SessionEvent::GameSwitched => {
                this.list = PresetList::default();
                this.state = Load::Loading;
                this.reload(cx);
            }
            // The primary loader may be another one.
            SessionEvent::GamesChanged => this.reload(cx),
            SessionEvent::RouteChanged => {}
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut changes = PRESETS_CHANGED.stream();
            while changes.latest().await.is_some() {
                if this.update(cx, |this, cx| this.reload(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut this = Self::default();
        this.reload(cx);
        this
    }

    /// Reads the list again. What was read before stays on the screen meanwhile.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.reading = Some(cx.spawn(async move |this, cx| {
            let result = task::attempt(api::preset_list).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(list) => {
                        this.state = Load::Ready;
                        this.list = list;
                    }
                    Err(error) => this.state = Load::Failed(format!("{error:#}").into()),
                }
                cx.emit(PresetsEvent::Changed);
                cx.notify();
            });
        }));
    }

    pub fn state(&self) -> &Load {
        &self.state
    }

    /// The built-in preset first, then the user's in their order.
    pub fn all(&self) -> &[Preset] {
        &self.list.presets
    }

    pub fn get(&self, id: &str) -> Option<&Preset> {
        self.list.presets.iter().find(|preset| preset.id == id)
    }

    pub fn active_id(&self) -> Option<&str> {
        self.list.active_preset_id.as_deref()
    }

    /// The loader new presets belong to, in games with several primary ones.
    pub fn primary(&self) -> Option<&PresetPrimary> {
        self.list.primary.as_ref()
    }

    /// The preset that is being applied.
    pub fn applying(&self) -> Option<&str> {
        self.applying.as_deref()
    }

    /// The primary loader a preset from before loaders were recorded has to be bound to.
    fn unbound(&self, preset: &Preset) -> Option<PresetPrimary> {
        self.primary().filter(|_| !preset.is_built_in && preset.primary_loader.is_none()).cloned()
    }

    /// Shows the new order at once and saves it.
    pub fn reorder(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        let place = |preset: &Preset| match preset.is_built_in {
            true => 0,
            false => 1 + ids.iter().position(|id| *id == preset.id).unwrap_or(ids.len()),
        };
        self.list.presets.sort_by_key(place);
        cx.notify();
        cx.spawn(async move |this, cx| {
            if let Err(error) = task::attempt(move || api::preset_reorder(&ids)).await {
                log::error!("preset order: {error:#}");
                let _ = this.update(cx, |this, cx| this.reload(cx));
            }
        })
        .detach();
    }
}

fn request(preset: &Preset, primary: Option<PresetPrimary>) -> PresetRequest {
    let bind = primary.map(|primary| PresetBinding { game_id: primary.game_id, primary_loader: primary.id });
    PresetRequest { preset_id: preset.id.clone(), bind }
}

/// Switches the Mods to those of a preset. Asks first when the preset has no loader yet.
pub fn apply(id: &str, window: &mut Window, cx: &mut App) {
    let presets = shared(cx);
    let Some(preset) = presets.read(cx).get(id).cloned() else { return };
    if presets.read(cx).applying.is_some() {
        return;
    }
    let primary = presets.read(cx).unbound(&preset);
    run(preset, primary, window, cx);
}

fn run(preset: Preset, primary: Option<PresetPrimary>, _: &mut Window, cx: &mut App) {
    let presets = shared(cx);
    presets.update(cx, |presets, cx| {
        presets.applying = Some(preset.id.clone());
        cx.notify();
    });
    let request = request(&preset, primary);
    cx.spawn(async move |cx| {
        let result = task::attempt(move || api::preset_activate(&request)).await;
        presets.update(cx, |presets, cx| {
            presets.applying = None;
            if let Ok(results) = &result {
                cx.emit(PresetsEvent::Applied {
                    id: preset.id.clone().into(),
                    sentence: view::result_sentence(&preset, results).into(),
                    complete: results.missing == 0 && results.errors.is_empty(),
                });
            }
            presets.reload(cx);
        });
    })
    .detach();
}

/// Replaces the Mods of a preset with those in use now.
pub fn snapshot(id: &str, _: &mut Window, cx: &mut App) {
    let presets = shared(cx);
    let Some(preset) = presets.read(cx).get(id).cloned() else { return };
    let primary = presets.read(cx).unbound(&preset);
    let request = request(&preset, primary);
    cx.spawn(async move |cx| {
        let _ = task::attempt(move || api::preset_snapshot(&request)).await;
        presets.update(cx, |presets, cx| presets.reload(cx));
    })
    .detach();
}
