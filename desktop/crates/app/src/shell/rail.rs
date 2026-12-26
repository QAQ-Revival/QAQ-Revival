//! The column at the left: the pages above, the games below.

use gpui_kit::base::TestSupportExt as _;
use qaqr_core::{api::games::GameInfo, prefs};
use qaqr_ui::{
    Assets,
    focus::{Focusable as _, focus_handle, focus_ring},
    label::tooltip,
    motion,
    prelude::*,
};

use super::{
    games::{self, GameList},
    order::{self, DragPicture, Dragged, Sorting},
};

pub const WIDTH: Pixels = px(76.);
const ORDER_KEY: &str = "qaqm.navigationOrder";
const TABS: &str = "tabs";
const GAMES: &str = "games";
const GAME_STEP: Pixels = px(50.);
/// Below this window height the tabs stand closer together.
const COMPACT: Pixels = px(780.);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Library,
    Downloads,
    Presets,
    Gacha,
    Game,
    Settings,
}

impl Tab {
    /// The ones the user can put into another order.
    const MOVABLE: [Tab; 4] = [Tab::Library, Tab::Downloads, Tab::Presets, Tab::Gacha];

    /// The name the order is stored with.
    const fn id(self) -> &'static str {
        match self {
            Tab::Library => "characters",
            Tab::Downloads => "modmarket",
            Tab::Presets => "presets",
            Tab::Gacha => "gacha",
            Tab::Game => "game-settings",
            Tab::Settings => "settings",
        }
    }
    const fn icon(self) -> Lucide {
        match self {
            Tab::Library => Lucide::LayoutGrid,
            Tab::Downloads => Lucide::Compass,
            Tab::Presets => Lucide::Layers,
            Tab::Gacha => Lucide::Sparkles,
            Tab::Game => Lucide::Gamepad2,
            Tab::Settings => Lucide::Settings2,
        }
    }
    fn label(self) -> String {
        match self {
            Tab::Library => t!("desktop.rail.library"),
            Tab::Downloads => t!("desktop.rail.downloads"),
            Tab::Presets => t!("desktop.rail.presets"),
            Tab::Gacha => t!("desktop.rail.gacha"),
            Tab::Game => t!("desktop.rail.game"),
            Tab::Settings => t!("desktop.rail.settings"),
        }
    }
    fn hint(self, game: Option<&GameInfo>) -> Option<String> {
        match (self, game) {
            (Tab::Gacha, _) => Some(t!("gacha.title")),
            (Tab::Game, Some(game)) => Some(t!("games.settingsLabel", name = game.name)),
            _ => None,
        }
    }
    fn route(self) -> Route {
        match self {
            Tab::Library => Route::default(),
            Tab::Downloads => Route::Downloads(Default::default()),
            Tab::Presets => Route::Presets,
            Tab::Gacha => Route::Gacha,
            Tab::Game => Route::GameSettings(None),
            Tab::Settings => Route::Settings(None),
        }
    }
    fn of(route: &Route) -> Self {
        match route {
            Route::Library(_) => Tab::Library,
            Route::Downloads(_) => Tab::Downloads,
            Route::Presets => Tab::Presets,
            Route::Gacha => Tab::Gacha,
            Route::GameSettings(_) => Tab::Game,
            Route::Settings(_) => Tab::Settings,
        }
    }
}

pub struct Rail {
    /// Around everything in the rail, to tell whether the keyboard is here.
    pub focus: FocusHandle,
    list: Entity<GameList>,
    /// All movable tabs in the user's order, by id.
    order: Vec<SharedString>,
    tabs: Sorting,
    games: Sorting,
    /// Routes as they were left, so a tab leads back to where its page stands.
    last: Vec<Route>,
}

