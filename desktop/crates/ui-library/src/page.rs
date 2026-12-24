//! The library page: all characters, or one of them with its Mods beside the list of the others.

use std::path::PathBuf;

use qaqr_core::api::mods;
use qaqr_ui::{
    file_drop::FileDrop,
    prelude::*,
    session::LibraryTarget,
};

use crate::{
    characters::{self, CharacterList, CharacterPick, NarrowChanged},
    imports::{self, ImportTarget},
    library::{Library, LibraryEvent, LibraryExt as _},
    mods::{ModsEvent, ModsTarget, ModsView},
    overview::{LibraryTools, Overview, perform},
};

/// Below this width the list beside the Mods shows only pictures.
const TIGHT: Pixels = px(1120.);

/// The page. The window keeps it alive while another page is shown.
pub struct LibraryPage {
    library: Entity<Library>,
    overview: Entity<Overview>,
    open: Option<Open>,
    /// The window is too small for the names in the list.
    tight: bool,
}

/// The character whose Mods are shown.
struct Open {
    name: SharedString,
    game_mod: Option<SharedString>,
    list: Entity<CharacterList>,
    mods: Entity<ModsView>,
    _events: Subscription,
}

impl LibraryPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let library = cx.library();
        let session = cx.session();
        cx.subscribe_in(&session, window, |this, _, event: &SessionEvent, window, cx| {
            if *event == SessionEvent::RouteChanged {
                this.follow_route(window, cx);
            }
        })
        .detach();
        cx.subscribe_in(&library, window, |this, _, event: &LibraryEvent, window, cx| match event {
            LibraryEvent::Game => {
                // The character belongs to the former game.
                this.open = None;
                if matches!(cx.session().read(cx).route(), Route::Library(target) if target.character.is_some()) {
                    session::open(Route::default(), cx);
                }
                cx.notify();
            }
            LibraryEvent::Loaders => {
                let loaders = this.library.read(cx).loaders().clone();
                if let Some(open) = &this.open {
                    open.mods.update(cx, |mods, cx| mods.set_loaders(loaders, window, cx));
                }
            }
            LibraryEvent::Characters | LibraryEvent::Arrangement => {}
        })
        .detach();
        let overview = cx.new(|cx| Overview::new(window, cx));
        let tight = window.viewport_size().width < TIGHT;
        let mut this = Self { library, overview, open: None, tight };
        this.follow_route(window, cx);
        this
    }

    /// Shows what the route names. Another page's route leaves this one as it is.
    fn follow_route(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Route::Library(target) = cx.session().read(cx).route().clone() else { return };
        let Some(name) = target.character else {
            self.open = None;
            self.library.update(cx, |library, cx| library.set_open(None, cx));
            cx.notify();
            return;
        };
        self.library.update(cx, |library, cx| library.set_open(Some(name.clone()), cx));
        if let Some(open) = self.open.as_mut().filter(|open| open.name == name) {
            if let Some(game_mod) = target.game_mod.filter(|game_mod| open.game_mod.as_ref() != Some(game_mod)) {
                open.game_mod = Some(game_mod.clone());
                open.mods.update(cx, |mods, cx| mods.show_mod(game_mod, window, cx));
            }
            return;
        }
        let list = match self.open.take() {
            Some(open) => {
                // The list keeps its place and its search while characters are changed.
                open.list.update(cx, |list, cx| list.select(name.clone(), cx));
                open.list
            }
            None => {
                let list = cx.new(|cx| CharacterList::new(name.clone(), cx));
                cx.subscribe(&list, |this, _, _: &NarrowChanged, cx| this.place_list(cx)).detach();
                list
            }
        };
        let loaders = self.library.read(cx).loaders().clone();
        let shown = ModsTarget { character: name.clone(), game_mod: target.game_mod.clone(), loaders };
        let mods = cx.new(|cx| ModsView::new(shown, window, cx));
        let events = cx.subscribe_in(&mods, window, Self::mods_event);
        self.open = Some(Open { name, game_mod: target.game_mod, list, mods, _events: events });
        self.place_list(cx);
        cx.notify();
    }

    /// The list has another width now.
    fn place_list(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        let tight = self.tight;
        open.list.update(cx, |list, cx| list.set_tight(tight, cx));
        cx.notify();
    }

    fn mods_event(&mut self, _: &Entity<ModsView>, event: &ModsEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.open.as_ref().map(|open| open.name.clone()) else { return };
        match event {
            ModsEvent::LoadersChanged(loaders) => {
                self.library.update(cx, |library, cx| library.select_loader(&loaders.filter, cx));
            }
            ModsEvent::Counts(counts, loaders) => {
                self.library.update(cx, |library, cx| library.set_counts(&name, *counts, loaders.clone(), cx));
            }
            ModsEvent::Import { paths, section } => {
                let target = ImportTarget { character: Some(name), section: section.clone(), ..Default::default() };
                if paths.is_empty() {
                    imports::open(target, window, cx);
                } else {
                    imports::start(paths.clone(), target, window, cx);
                }
            }
            ModsEvent::Move { game_mod, name: title, .. } => {
                move_mod(name, game_mod.clone(), title.clone(), window, cx);
            }
        }
    }

    /// Files were released over the page.
    fn drop_files(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        let paths = paths.to_vec();
        let Some(open) = &self.open else {
            imports::start(paths, ImportTarget::default(), window, cx);
            return;
        };
        let taken = open.mods.update(cx, |mods, cx| mods.accept_files(paths.clone(), window, cx));
        if !taken {
            let section = open.mods.read(cx).section();
            let base = qaqr_core::characters::skins::BASE_APPEARANCE_SECTION_ID;
            let target = ImportTarget {
                character: Some(open.name.clone()),
                section: (section.as_ref() != base).then_some(section),
                ..Default::default()
            };
            imports::start(paths, target, window, cx);
        }
    }
}

