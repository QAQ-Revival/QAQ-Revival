//! The presets of the current game, one list for all windows.

use qaqr_core::{
    api::presets::{self as api, PRESETS_CHANGED, Preset, PresetBinding, PresetList, PresetPrimary, PresetRequest, PresetUpdate},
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
    /// A preset was made. The page shows it next.
    Created(SharedString),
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
            _ => {}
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

    pub(super) fn announce_new(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.emit(PresetsEvent::Created(SharedString::from(id.to_owned())));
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

/// Switches the Mods to those of a preset and says what came of it. Asks first when the preset does
/// not say yet which primary loader it is for.
pub fn apply(id: &str, window: &mut Window, cx: &mut App) {
    let presets = shared(cx);
    let this = presets.read(cx);
    let Some(preset) = this.get(id).cloned().filter(|_| this.applying.is_none()) else { return };
    match this.unbound(&preset) {
        None => use_preset(preset, None, cx),
        Some(primary) => {
            let loader = primary.label.clone();
            Question::new(t!("mods.presets.bindTitle", name = preset.name))
                .detail(t!("mods.presets.bindApply", loader = loader))
                .action(t!("mods.presets.confirmApply", loader = loader))
                .then(window, cx, move |_, cx| use_preset(preset, Some(primary), cx));
        }
    }
}

fn use_preset(preset: Preset, primary: Option<PresetPrimary>, cx: &mut App) {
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
            presets.reload(cx);
        });
        match result {
            Err(error) => cx.update(|cx| Toast::error(&error).show(cx)),
            Ok(results) => {
                let sentence = view::result_sentence(&preset, &results);
                let complete = results.missing == 0 && results.errors.is_empty();
                presets.update(cx, |_, cx| {
                    cx.emit(PresetsEvent::Applied {
                        id: preset.id.clone().into(),
                        sentence: sentence.clone().into(),
                        complete,
                    });
                });
                let toast = Toast::new(sentence).key("preset");
                let toast = if complete { toast.success() } else { toast.warning() };
                let failed: Vec<_> = results.errors.iter().take(3).cloned().collect();
                let toast = if failed.is_empty() { toast } else { toast.detail(failed.join("\n")).sticky() };
                cx.update(|cx| toast.show(cx));
            }
        }
    })
    .detach();
}

/// Replaces the Mods of a preset with those in use now, after asking.
pub fn snapshot(id: &str, window: &mut Window, cx: &mut App) {
    let presets = shared(cx);
    let Some(preset) = presets.read(cx).get(id).cloned() else { return };
    let primary = presets.read(cx).unbound(&preset);
    let question = match &primary {
        Some(primary) => Question::new(t!("mods.presets.bindTitle", name = preset.name))
            .detail(t!("mods.presets.bindSnapshot", loader = primary.label))
            .action(t!("mods.presets.confirmSnapshot", loader = primary.label)),
        None => Question::new(t!("desktop.presets.snapshotTitle", name = preset.name))
            .detail(t!("desktop.presets.snapshotDetail"))
            .action(t!("common.actions.update")),
    };
    let request = request(&preset, primary);
    question.danger().then(window, cx, move |_, cx| {
        cx.spawn(async move |cx| {
            let result = task::attempt(move || api::preset_snapshot(&request)).await;
            presets.update(cx, |presets, cx| presets.reload(cx));
            cx.update(|cx| match result {
                Ok(preset) => {
                    let count = view::counts(&preset).0;
                    Toast::new(t!("mods.presets.updated", name = preset.name, modsCount = count)).success().show(cx);
                }
                Err(error) => Toast::error(&error).show(cx),
            });
        })
        .detach();
    });
}

pub fn delete(id: &str, window: &mut Window, cx: &mut App) {
    let presets = shared(cx);
    let Some(preset) = presets.read(cx).get(id).filter(|preset| !preset.is_built_in).cloned() else { return };
    let name = preset.name.clone();
    Question::new(t!("mods.presets.delete"))
        .detail(t!("mods.presets.confirmDelete", name = name))
        .action(t!("common.actions.delete"))
        .danger()
        .run(move |_, _, cx| {
            let (id, name, presets) = (preset.id.clone(), name.clone(), presets.clone());
            Some(cx.spawn(async move |cx| {
                task::attempt(move || api::preset_delete(&id)).await?;
                presets.update(cx, |presets, cx| presets.reload(cx));
                cx.update(|cx| Toast::new(t!("mods.presets.deleted", name = name)).success().show(cx));
                Ok(())
            }))
        })
        .then(window, cx, |_, _| {});
}

/// Takes one Mod of the primary loader out of a preset.
pub(super) fn remove_mod(id: &str, character: &str, mod_name: &str, cx: &mut App) {
    let presets = shared(cx);
    let Some(preset) = presets.read(cx).get(id).cloned() else { return };
    let kept = preset.mods.into_iter().filter(|item| item.character_name != character || item.mod_name != mod_name);
    let update = PresetUpdate { mods: Some(kept.collect()), ..Default::default() };
    let id = preset.id;
    cx.spawn(async move |cx| {
        let result = task::attempt(move || api::preset_update(&id, update)).await;
        presets.update(cx, |presets, cx| presets.reload(cx));
        if let Err(error) = result {
            cx.update(|cx| Toast::error(&error).show(cx));
        }
    })
    .detach();
}

/// Reads the presets again, for a page that offers to try once more.
pub fn reload(cx: &mut App) {
    shared(cx).update(cx, |presets, cx| presets.reload(cx));
}

/// What can be done with a preset besides using it. The built-in one has no such entries.
pub fn menu(id: &str, cx: &App) -> Menu {
    entries(Menu::new(), id, cx)
}

/// Adds the entries of a preset to a menu that already has some.
pub(super) fn entries(menu: Menu, id: &str, cx: &App) -> Menu {
    let known = cx.try_global::<Shared>().and_then(|shared| shared.0.read(cx).get(id));
    let Some(preset) = known.filter(|preset| !preset.is_built_in) else { return menu };
    let on = |act: fn(&str, &mut Window, &mut App)| {
        let id = preset.id.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| act(&id, window, cx)
    };
    menu.separator()
        .item(
            MenuItem::new(t!("settings.presets.updateSnapshot")).icon(Lucide::RefreshCw).on_click(on(snapshot)),
        )
        .item(MenuItem::new(t!("common.actions.edit")).icon(Lucide::Pencil).on_click(on(super::edit)))
        .separator()
        .item(MenuItem::new(t!("common.actions.delete")).icon(Lucide::Trash).danger().on_click(on(delete)))
}