impl Rail {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.subscribe(&cx.session(), |rail, session, event: &SessionEvent, cx| {
            match event {
                SessionEvent::RouteChanged => rail.remember(session.read(cx).route().clone()),
                SessionEvent::GameSwitched => rail.last.retain(|route| matches!(route, Route::Downloads(_) | Route::Settings(_))),
                _ => {}
            }
            cx.notify();
        })
        .detach();
        cx.observe(&cx.session(), |_, _, cx| cx.notify()).detach();
        cx.observe(&cx.updates(), |_, _, cx| cx.notify()).detach();
        let stored: Vec<String> = prefs::json(ORDER_KEY).unwrap_or_default();
        let mut order: Vec<SharedString> = Tab::MOVABLE.map(|tab| tab.id().into()).to_vec();
        order.sort_by_key(|id| stored.iter().position(|other| *other == **id).unwrap_or(usize::MAX));
        Self { focus: cx.focus_handle(), list: cx.new(GameList::new), order, tabs: Sorting::default(), games: Sorting::default(), last: Vec::new() }
    }

    fn remember(&mut self, route: Route) {
        self.last.retain(|other| !other.same_page(&route));
        self.last.push(route);
    }

    /// Opens the page of a tab as it was left; the tab of the open page leads to its start.
    fn open(&self, tab: Tab, cx: &mut App) {
        let current = Tab::of(cx.session().read(cx).route());
        let start = tab.route();
        let last = self.last.iter().find(|route| current != tab && route.same_page(&start)).cloned();
        session::open(last.unwrap_or(start), cx);
    }

    fn shown_tabs(&self, cx: &App) -> Vec<Tab> {
        let gacha = cx.session().read(cx).is_game("wuthering-waves");
        let find = |id: &SharedString| Tab::MOVABLE.into_iter().find(|tab| tab.id() == &**id);
        let mut tabs: Vec<Tab> = self.order.iter().filter_map(find).filter(|tab| gacha || *tab != Tab::Gacha).collect();
        tabs.extend([Tab::Game, Tab::Settings]);
        tabs
    }

    fn set_order(&mut self, visible: Vec<SharedString>, cx: &mut Context<Self>) {
        self.order = order::merge(&self.order, &visible);
        prefs::set_json(ORDER_KEY, &self.order.iter().map(|id| id.to_string()).collect::<Vec<_>>());
        cx.notify();
    }

    fn render_mark(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mark = Picture::loaded("mark", || Ok(Assets.load("icon.png")?.unwrap_or_default().into_owned()));
        div().h(px(60.)).w_full().flex().flex_none().items_center().justify_center().window_control_area(WindowControlArea::Drag).child(
            div()
                .id("home")
                .occlude()
                .size(px(36.))
                .cursor_pointer()
                .hover(|style| style.opacity(0.86))
                .child(mark.bare().contain())
                .tooltip(tooltip(t!("navigation.charactersOverview")))
                .on_click(cx.listener(|_, _, _, cx| session::open(Route::default(), cx))),
        )
    }

    fn render_tabs(&mut self, step: Pixels, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        self.tabs.settle(cx);
        let tabs = self.shown_tabs(cx);
        let movable: Vec<SharedString> =
            tabs.iter().filter(|tab| Tab::MOVABLE.contains(tab)).map(|tab| tab.id().into()).collect();
        let (current, game) = {
            let session = cx.session();
            let session = session.read(cx);
            (Tab::of(session.route()), session.game().cloned())
        };
        let place = tabs.iter().position(|tab| *tab == current).unwrap_or(0);
        let marker = step * motion::animate("rail-marker", place as f32, motion::NORMAL, window, cx);
        let shape = step - px(4.);
        let items: Vec<_> = tabs
            .iter()
            .enumerate()
            .map(|(slot, tab)| {
                let id: SharedString = tab.id().into();
                let top = order::glide(TABS, &id, slot, step, window, cx);
                let active = *tab == current;
                let color = if active { tokens.accent_text } else { tokens.fg2 };
                let tab = *tab;
                let dragged = Dragged { list: TABS, id: id.clone() };
                let focus = focus_handle(&ElementId::from(id.clone()), window, cx);
                let (key_id, ids) = (id.clone(), movable.clone());
                div()
                    .id(id.clone())
                    .test_support()
                    .control(&focus)
                    .on_key_down(cx.listener(move |rail, event: &KeyDownEvent, _, cx| {
                        if let Some(order) = order::step_of(event).and_then(|down| order::stepped(&ids, &key_id, down)) {
                            rail.set_order(order, cx);
                        }
                    }))
                    .role(Role::Tab)
                    .aria_label(tab.label())
                    .absolute()
                    .top(top)
                    .left(px(8.))
                    .w(WIDTH - px(16.))
                    .h(shape)
                    .rounded(px(14.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(5.))
                    .cursor_pointer()
                    .text_size(text::TINY)
                    .line_height(px(14.))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(color)
                    .when(!active, |item| item.hover(|style| style.bg(tokens.hover).text_color(tokens.fg)))
                    .when(self.tabs.is_dragged(&id), |item| item.opacity(0.35))
                    .child(icon(tab.icon(), px(20.), color))
                    .child(tab.label())
                    .child(focus_ring(&focus, px(14.), &tokens))
                    .when_some(tab.hint(game.as_ref()), |item, hint| item.tooltip(tooltip(hint)))
                    .on_click(cx.listener(move |rail, _, _, cx| rail.open(tab, cx)))
                    .when(Tab::MOVABLE.contains(&tab) && movable.len() > 1, |item| {
                        item.on_drag(dragged, move |_, _, _, cx| cx.new(|_| DragPicture::new(move |cx| tab_picture(tab, cx))))
                    })
            })
            .collect();
        div()
            .relative()
            .w_full()
            .h(step * tabs.len() as f32)
            .flex_none()
            .child(
                div().absolute().top(marker).left(px(8.)).w(WIDTH - px(16.)).h(shape).rounded(px(14.)).bg(tokens.accent_soft).child(
                    div()
                        .absolute()
                        .left(px(-8.))
                        .top(shape / 2. - px(10.))
                        .w(px(3.))
                        .h(px(20.))
                        .rounded_r(px(3.))
                        .bg(tokens.accent),
                ),
            )
            .children(items)
            .on_drag_move(cx.listener(move |rail, event: &DragMoveEvent<Dragged>, _, cx| {
                let dragged = event.drag(cx).clone();
                if dragged.list == TABS {
                    let offset = event.event.position.y - event.bounds.top();
                    if let Some(order) = rail.tabs.moved(&movable, &dragged.id, offset, step) {
                        rail.set_order(order, cx);
                    }
                }
            }))
    }

    fn render_games(&mut self, room: Pixels, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.games.settle(cx);
        let session = cx.session();
        let (games, current, switching) = {
            let session = session.read(cx);
            let games: Vec<GameInfo> = session.games().cloned().collect();
            (games, session.game_id().map(str::to_owned), session.switching().map(str::to_owned))
        };
        let fitting = (room / GAME_STEP).floor().max(1.) as usize;
        let place = games.iter().position(|game| Some(&game.id) == current.as_ref());
        let range = order::window_around(games.len(), fitting, place);
        let ids: Vec<SharedString> = games.iter().map(|game| game.id.clone().into()).collect();
        let shown = ids[range.clone()].to_vec();
        let items: Vec<_> = games[range.clone()]
            .iter()
            .enumerate()
            .map(|(slot, game)| {
                let id: SharedString = game.id.clone().into();
                let top = order::glide(GAMES, &id, slot, GAME_STEP, window, cx);
                let state = GameState {
                    active: Some(&game.id) == current.as_ref(),
                    busy: Some(&game.id) == switching.as_ref(),
                    waiting: switching.is_some(),
                    updates: cx.updates().read(cx).count_of(&game.id),
                    dragged: self.games.is_dragged(&id),
                    only: games.len() < 2,
                };
                div().absolute().top(top).left_0().child(self.render_game(game, state, window, cx))
            })
            .collect();
        div()
            .relative()
            .w_full()
            .h(GAME_STEP * shown.len() as f32)
            .flex_none()
            .children(items)
            .on_drag_move(cx.listener(move |rail, event: &DragMoveEvent<Dragged>, _, cx| {
                let dragged = event.drag(cx).clone();
                if dragged.list == GAMES {
                    let offset = event.event.position.y - event.bounds.top();
                    let moved = rail.games.moved(&shown, &dragged.id, offset, GAME_STEP);
                    reorder(|ids| moved.map(|moved| order::merge(ids, &moved)), cx);
                    cx.notify();
                }
            }))
    }

    fn render_game(&self, game: &GameInfo, state: GameState, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let id: SharedString = game.id.clone().into();
        let key = |name: &str| ElementId::from(SharedString::from(format!("{name}-{id}")));
        let shown = motion::animate(key("game-shown"), if state.active { 1. } else { 0. }, motion::NORMAL, window, cx);
        let dimmed = if state.waiting && !state.busy { 0.45 } else { 0.74 };
        let dragged = Dragged { list: GAMES, id: id.clone() };
        let (picture, switch, settings) = (game.clone(), game.id.clone(), game.id.clone());
        let name = game.name.clone();
        let focus = focus_handle(&ElementId::from(id.clone()), window, cx);
        let key_id = id.clone();
        div()
            .id(id)
            .test_support()
            .control(&focus)
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                if let Some(down) = order::step_of(event) {
                    reorder(|ids| order::stepped(ids, &key_id, down), cx);
                }
            }))
            .role(Role::Button)
            .aria_label(game.name.clone())
            .relative()
            .w(WIDTH)
            .h(px(42.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(state.dragged, |item| item.opacity(0.35))
            .child(
                div()
                    .relative()
                    .size(px(42.))
                    .p(px(3.))
                    .rounded(px(14.))
                    .border_2()
                    .border_color(tokens.accent.opacity(shown))
                    .child(focus_ring(&focus, px(14.), &tokens))
                    .child(
                        div()
                            .size_full()
                            .opacity(dimmed + (1. - dimmed) * shown.max(if state.busy { 1. } else { 0. }))
                            .hover(|style| style.opacity(1.))
                            .child(GameIcon::new(game).rounded(px(9.))),
                    )
                    .when(state.busy, |tile| {
                        let spinner = gpui_kit::component::spinner::Spinner::new().color(white());
                        tile.child(
                            div()
                                .absolute()
                                .inset(px(3.))
                                .rounded(px(9.))
                                .bg(black().opacity(0.5))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(spinner),
                        )
                    })
                    .when(state.updates > 0, |tile| {
                        tile.child(
                            div()
                                .absolute()
                                .top(px(-1.))
                                .right(px(-1.))
                                .size(px(11.))
                                .rounded_full()
                                .border_2()
                                .border_color(tokens.bg)
                                .bg(tokens.info),
                        )
                    }),
            )
            .tooltip(tooltip(match state.updates {
                0 => game.name.clone(),
                count => format!("{}\n{}", game.name, t!("games.updates.availableCount", count = count)),
            }))
            .on_click(cx.listener(move |_, _, _, cx| super::switch(switch.clone(), cx)))
            .on_drag(dragged, move |_, _, _, cx| {
                let game = picture.clone();
                cx.new(|_| game_picture(game))
            })
            .context_menu(move |_, _| {
                let (open, hide) = (settings.clone(), settings.clone());
                Menu::new()
                    .title(name.clone())
                    .item(MenuItem::new(t!("desktop.games.settings")).icon(Lucide::Gamepad2).on_click(move |_, _, cx| {
                        super::switch_and_open(open.clone(), Route::GameSettings(None), cx);
                    }))
                    .item(MenuItem::new(t!("desktop.games.hide")).icon(Lucide::EyeOff).disabled(state.only).on_click(
                        move |_, _, cx| {
                            let id = hide.clone();
                            cx.spawn(async move |cx| {
                                if let Err(error) = games::set_hidden(id, true).await {
                                    cx.update(|cx| Toast::error(&error).show(cx));
                                }
                            })
                            .detach();
                        },
                    ))
            })
    }
}

