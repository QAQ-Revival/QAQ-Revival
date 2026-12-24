//! The page of a character in the main window: the Mods and the details of the selected one.

mod bar;
mod cards;
mod filters;
mod notices;

use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

use gpui_kit::component::input::InputEvent;
use qaqr_core::{
    characters::{
        directories::{LoaderCounts, ModCounts},
        skins::BASE_APPEARANCE_SECTION_ID,
    },
    dialogs::{FileFilter, PickOptions, pick_files},
    prefs, task,
    view::loaders::LoaderFilter,
};
use qaqr_ui::{collection::Reveal, prelude::*};

use super::{
    character::{CharacterMods, CharacterModsEvent, ModsTarget},
    details::ModDetails,
    dialogs,
    marks::MarkTools,
};

#[derive(Clone, Debug)]
pub enum ModsEvent {
    /// The user chose another loader here.
    LoadersChanged(LoaderFilter),
    /// What the character has now, after every read and every switch.
    Counts(ModCounts, Vec<LoaderCounts>),
    /// Files to install for this character. `section` is the open outfit; without one the Mod's
    /// name decides.
    Import { paths: Vec<PathBuf>, section: Option<SharedString> },
    /// The user wants to give a Mod to another character.
    Move { game_mod: SharedString, name: SharedString, path: PathBuf },
}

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
    /// The card a jump went to, lit up for a moment.
    pulse: Option<SharedString>,
    pulse_end: Option<Task<()>>,
    /// The width of the bar, which decides where the search is.
    width: Rc<Cell<Pixels>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ModsEvent> for ModsView {}

impl ModsView {
    pub fn new(target: ModsTarget, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mods = cx.new(|cx| CharacterMods::new(target, false, cx));
        let details = cx.new(|cx| ModDetails::new(&mods, window, cx));
        let marks = cx.new(|cx| MarkTools::new(&mods, cx));
        let search = cx.new(|cx| InputState::new(window, cx));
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
            pulse: None,
            pulse_end: None,
            width: Rc::default(),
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
            CharacterModsEvent::Reveal(name) => self.reveal(name.clone(), cx),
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

    fn reveal(&mut self, name: SharedString, cx: &mut Context<Self>) {
        let Some(position) = self.mods.read(cx).position(&name) else { return };
        self.items.reveal_at(position, Reveal::Center);
        self.pulse = Some(name);
        self.pulse_end = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(900)).await;
            let _ = this.update(cx, |this, cx| {
                this.pulse = None;
                cx.notify();
            });
        }));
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

    /// Asks for files and hands them to the import.
    fn pick_files(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let extensions = ["zip", "rar", "7z", "mp4"].map(str::to_owned).to_vec();
            let options = PickOptions {
                title: t!("desktop.mods.add"),
                filters: vec![FileFilter { name: "Mod".into(), extensions }],
                ..Default::default()
            };
            let paths = task::run(move || pick_files(&options)).await;
            let _ = this.update(cx, |this, cx| {
                if !paths.is_empty() {
                    let section = Some(this.section(cx)).filter(|section| **section != *BASE_APPEARANCE_SECTION_ID);
                    cx.emit(ModsEvent::Import { paths, section });
                }
            });
        })
        .detach();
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
        let keys = &event.keystroke;
        let targets = self.targets(cx);
        match (keys.key.as_str(), keys.modifiers.control) {
            ("escape", false) if self.mods.read(cx).is_choosing() => {
                self.mods.update(cx, |mods, cx| mods.choose_none(cx));
            }
            ("delete", false) if !targets.is_empty() => dialogs::delete(&self.mods, targets, window, cx),
            ("f2", false) if targets.len() == 1 => dialogs::rename(&self.mods, &targets[0], window, cx),
            ("v", true) if targets.len() == 1 => {
                self.mods.update(cx, |mods, cx| mods.paste_preview(&targets[0], cx));
            }
            _ => return,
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
        let content = self.content(window, cx);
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
                .content_min(px(340.))
                .details(self.details.clone())
                .details_width(px(340.), px(290.), px(620.))
                .details_open(has_details && self.details_open),
        )
    }
}
