//! The details of the selected Mod.

mod developer;
mod info;
mod keys;
mod preview;
mod translation;

use std::{cell::Cell, rc::Rc};

use qaqr_core::{api::mods::ModDetails as Read, task};
use qaqr_ui::{prelude::*, surface::hairline, viewer::ViewerState};
use qaqr_ui_extras::{
    persist::{PersistSummary, PersistTarget},
    preview3d::ModelPreview,
};

use super::{
    character::{CharacterMods, CharacterModsEvent},
    dialogs, menu,
};
use developer::Developer;
use keys::KeyName;
use translation::Translation;

/// Shows the Mod that is selected in a [`CharacterMods`]. Fills the space it is given, from
/// 280 pixels on.
pub struct ModDetails {
    mods: Entity<CharacterMods>,
    /// The Mod everything below belongs to.
    name: Option<SharedString>,
    read: Option<Read>,
    error: Option<SharedString>,
    /// Raised for every reading; an answer to an older one is dropped.
    reading: usize,
    rescanning: bool,
    /// In the in-game window a click on a key presses it.
    keys_can_be_pressed: bool,

    viewer: ViewerState,
    scroll: ScrollHandle,
    width: Rc<Cell<Pixels>>,
    model: Option<Entity<ModelPreview>>,
    notes: Option<Entity<TextareaState>>,
    saving_notes: bool,
    key_name: Option<KeyName>,
    translation: Option<Translation>,
    translating: bool,
    states: Option<Entity<PersistSummary>>,
    developer: Entity<Developer>,
    _subscriptions: Vec<Subscription>,
}

/// The heading of a part, with room for a button at its end.
fn section_head(title: impl Into<SharedString>, tokens: &Tokens) -> Div {
    div()
        .min_h(height::SMALL)
        .flex()
        .items_center()
        .child(div().flex_1().text_size(text::SMALL).text_color(tokens.fg3).child(title.into()))
}

impl ModDetails {
    pub fn new(mods: &Entity<CharacterMods>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let developer = cx.new(|cx| Developer::new(mods, window, cx));
        let subscriptions = vec![
            cx.observe(mods, |_, _, cx| cx.notify()),
            cx.observe(&developer, |_, _, cx| cx.notify()),
            cx.subscribe(mods, |this, _, event, cx| match event {
                CharacterModsEvent::Selected => this.follow(cx),
                CharacterModsEvent::DetailsChanged(name) if Some(name) == this.name.as_ref() => this.load(false, cx),
                CharacterModsEvent::PreviewShown(name, shown) if Some(name) == this.name.as_ref() => {
                    if let Some(read) = &mut this.read {
                        read.gallery.selected = Some(shown.image_id.clone());
                        read.preview = Some(shown.image.clone());
                        cx.notify();
                    }
                }
                _ => {}
            }),
        ];
        let overlay = mods.read(cx).is_overlay();
        let mut this = Self {
            mods: mods.clone(),
            name: None,
            read: None,
            error: None,
            reading: 0,
            rescanning: false,
            keys_can_be_pressed: overlay && qaqr_core::api::overlay::get_settings().clickable_hotkeys_enabled,
            viewer: ViewerState::new(cx),
            scroll: ScrollHandle::new(),
            width: Rc::default(),
            model: None,
            notes: None,
            saving_notes: false,
            key_name: None,
            translation: None,
            translating: false,
            states: None,
            developer,
            _subscriptions: subscriptions,
        };
        this.follow(cx);
        this
    }