/// Puts the visible games into another order, if `change` has one.
pub fn reorder(change: impl FnOnce(&[SharedString]) -> Option<Vec<SharedString>>, cx: &mut App) {
    let session = cx.session();
    let ids = |hidden: bool, cx: &App| -> Vec<SharedString> {
        let games = session.read(cx).all_games().iter().filter(|game| hidden || !game.hidden);
        games.map(|game| game.id.clone().into()).collect()
    };
    let (all, visible) = (ids(true, cx), ids(false, cx));
    if let Some(order) = change(&visible) {
        let order = order::merge(&all, &order).iter().map(|id| id.to_string()).collect();
        session.update(cx, |session, cx| session.reorder(order, cx));
    }
}

/// The icon of a game while it is dragged.
pub fn game_picture(game: GameInfo) -> DragPicture {
    DragPicture::new(move |cx| {
        let shadow = cx.tokens().shadow_popover();
        let icon = GameIcon::new(&game).rounded(px(10.));
        div().size(px(40.)).rounded(px(10.)).shadow(shadow).child(icon).into_any_element()
    })
}

#[derive(Clone, Copy)]
struct GameState {
    active: bool,
    /// It is being switched to.
    busy: bool,
    /// A switch is running, to this or to another one.
    waiting: bool,
    updates: usize,
    dragged: bool,
    /// The last one that is shown cannot be hidden.
    only: bool,
}

