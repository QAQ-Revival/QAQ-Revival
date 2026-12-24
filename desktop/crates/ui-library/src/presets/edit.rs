//! Naming a preset, a new one or one that is there.

use qaqr_core::{
    api::presets::{self as api, PresetUpdate},
    task,
};
use qaqr_ui::prelude::*;

use super::shared;

struct Form {
    /// The preset that is changed, none for a new one.
    id: Option<String>,
    name: Entity<InputState>,
    note: Entity<InputState>,
    busy: bool,
    error: Option<SharedString>,
    _changes: Subscription,
}

impl Form {
    fn is_ready(&self, cx: &App) -> bool {
        !self.busy && !self.name.read(cx).value().trim().is_empty()
    }

    fn save(&mut self, handle: LayerHandle, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_ready(cx) {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let name = self.name.read(cx).value().trim().to_owned();
        let note = self.note.read(cx).value().trim().to_owned();
        let id = self.id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let created = id.is_none();
            let result = task::attempt(move || match id {
                Some(id) => api::preset_update(
                    &id,
                    PresetUpdate { name: Some(name), description: Some(note), ..Default::default() },
                ),
                None => api::preset_create(&name, &note, None),
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(preset) => {
                        let text = match created {
                            true => t!("mods.presets.created", name = preset.name),
                            false => t!("common.status.changesSaved"),
                        };
                        Toast::new(text).success().show_in(window, cx);
                        shared(cx).update(cx, |presets, cx| {
                            if created {
                                presets.announce_new(&preset.id, cx);
                            }
                            presets.reload(cx);
                        });
                        handle.close(window, cx);
                    }
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(TextField::of(&self.name).max_length(80).error(self.error.clone()))
            .child(TextField::of(&self.note).max_length(300))
    }
}

fn open(title: String, hint: Option<String>, action: String, id: Option<String>, texts: [String; 2], window: &mut Window, cx: &mut App) {
    let [name, note] = texts;
    let form = cx.new(|cx| {
        let field = |text: String, hint: String, window: &mut Window, cx: &mut Context<Form>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(text))
        };
        let name = field(name, t!("mods.presets.namePlaceholder"), window, cx);
        let note = field(note, t!("mods.presets.optionalNotes"), window, cx);
        Form { _changes: cx.observe(&name, |_, _, cx| cx.notify()), id, name, note, busy: false, error: None }
    });
    let focus = form.read(cx).name.read(cx).focus_handle(cx);
    let own: std::rc::Rc<std::cell::RefCell<Option<LayerHandle>>> = Default::default();
    let (buttons, closing) = (form.clone(), own.clone());
    let mut dialog = Dialog::new(title).small();
    if let Some(hint) = hint {
        dialog = dialog.subtitle(hint);
    }
    let handle = dialog
        .body(form)
        .focus(&focus)
        .buttons(move |_, cx| {
            let (form, handle) = (buttons.clone(), closing.clone());
            let this = form.read(cx);
            vec![
                DialogButton::cancel(),
                DialogButton::new(action.clone())
                    .primary()
                    .keep_open()
                    .busy(this.busy)
                    .disabled(!this.is_ready(cx))
                    .on_click(move |window, cx| {
                        if let Some(handle) = handle.borrow().clone() {
                            form.update(cx, |form, cx| form.save(handle, window, cx));
                        }
                    }),
            ]
        })
        .open(window, cx);
    *own.borrow_mut() = Some(handle);
}

/// Asks for a name and saves the Mods in use as a preset.
pub fn create(window: &mut Window, cx: &mut App) {
    let texts = [String::new(), String::new()];
    let hint = Some(t!("mods.presets.snapshotHint"));
    open(t!("mods.presets.create"), hint, t!("settings.presets.save"), None, texts, window, cx);
}

/// Changes the name and the note of a preset.
pub fn edit(id: &str, window: &mut Window, cx: &mut App) {
    let presets = shared(cx);
    let Some(preset) = presets.read(cx).get(id).filter(|preset| !preset.is_built_in).cloned() else { return };
    let texts = [preset.name, preset.description];
    open(t!("common.actions.edit"), None, t!("common.actions.save"), Some(preset.id), texts, window, cx);
}