/// Lets the user choose another character for a Mod and moves it there.
pub fn move_mod(from: SharedString, game_mod: SharedString, title: SharedString, window: &mut Window, cx: &mut App) {
    let options = CharacterPick {
        title: t!("desktop.library.moveTo", name = title).into(),
        except: Some(from.clone()),
        ..Default::default()
    };
    characters::pick(options, window, cx, move |target, window, cx| {
        let (from, game_mod, title, target) = (from.clone(), game_mod.clone(), title.clone(), target.clone());
        perform(
            move || {
                mods::move_mod_to_character(&from, &game_mod, &target, None)?;
                Ok(t!("characters.move.success", modName = title, targetCharacterName = target))
            },
            window,
            cx,
        );
    });
}

/// Opens the Mods of a character.
pub fn open_character(name: SharedString, cx: &mut App) {
    let target = LibraryTarget { character: Some(name), ..Default::default() };
    session::open(Route::Library(target), cx);
}

impl Render for LibraryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tight = window.viewport_size().width < TIGHT;
        if tight != self.tight {
            self.tight = tight;
            self.place_list(cx);
        }
        let tokens = cx.tokens().clone();
        let page = match &self.open {
            Some(open) => {
                let width = if open.list.read(cx).is_narrow() { px(64.) } else { px(236.) };
                div()
                    .size_full()
                    .flex()
                    .gap(px(8.))
                    .child(div().w(width).h_full().flex_none().overflow_hidden().island(&tokens).child(open.list.clone()))
                    .child(div().flex_1().min_w_0().h_full().child(open.mods.clone()))
                    .into_any_element()
            }
            None => self.overview.clone().into_any_element(),
        };
        let name = self.open.as_ref().map(|open| open.name.clone());
        let all = name.is_none();
        div().relative().size_full().child(page).child(
            FileDrop::new("library-files").target(
                move |paths, cx| {
                    // Over all characters a picture is meant for the card it is released on.
                    let for_a_card = all && LibraryTools::are_pictures(paths);
                    (!for_a_card).then(|| imports::drop_plan(paths, name.as_ref(), cx))
                },
                cx.listener(|this, paths: &[PathBuf], window, cx| this.drop_files(paths, window, cx)),
            ),
        )
    }
}