fn tab_picture(tab: Tab, cx: &mut App) -> AnyElement {
    let tokens = cx.tokens().clone();
    div()
        .size(px(56.))
        .glass(&tokens, px(14.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .text_size(text::TINY)
        .text_color(tokens.fg)
        .child(icon(tab.icon(), px(20.), tokens.fg))
        .child(tab.label())
        .into_any_element()
}

impl Render for Rail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let height = window.viewport_size().height;
        let step = if height < COMPACT { px(52.) } else { px(60.) };
        let tabs = self.shown_tabs(cx).len() as f32;
        // The mark, the tabs, the line with its margins, the list of all games, and the margin at the foot.
        let room = height - px(60.) - step * tabs - px(27.) - px(36.) - px(10.);
        let list = self.list.clone();
        div()
            .size_full()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .items_center()
            .child(self.render_mark(cx))
            .child(self.render_tabs(step, window, cx))
            .child(div().w_full().flex_1().window_control_area(WindowControlArea::Drag))
            .child(div().w(px(28.)).h(px(1.)).flex_none().mb(px(13.)).bg(tokens.line_strong))
            .child(self.render_games(room, window, cx))
            .child(
                div().h(px(36.)).flex_none().flex().items_center().child(
                    IconButton::new("all-games", Lucide::Ellipsis, t!("desktop.rail.allGames"))
                        .size(px(32.))
                        .popover(move |_, _| list.clone()),
                ),
            )
            .child(div().h(px(10.)).flex_none())
    }
}
