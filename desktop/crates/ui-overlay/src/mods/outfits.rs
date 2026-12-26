//! The selected character's EFMR combinations, independent of team presets.

use qaqr_core::{
    api::overlay::{self as api, Outfit, OutfitAction},
    task,
};
use qaqr_ui::prelude::*;

use crate::{
    chrome::{BUTTON, DOCK},
    say,
    state::{Action, OverlayState, StateEvent},
};

pub(super) struct Outfits {
    state: Entity<OverlayState>,
    character: SharedString,
    name: Entity<InputState>,
    outfits: Option<Vec<Outfit>>,
    busy: bool,
    error: Option<SharedString>,
}

impl Outfits {
    pub fn new(
        state: Entity<OverlayState>,
        character: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t!("desktop.overlay.outfit.name")));
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&state, window, |this, _, event, window, cx| {
            if matches!(event, StateEvent::Shown | StateEvent::ModsSwitched) {
                this.request(OutfitAction::List, window, cx);
            }
        })
        .detach();
        let mut this = Self { state, character, name, outfits: None, busy: false, error: None };
        this.request(OutfitAction::List, window, cx);
        this
    }

    fn request(&mut self, action: OutfitAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let character = self.character.to_string();
        let saving = matches!(action, OutfitAction::Save(_));
        cx.spawn_in(window, async move |this, cx| {
            let result = task::attempt(move || api::outfits(&character, &action)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(list) => {
                        this.outfits = Some(list);
                        if saving {
                            this.name.update(cx, |name, cx| name.set_value("", window, cx));
                        }
                    }
                    Err(error) if this.outfits.is_none() => this.error = Some(error.to_string().into()),
                    Err(error) => say::failed(&error, window, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn row(&self, index: usize, outfit: &Outfit, disabled: bool, cx: &mut Context<Self>) -> SettingRow {
        let wear = outfit.name.clone();
        let remove = wear.clone();
        let row = SettingRow::new(("outfit", index), wear.clone()).description(outfit.mods.join(" · "));
        let row = match outfit.missing.first() {
            Some(name) => row.note(Tone::Warning, t!("desktop.overlay.outfit.missing", name = name)),
            None => row,
        };
        let label =
            if outfit.selected { t!("desktop.overlay.outfit.wearing") } else { t!("desktop.overlay.outfit.wear") };
        row.control(
            Button::new(("wear", index), label)
                .when(outfit.selected, |button| button.icon(Lucide::Check))
                .disabled(disabled || outfit.selected || !outfit.missing.is_empty())
                .on_click(cx.listener(move |this, _, window, cx| {
                    let character = this.character.to_string();
                    this.state.update(cx, |state, cx| state.wear(character, wear.clone(), window, cx));
                })),
        )
        .control(
            IconButton::new(("forget", index), Lucide::Trash, t!("desktop.overlay.outfit.remove"))
                .size(BUTTON)
                .disabled(disabled)
                .on_click(cx.listener(move |_, _, window, cx| {
                    let page = cx.weak_entity();
                    let name = remove.clone();
                    Question::new(t!("desktop.overlay.outfit.confirm", name = name))
                        .detail(t!("desktop.overlay.outfit.keep"))
                        .danger()
                        .action(t!("desktop.overlay.outfit.remove"))
                        .then(window, cx, move |window, cx| {
                            let _ = page.update(cx, |page, cx| page.request(OutfitAction::Remove(name), window, cx));
                        });
                })),
        )
    }
}

impl Render for Outfits {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let blocked = self.busy || state.is_running(Action::Outfit) || state.is_running(Action::Original);
        let original = state.quick().characters.iter().any(|name| *name == *self.character);
        let page = cx.weak_entity();
        let content = match (&self.outfits, &self.error) {
            (_, Some(message)) => InlineError::new(message.clone())
                .on_retry(move |window, cx| {
                    let _ = page.update(cx, |this, cx| this.request(OutfitAction::List, window, cx));
                })
                .into_any_element(),
            (None, _) => Skeleton::new().height(px(58.)).corner(radius::CARD).into_any_element(),
            (Some(list), _) if list.is_empty() => EmptyState::new(Lucide::Layers, t!("desktop.overlay.outfit.empty"))
                .detail(t!("desktop.overlay.outfit.hint"))
                .into_any_element(),
            (Some(list), _) => {
                let rows: Vec<_> =
                    list.iter().enumerate().map(|(i, item)| self.row(i, item, blocked || original, cx)).collect();
                SettingGroup::new(t!("desktop.overlay.outfit.title")).children(rows).into_any_element()
            }
        };
        let form = div()
            .flex()
            .gap(px(8.))
            .items_center()
            .child(div().flex_1().min_w_0().child(TextField::of(&self.name)))
            .child(
                Button::new("save-look", t!("desktop.overlay.outfit.save"))
                    .icon(Lucide::Plus)
                    .disabled(blocked || original || self.error.is_some())
                    .loading(self.busy && self.outfits.is_some())
                    .on_click(cx.listener(|this, _, window, cx| {
                        let name = this.name.read(cx).value().to_string();
                        this.request(OutfitAction::Save(name), window, cx);
                    })),
            );
        let hint = if original {
            t!("desktop.overlay.outfit.restore")
        } else {
            t!("desktop.overlay.outfit.detail", character = self.character)
        };
        div().flex_1().min_h_0().child(
            ScrollArea::new("outfits").child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .px(px(14.))
                    .pt(px(6.))
                    .pb(DOCK + px(14.))
                    .child(form)
                    .child(div().text_size(text::SMALL).text_color(cx.tokens().fg2).child(hint))
                    .child(content),
            ),
        )
    }
}
