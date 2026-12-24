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
pub mod registry;
pub mod status;
pub mod versions;

use std::collections::HashMap;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use qaqr_core::{api::games::GameInfo, prefs};
use qaqr_ui::prelude::*;

use nav::{
    Hit,
    modules::{self, LoaderState, Module},
};
use registry::{Head, OpenPage, PageDef};

actions!(qaqr_settings, [Search, NextHit, PreviousHit]);

const CONTEXT: &str = "Settings";
const COLUMN: Pixels = px(860.);
const BAR: Pixels = px(60.);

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
    focus: FocusHandle,
}

impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let context = Some(CONTEXT);
        cx.bind_keys([
            KeyBinding::new("ctrl-f", Search, context),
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
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("desktop.settings.search")));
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
            defs: [general::pages(), games::pages(), endfield::pages(), enhance::pages()].concat(),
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
            focus: cx.focus_handle(),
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

    pub(crate) fn choose(&mut self, scope: Scope, id: &'static str, part: &'static str, cx: &mut Context<Self>) {
        let section = if part.is_empty() { id.into() } else { format!("{id}:{part}").into() };
        cx.defer(move |cx| session::open(scope.route(section), cx));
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
        self.choose(hit.scope, hit.page, hit.part, cx);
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

    fn search_field(&self, tokens: &Tokens, _: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .h(height::CONTROL)
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(radius::CONTROL)
            .bg(tokens.field)
            .border_1()
            .border_color(tokens.line)
            .child(icon(Lucide::Search, px(15.), tokens.fg3))
            .child(Input::new(&self.search).appearance(false).cleanable(true))
    }

    fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let id = self.page(self.scope);
        let mut pages = self.modules(self.scope).iter().flat_map(|module| &module.pages);
        let label = pages.find(|page| page.id == id).map(|page| page.title.clone()).unwrap_or_default();
        let wide = self.defs.iter().any(|def| def.id == id && def.wide);
        let page = self.pages.get(&(self.scope, id)).cloned();
        let mut head = Head::new(label);
        if let Some(page) = &page {
            head = (page.head)(head, window, cx);
        }
        let Head { title, description, actions } = head;
        let lifted = self.scroll.offset().y < px(-1.);
        let column = || div().w_full().when(!wide, |column| column.max_w(COLUMN)).mx_auto().px(px(24.));
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .overflow_hidden()
            .island(&tokens)
            .child(
                div()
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
                            .children(page.map(|page| page.view)),
                    ),
            )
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
            .flex()
            .gap(px(8.))
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Search, window, cx| {
                this.search.update(cx, |search, cx| search.focus(window, cx));
            }))
            .on_action(cx.listener(|this, _: &NextHit, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousHit, _, cx| this.step(-1, cx)))
            .child(self.navigation(window, cx))
            .child(self.content(window, cx))
    }
}
