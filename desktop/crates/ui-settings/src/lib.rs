//! Settings of the program and of each game: one frame with two scopes.
//!
//! The frame keeps the navigation, the title bar and the scrolling. Pages come from the areas'
//! `pages()`, see [`registry`].

pub mod endfield;
mod enhance;
mod games;
mod general;
pub mod nav;
mod outbox;
mod paths;
pub mod registry;
pub mod status;
mod textures;
pub mod versions;
mod work;

use std::collections::HashMap;

use gpui_kit::component::input::InputEvent;
use qaqr_core::{api::games::GameInfo, prefs};
use qaqr_ui::prelude::*;

use nav::{
    Hit,
    modules::{self, LoaderState, Module},
};
use registry::{Head, Layout, OpenPage, PageDef};

actions!(qaqr_settings, [NextHit, PreviousHit]);

const CONTEXT: &str = "Settings";
const COLUMN: Pixels = px(860.);
/// The title bar. A page that fills the island begins beneath it.
pub(crate) const BAR: Pixels = px(60.);

/// The settings the current game has, or those of the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Scope {
    Game,
    General,
}

impl Scope {
    /// Where the page last opened is remembered.
    fn key(self) -> &'static str {
        match self {
            Scope::Game => "qaqm.settings.gamePage",
            Scope::General => "qaqm.settings.category",
        }
    }
    fn route(self, section: SharedString) -> Route {
        match self {
            Scope::Game => Route::GameSettings(Some(section)),
            Scope::General => Route::Settings(Some(section)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    /// What was clicked is in view.
    Click,
    Keys,
    Search,
}

/// Pages of every game that need no loader of their own.
fn own_pages() -> Vec<PageDef> {
    vec![
        PageDef::game("game-paths", |game, window, cx| cx.new(|cx| paths::PathsPage::new(game, window, cx)).into())
            .finds("", paths::PathsPage::FINDS),
        PageDef::game("texture-memory", |game, _, cx| cx.new(|cx| textures::TexturesPage::new(game, cx)).into())
            .fill()
            .finds("", textures::TexturesPage::FINDS),
    ]
}

/// The page. The window keeps it alive while another page is shown.
pub struct SettingsPage {
    defs: Vec<PageDef>,
    scope: Scope,
    chosen: HashMap<Scope, SharedString>,
    game: GameInfo,
    game_modules: std::rc::Rc<[Module]>,
    general_modules: std::rc::Rc<[Module]>,
    pages: HashMap<(Scope, &'static str), OpenPage>,
    /// The page the user sees, nothing while another part of the program is open.
    shown: Option<(Scope, &'static str)>,
    /// Loaders the user folded or unfolded, until the state of the loader changes.
    folds: HashMap<&'static str, (LoaderState, bool)>,
    scroll: ScrollHandle,
    nav_scroll: ScrollHandle,
    search: Entity<InputState>,
    query: SharedString,
    hits: Vec<Hit>,
    selected_hit: usize,
    /// How the navigation asked for the page that is about to open.
    asked: Option<Asked>,
    /// The list of pages has it after a click there; the arrow keys then open the next page.
    focus: FocusHandle,
}

impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.bind_keys([
            KeyBinding::new("down", NextHit, Some("Settings > Input")),
            KeyBinding::new("up", PreviousHit, Some("Settings > Input")),
        ]);
        let session = cx.session();
        cx.subscribe_in(&session, window, |this, _, event: &SessionEvent, window, cx| match event {
            SessionEvent::GameSwitched | SessionEvent::GamesChanged => this.read_game(window, cx),
            SessionEvent::RouteChanged => this.follow_route(window, cx),
            _ => {}
        })
        .detach();
        let updates = cx.updates();
        cx.observe(&updates, |_, _, cx| cx.notify()).detach();
        let search = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&search, window, |this, search, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                this.query = search.read(cx).value().trim().to_owned().into();
                this.look_up();
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.take(this.selected_hit, window, cx),
            _ => {}
        })
        .detach();
        let remembered = |scope: Scope, fallback: &str| prefs::get(scope.key()).unwrap_or_else(|| fallback.into()).into();
        let mut this = Self {
            defs: [general::pages(), own_pages(), games::pages(), endfield::pages(), enhance::pages()].concat(),
            scope: Scope::General,
            chosen: HashMap::from([
                (Scope::Game, remembered(Scope::Game, "game-paths")),
                (Scope::General, remembered(Scope::General, "general")),
            ]),
            game: GameInfo::default(),
            game_modules: Vec::new().into(),
            general_modules: modules::general().into(),
            pages: HashMap::new(),
            shown: None,
            folds: HashMap::new(),
            scroll: ScrollHandle::new(),
            nav_scroll: ScrollHandle::new(),
            search,
            query: SharedString::default(),
            hits: Vec::new(),
            selected_hit: 0,
            asked: None,
            focus: cx.focus_handle().tab_stop(true),
        };
        this.read_game(window, cx);
        this
    }

    fn read_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let game = cx.session().read(cx).game().cloned().unwrap_or_default();
        if game.id != self.game.id {
            if let Some((Scope::Game, _)) = self.shown {
                self.leave(window, cx);
            }
            self.pages.retain(|(scope, _), _| *scope == Scope::General);
            self.game_modules = if game.id.is_empty() { Vec::new() } else { modules::of_game(&game.id) }.into();
            self.folds.clear();
            self.look_up();
            self.reveal_in_navigation();
        }
        self.game = game;
        self.follow_route(window, cx);
        cx.notify();
    }

    /// The page of a scope that is open: the one chosen, or the first when the game has no such page.
    pub(crate) fn page(&self, scope: Scope) -> &'static str {
        let modules = self.modules(scope);
        let chosen = self.chosen.get(&scope).map_or("", |id| modules::resolve(id));
        let mut pages = modules.iter().flat_map(|module| &module.pages);
        let first = pages.clone().next().map_or("", |page| page.id);
        pages.find(|page| page.id == chosen).map_or(first, |page| page.id)
    }

    fn modules(&self, scope: Scope) -> &[Module] {
        match scope {
            Scope::Game => &self.game_modules,
            Scope::General => &self.general_modules,
        }
    }

    /// Shows what the route names. A section may name a part of the page too: `efmr-hotkeys:camera`.
    fn follow_route(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (scope, section) = match cx.session().read(cx).route().clone() {
            Route::GameSettings(section) => (Scope::Game, section),
            Route::Settings(section) => (Scope::General, section),
            _ => return self.leave(window, cx),
        };
        if self.modules(scope).is_empty() {
            // The games were not read yet. The route keeps what it names until they are.
            self.scope = scope;
            return cx.notify();
        }
        let mut part = None;
        if let Some(section) = section {
            let (id, rest) = section.split_once(':').map_or((&*section, None), |(id, part)| (id, Some(part)));
            part = rest.map(|part| SharedString::from(part.to_owned()));
            if self.chosen.get(&scope).is_none_or(|chosen| chosen != id) {
                prefs::set(scope.key(), id);
                self.chosen.insert(scope, id.to_owned().into());
            }
        }
        self.scope = scope;
        self.visit(part.clone(), window, cx);
        if part.is_some() {
            // The part is taken; the same link has to work again later.
            let route = scope.route(self.page(scope).into());
            cx.defer(move |cx| session::open(route, cx));
        }
    }

    /// Scrolls the navigation to the group with the open page.
    fn reveal_in_navigation(&self) {
        let page = self.page(self.scope);
        let holds = |module: &Module| module.pages.iter().any(|item| item.id == page);
        let Some(index) = self.modules(self.scope).iter().position(holds) else { return };
        // The game's name stands above its groups, a line below them.
        let before = match self.scope {
            Scope::Game => 1,
            Scope::General if self.game_modules.is_empty() => 0,
            Scope::General => self.game_modules.len() + 2,
        };
        self.nav_scroll.scroll_to_item(before + index);
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.shown.take().and_then(|key| self.pages.get(&key)).cloned() {
            (page.shown)(false, None, window, cx);
        }
    }

    fn visit(&mut self, part: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let key = (self.scope, self.page(self.scope));
        if self.shown == Some(key) && part.is_none() {
            return;
        }
        if self.shown != Some(key) {
            self.leave(window, cx);
            let asked = self.asked.take();
            if asked.is_some() {
                // The window takes the keyboard from a page that is left, but the list goes on.
                self.focus.focus(window, cx);
            }
            if asked != Some(Asked::Click) {
                self.reveal_in_navigation();
            }
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        if !self.pages.contains_key(&key)
            && let Some(def) = self.defs.iter().find(|def| def.id == key.1)
        {
            let page = (def.build.clone())(&self.game, window, cx);
            self.pages.insert(key, page);
        }
        self.shown = Some(key);
        if let Some(page) = self.pages.get(&key).cloned() {
            (page.shown)(true, part, window, cx);
        }
        cx.notify();
    }

    fn choose(&mut self, scope: Scope, id: &'static str, part: &'static str, asked: Asked, cx: &mut Context<Self>) {
        self.asked = (self.shown != Some((scope, id))).then_some(asked);
        let section = if part.is_empty() { id.into() } else { format!("{id}:{part}").into() };
        cx.defer(move |cx| session::open(scope.route(section), cx));
    }

    /// Opens the page above or below the open one, over both scopes and past folded groups.
    pub(crate) fn turn(&mut self, down: bool, cx: &mut Context<Self>) {
        let session = cx.session();
        let game = session.read(cx).game();
        let open = (self.scope, self.page(self.scope));
        let mut pages = Vec::new();
        for scope in [Scope::Game, Scope::General] {
            for module in self.modules(scope) {
                let holds_open = scope == open.0 && module.pages.iter().any(|page| page.id == open.1);
                if holds_open || self.is_open(module, LoaderState::of(game, module)) {
                    pages.extend(module.pages.iter().map(|page| (scope, page.id)));
                }
            }
        }
        let Some(index) = pages.iter().position(|page| *page == open) else { return };
        let next = if down { index + 1 } else { index.wrapping_sub(1) };
        if let Some((scope, id)) = pages.get(next) {
            self.choose(*scope, id, "", Asked::Keys, cx);
        }
    }

    fn is_open(&self, module: &Module, state: Option<LoaderState>) -> bool {
        let Some(state) = state else { return true };
        match self.folds.get(module.id) {
            Some((seen, open)) if *seen == state => *open,
            _ => state == LoaderState::Enabled,
        }
    }

    fn look_up(&mut self) {
        let scopes = [(Scope::Game, &*self.game_modules), (Scope::General, &*self.general_modules)];
        self.hits = nav::find(&self.query, scopes, &self.defs);
        self.selected_hit = 0;
    }

    /// Opens a hit of the search and ends the search.
    pub(crate) fn take(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hit) = self.hits.get(index).cloned() else { return };
        self.end_search(window, cx);
        if hit.row {
            qaqr_ui::settings::seek(hit.title, &self.scroll, cx);
        }
        self.choose(hit.scope, hit.page, hit.part, Asked::Search, cx);
    }

    fn end_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        self.query = SharedString::default();
        self.hits.clear();
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let last = self.hits.len().saturating_sub(1);
        self.selected_hit = self.selected_hit.saturating_add_signed(by).min(last);
        cx.notify();
    }

    fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let id = self.page(self.scope);
        let mut pages = self.modules(self.scope).iter().flat_map(|module| &module.pages);
        let label = pages.find(|page| page.id == id).map(|page| page.title.clone()).unwrap_or_default();
        let layout = self.defs.iter().find(|def| def.id == id).map(|def| def.layout).unwrap_or_default();
        let page = self.pages.get(&(self.scope, id)).cloned();
        let mut head = Head::new(label);
        if let Some(page) = &page {
            head = (page.head)(head, window, cx);
        }
        let Head { title, description, actions } = head;
        let lifted = layout == Layout::Fill || self.scroll.offset().y < px(-1.);
        let column = || div().w_full().when(layout == Layout::Column, |column| column.max_w(COLUMN)).mx_auto().px(px(24.));
        let missing = self.modules(self.scope).is_empty() && cx.session().read(cx).is_loaded();
        let view = match page {
            Some(page) => Some(page.view.into_any_element()),
            None if missing => {
                Some(EmptyState::new(Lucide::Gamepad2, t!("settings.game.chooseFirst")).into_any_element())
            }
            None => None,
        };
        let content = match layout {
            Layout::Fill => div().size_full().children(view).into_any_element(),
            Layout::Column | Layout::Wide => div()
                .id("settings-content")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .pt(BAR)
                .pb(px(32.))
                .child(
                    column()
                        .flex()
                        .flex_col()
                        .when_some(description, |column, text| {
                            column.child(div().pb(px(20.)).text_color(tokens.fg2).child(text))
                        })
                        .children(view),
                )
                .into_any_element(),
        };
        div()
            .size_full()
            .relative()
            .child(content)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(BAR)
                    .rounded_t(radius::ISLAND - px(1.))
                    .border_b_1()
                    .border_color(if lifted { tokens.line } else { gpui_kit::transparent_black() })
                    .when(lifted, |bar| bar.bar(&tokens))
                    .child(
                        column()
                            .h_full()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(theme::FONT_DISPLAY)
                                    .text_size(text::TITLE)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .children(actions),
                    ),
            )
    }
}

impl Focusable for SettingsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &NextHit, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousHit, _, cx| this.step(-1, cx)))
            .child(
                Panes::new("settings", "qaqr.panes.settings")
                    .list(self.navigation(cx))
                    .content(self.content(window, cx)),
            )
    }
}
