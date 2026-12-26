//! The page of a character in the main window: the Mods and the details of the selected one.

mod bar;
mod cards;
mod filters;
mod notices;

use std::path::PathBuf;

use gpui_kit::component::input::InputEvent;
use qaqr_core::{
    characters::{
        directories::{LoaderCounts, ModCounts},
        skins::BASE_APPEARANCE_SECTION_ID,
    },
    prefs,
    view::loaders::LoaderFilter,
};
use gpui_kit::base::ScrollbarHandle as _;
use qaqr_ui::{collection::Reveal, prelude::*};

use super::{
    character::{CharacterMods, CharacterModsEvent, ModsTarget},
    details::ModDetails,
    dialogs,
    marks::MarkTools,
    menu::mod_key,
};

#[derive(Clone, Debug)]
pub enum ModsEvent {
    /// The user chose another loader here.
    LoadersChanged(LoaderFilter),
    /// What the character has now, after every read and every switch.
    Counts(ModCounts, Vec<LoaderCounts>),
    /// The user wants to install something for this character. Without `paths` the import asks for
    /// files. `section` is the open outfit; without one the Mod's name decides.
    Import { paths: Vec<PathBuf>, section: Option<SharedString> },
    /// The user wants to give a Mod to another character.
    Move { game_mod: SharedString, name: SharedString, path: PathBuf },
}

/// Three cards with their gaps, what is left between the list and the details in the smallest window.
const MIN_CONTENT: Pixels = px(612.);

const TO_TOP: Pixels = px(38.);

/// How the Mods are shown, the same for every character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Pictures,
    Rows,
}

impl Look {
    const KEY: &str = "modview-view-mode";

    fn load() -> Self {
        if prefs::get(Self::KEY).as_deref() == Some("list") { Self::Rows } else { Self::Pictures }
    }

    fn save(self) {
        prefs::set(Self::KEY, if self == Self::Rows { "list" } else { "gallery" });
    }
}