    /// Goes on with the Mod that is selected now.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let mods = self.mods.read(cx);
        let selected = mods.selected();
        let name = selected.map(|item| SharedString::from(item.name.clone()));
        if self.name == name {
            return;
        }
        let has_states = selected.is_some_and(|item| !item.companion && !item.pak);
        let target = name.clone().filter(|_| has_states).map(|name| PersistTarget {
            game_id: mods.game_id().clone(),
            character: mods.character().clone(),
            name,
        });
        match (&self.states, target) {
            (Some(states), Some(target)) => states.update(cx, |states, cx| states.set_target(target, cx)),
            (None, Some(target)) => {
                let states = cx.new(|cx| PersistSummary::new(target, cx));
                cx.observe(&states, |_, _, cx| cx.notify()).detach();
                self.states = Some(states);
            }
            (_, None) => self.states = None,
        }
        self.name = name;
        self.read = None;
        self.error = None;
        self.model = None;
        self.notes = None;
        self.key_name = None;
        self.translation = None;
        self.viewer.reset();
        qaqr_ui::scroll::scroll_to_top(&self.scroll);
        self.load(false, cx);
        cx.notify();
    }

    /// Reads the pictures and keys. `rescan` reads the scripts again, for every window.
    fn load(&mut self, rescan: bool, cx: &mut Context<Self>) {
        self.reading += 1;
        self.rescanning = rescan;
        let Some(name) = self.name.clone() else { return };
        let mods = self.mods.read(cx);
        let (character, game) = (mods.character().to_string(), mods.game_id().to_string());
        let reading = self.reading;
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || {
                qaqr_core::api::mods::get_mod_details(&character, &name, rescan, Some(&game))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if this.reading != reading {
                    return;
                }
                this.rescanning = false;
                match result {
                    Ok(read) => {
                        this.read = Some(read);
                        this.remember_translation(cx);
                        this.error = None;
                        if rescan {
                            super::say::success(t!("mods.hotkeys.refreshed"), cx);
                        }
                    }
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn footer(&mut self, name: SharedString, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mods = self.mods.read(cx);
        let item = mods.get(&name);
        let pinned = item.is_some_and(|item| item.pinned);
        let has_scripts = item.is_some_and(|item| !item.companion && !item.pak);
        let act = |run: fn(&mut CharacterMods, &str, &mut Context<CharacterMods>)| {
            let name = name.clone();
            cx.listener(move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.mods.update(cx, |mods, cx| run(mods, &name, cx));
            })
        };
        let (menu_name, deleted) = (name.clone(), name.clone());
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(
                Button::new("folder", t!("mods.actions.openSource"))
                    .small()
                    .icon(Lucide::FolderOpen)
                    .on_click(act(|mods, name, cx| mods.open_folder(name, cx))),
            )
            .child(
                IconButton::new("pin", if pinned { Lucide::PinOff } else { Lucide::Pin }, {
                    t!(if pinned { "characters.actions.unpin" } else { "characters.actions.pinShort" })
                })
                .small()
                .on_click(act(|mods, name, cx| {
                    let pinned = mods.get(name).is_some_and(|item| item.pinned);
                    mods.pin(name, !pinned, cx);
                })),
            )
            .when(has_scripts, |row| {
                row.child(
                    IconButton::new("repair", Lucide::Wrench, t!("characters.fixer.title"))
                        .small()
                        .on_click(act(|mods, name, cx| mods.repair(name, cx))),
                )
            })
            .child(IconButton::new("more", Lucide::Ellipsis, t!("common.actions.more")).small().menu(view_menu(
                cx,
                move |this, window, cx| menu::mod_menu(&this.mods, &menu_name, Menu::new(), window, cx),
            )))
            .child(div().flex_1())
            .child(
                IconButton::new("delete", Lucide::Trash, t!("common.actions.delete")).small().danger().on_click(
                    cx.listener(move |this, _, window, cx| {
                        dialogs::delete(&this.mods, vec![deleted.clone()], window, cx);
                    }),
                ),
            )
    }
}

impl Render for ModDetails {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let mods = self.mods.read(cx);
        if !mods.is_loaded() && mods.error().is_none() {
            return div()
                .size_full()
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(Skeleton::new().height(self.preview_height()).corner(radius::CARD))
                .child(Skeleton::new().width(px(180.)).height(px(20.)))
                .child(Skeleton::new().width(px(110.)).height(px(16.)))
                .into_any_element();
        }
        let Some(item) = mods.selected().cloned() else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(EmptyState::new(Lucide::MousePointerClick, t!("mods.details.chooseModHint")))
                .into_any_element();
        };
        let width = self.width.clone();
        let measure = canvas(
            move |bounds, window, _| {
                if width.replace(bounds.size.width) != bounds.size.width {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        );
        let bem = item.loader.as_deref() == Some("be");
        let has_scripts = !item.pak && item.eff.is_none() && !bem;
        let error = self.error.clone().map(|error| {
            InlineError::new(error).on_retry({
                let this = cx.weak_entity();
                move |_, cx| {
                    let _ = this.update(cx, |this, cx| this.load(false, cx));
                }
            })
        });
        let footer = self.footer(item.name.clone().into(), cx);
        let mut parts = vec![self.head(&item, cx).into_any_element()];
        parts.extend(self.place(&item, cx).map(IntoElement::into_any_element));
        parts.extend(self.tags(&item, cx).map(IntoElement::into_any_element));
        parts.push(hairline(&tokens).into_any_element());
        parts.extend(error.map(IntoElement::into_any_element));
        match &item.eff {
            Some(eff) => parts.push(self.eff(eff, cx).into_any_element()),
            None if bem => parts.push(Notice::new(Tone::Info, t!("desktop.better.modelHint")).into_any_element()),
            None if has_scripts => parts.extend(self.keys(cx).map(IntoElement::into_any_element)),
            None => {}
        }
        if item.eff.is_none() {
            parts.push(self.notes(&item, cx).into_any_element());
        }
        let states = self.states.clone().filter(|states| !states.read(cx).is_empty());
        parts.extend(states.map(IntoElement::into_any_element));
        parts.extend(self.origin(&item, cx).map(IntoElement::into_any_element));
        if !item.companion && cx.session().read(cx).developer_mode() && !self.mods.read(cx).is_overlay() {
            parts.push(self.developer.clone().into_any_element());
        }
        ScrollPage::new("details")
            .corner(radius::ISLAND - px(1.))
            .track(&self.scroll)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(measure.absolute().inset_0())
                    .child(self.preview(cx))
                    .child(div().flex().flex_col().gap(px(16.)).children(parts)),
            )
            .footer(footer)
            .into_any_element()
    }
}