/// The page of a character: its Mods and the details of the selected one. Make a new one for
/// another character.
pub struct ModsView {
    mods: Entity<CharacterMods>,
    details: Entity<ModDetails>,
    marks: Entity<MarkTools>,
    /// The character list, and whether it shows only pictures.
    list: Option<(AnyView, bool)>,
    look: Look,
    details_open: bool,
    items: VirtualState,
    search: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ModsEvent> for ModsView {}

impl ModsView {
    pub fn new(target: ModsTarget, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mods = cx.new(|cx| CharacterMods::new(target, false, cx));
        let details = cx.new(|cx| ModDetails::new(&mods, window, cx));
        let marks = cx.new(|cx| MarkTools::new(&mods, cx));
        let search = cx.new(|cx| InputState::new(window, cx));
        cx.on_release(|this, cx| {
            let place = this.items.place();
            this.mods.update(cx, |mods, cx| mods.remember_place(place, cx));
        })
        .detach();
        let subscriptions = vec![
            cx.observe(&mods, |_, _, cx| cx.notify()),
            cx.observe(&marks, |_, _, cx| cx.notify()),
            cx.subscribe_in(&mods, window, Self::follow),
            cx.subscribe(&search, |this, search, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = search.read(cx).value();
                    this.mods.update(cx, |mods, cx| mods.set_query(query, cx));
                }
            }),
        ];
        Self {
            mods,
            details,
            marks,
            list: None,
            look: Look::load(),
            details_open: true,
            items: VirtualState::new(cx),
            search,
            _subscriptions: subscriptions,
        }
    }

    /// Puts the list of characters to the left of the Mods. `narrow` when it shows only pictures.
    pub fn set_list(&mut self, list: AnyView, narrow: bool, cx: &mut Context<Self>) {
        self.list = Some((list, narrow));
        cx.notify();
    }

    /// Selects a Mod of the character and scrolls to it.
    pub fn show_mod(&mut self, name: SharedString, _: &mut Window, cx: &mut Context<Self>) {
        self.details_open = true;
        self.mods.update(cx, |mods, cx| mods.show(name, cx));
    }

    /// Follows a choice made elsewhere. Emits nothing.
    pub fn set_loaders(&mut self, loaders: LoaderFilter, _: &mut Window, cx: &mut Context<Self>) {
        self.mods.update(cx, |mods, cx| mods.set_loaders(loaders, cx));
    }

    /// Takes dropped files this page has a use for: a picture for the selected Mod. False leaves
    /// them to the caller.
    pub fn accept_files(&mut self, paths: Vec<PathBuf>, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let [file] = paths.as_slice() else { return false };
        let kind = file.extension().and_then(|kind| kind.to_str()).unwrap_or_default().to_ascii_lowercase();
        if !dialogs::PICTURES.contains(&kind.as_str()) || !self.details_open {
            return false;
        }
        self.mods.update(cx, |mods, cx| {
            let Some(name) = mods.selected().map(|item| item.name.clone()) else { return false };
            mods.set_preview_file(&name, file.clone(), cx);
            true
        })
    }

    /// The open outfit.
    pub fn section(&self, cx: &App) -> SharedString {
        self.mods.read(cx).section().clone()
    }

    fn follow(
        &mut self,
        _: &Entity<CharacterMods>,
        event: &CharacterModsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            CharacterModsEvent::LoadersChanged(loaders) => cx.emit(ModsEvent::LoadersChanged(loaders.clone())),
            CharacterModsEvent::Counts(total, loaders) => cx.emit(ModsEvent::Counts(*total, loaders.clone())),
            CharacterModsEvent::ListChanged => self.items.scroll_to_top(),
            CharacterModsEvent::Loaded => self.items.restore(self.mods.read(cx).last_place(cx)),
            CharacterModsEvent::Selected if self.details_open => {
                // Start at the size of the detail pane before the smaller card asks for the same file.
                let mods = self.mods.read(cx);
                let picture = mods.selected().and_then(|item| item.preview.as_ref()).map(Picture::source);
                let extent = self.details.read(cx).preview_height();
                qaqr_ui::picture::prefetch(picture, extent, window, cx);
            }
            CharacterModsEvent::Reveal(name) => self.reveal(name, cx),
            CharacterModsEvent::MoveRequested(name) => {
                if let Some(item) = self.mods.read(cx).get(name) {
                    let (title, path) = (item.display_name.clone().into(), item.path.clone());
                    cx.emit(ModsEvent::Move { game_mod: name.clone(), name: title, path });
                }
            }
            CharacterModsEvent::QueryCleared => {
                self.search.update(cx, |search, cx| search.set_value("", window, cx));
            }
            _ => {}
        }
    }

    fn reveal(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(position) = self.mods.read(cx).position(name) else { return };
        self.items.reveal_at(position, Reveal::Center);
        cx.notify();
    }

    fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.look = look;
        look.save();
        self.items.scroll_to_top();
        let mods = self.mods.read(cx);
        if let Some(position) = mods.selected().and_then(|item| mods.position(&item.name)) {
            self.items.reveal_at(position, Reveal::Center);
        }
        cx.notify();
    }

    /// Opens the import, which asks for files itself.
    fn import(&mut self, cx: &mut Context<Self>) {
        let section = Some(self.section(cx)).filter(|section| **section != *BASE_APPEARANCE_SECTION_ID);
        cx.emit(ModsEvent::Import { paths: Vec::new(), section });
    }

    /// Leads back to the first Mod, once it is far away.
    fn to_top(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let tokens = cx.tokens().clone();
        // A notice at the lower edge has that corner for itself.
        let is_free = self.mods.read(cx).pending_count() == 0;
        let offset = self.items.offset().y;
        // At the end of the list it lies in the area for more Mods and leaves every switch free.
        let edge = px(16.) + (cards::IMPORT_HEIGHT - TO_TOP) / 2.;
        (is_free && offset < px(-600.)).then(|| {
            div().absolute().right(edge).bottom(edge).glass(&tokens, TO_TOP / 2.).child(
                IconButton::new("top", Lucide::ArrowUp, t!("common.actions.backToTop")).size(TO_TOP).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.items.scroll_to_top();
                        cx.notify();
                    }),
                ),
            )
        })
    }

    /// The Mods an action is meant for: the chosen ones, or the selected one.
    fn targets(&self, cx: &App) -> Vec<SharedString> {
        let mods = self.mods.read(cx);
        if mods.is_choosing() {
            mods.chosen_in_order()
        } else {
            mods.selected().map(|item| item.name.clone().into()).into_iter().collect()
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.mods.read(cx).is_choosing() {
            self.mods.update(cx, |mods, cx| mods.choose_none(cx));
        } else if !mod_key(&self.mods, self.targets(cx), event, window, cx) {
            return;
        }
        cx.stop_propagation();
    }
}

impl Render for ModsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The details keep their place while the list is read for the first time.
        let mods = self.mods.read(cx);
        let has_details = mods.selected().is_some() || (!mods.is_loaded() && mods.error().is_none());
        let list = self.list.clone();
        let content = div().relative().size_full().child(self.content(window, cx)).children(self.to_top(cx));
        div().size_full().key_context("Mods").on_key_down(cx.listener(Self::on_key)).child(
            Panes::new("mods", "qaqr.panes.library")
                .when_some(list, |panes, (list, narrow)| {
                    let panes = panes.list(list);
                    if narrow {
                        panes.list_width(px(64.), px(64.), px(64.))
                    } else {
                        panes.list_width(px(236.), px(190.), px(340.))
                    }
                })
                .content(content)
                .content_min(MIN_CONTENT)
                .details(self.details.clone())
                .details_width(px(332.), px(300.), px(620.))
                .details_open(has_details && self.details_open),
        )
    }
}
