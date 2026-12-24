//! The characters of the current game: the row above the Mods, and all of them in the side panel.

use qaqr_core::{
    characters::images::ImageSource,
    overlay::window as rules,
    prefs,
    view::{
        categories::LibraryCategory,
        character_list::{CharacterPreferences, CharacterRow, cover_initials, in_game},
    },
};
use qaqr_ui::{label::tooltip, prelude::*, surface::hairline};
use qaqr_ui_library::{
    library::{Library, LibraryEvent, LibraryExt as _, LoadState},
    overview::LibraryTools,
};

use crate::state::OverlayState;

const WITH_MODS_KEY: &str = "qaqm.overlay.charFilterModOnly";
/// How far the wheel turns over the row for one character: less than one step of a mouse wheel.
const WHEEL_STEP: Pixels = px(24.);

/// Another character is open, or none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub name: Option<SharedString>,
    /// The user went there, rather than the window by itself.
    pub by_user: bool,
}

/// The order of the characters here and which one is open. The characters themselves are shared
/// with the manager.
pub struct Characters {
    state: Entity<OverlayState>,
    library: Entity<Library>,
    /// What can be done to a character.
    tools: Entity<LibraryTools>,
    /// Characters without Mods are hidden.
    with_mods: bool,
    rows: Vec<CharacterRow>,
    current: Option<SharedString>,
    wheel: Pixels,
}

impl EventEmitter<Opened> for Characters {}

impl Characters {
    pub fn new(state: Entity<OverlayState>, cx: &mut Context<Self>) -> Self {
        let library = cx.library();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&library, |this, _, event: &LibraryEvent, cx| {
            if *event == LibraryEvent::Game {
                this.set_current(None, false, cx);
            }
            this.arrange(cx);
            this.choose(cx);
        })
        .detach();
        let mut this = Self {
            state,
            library,
            tools: cx.new(LibraryTools::new),
            with_mods: prefs::flag(WITH_MODS_KEY, true),
            rows: Vec::new(),
            current: None,
            wheel: px(0.),
        };
        this.arrange(cx);
        this.choose(cx);
        this
    }

    pub fn library(&self) -> &Entity<Library> {
        &self.library
    }
    pub fn current(&self) -> Option<&SharedString> {
        self.current.as_ref()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    pub fn load<'a>(&self, cx: &'a App) -> &'a LoadState {
        self.library.read(cx).state()
    }

    /// Puts the characters on screen first.
    pub fn arrange(&mut self, cx: &mut Context<Self>) {
        let (state, library) = (self.state.read(cx), self.library.read(cx));
        let selected = self.current.as_deref().unwrap_or_default();
        self.rows = in_game(
            library.characters(),
            library.preferences(),
            library.loaders(),
            !self.with_mods,
            selected,
            |name| state.is_on_screen(name),
            |name| library.categories().map(|categories| categories.of(name)).unwrap_or_default(),
        );
        cx.notify();
    }

    /// Keeps the open character, or opens the first one.
    fn choose(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        if *library.state() == LoadState::Loading {
            return;
        }
        if self.current.as_deref().is_none_or(|name| library.character(name).is_none()) {
            let first = self.rows.first().map(|row| library.characters()[row.index].name.clone().into());
            self.set_current(first, false, cx);
        }
    }

    fn set_current(&mut self, name: Option<SharedString>, by_user: bool, cx: &mut Context<Self>) {
        if self.current != name {
            self.current = name.clone();
            self.arrange(cx);
            cx.emit(Opened { name, by_user });
        }
    }

    pub fn open(&mut self, name: SharedString, cx: &mut Context<Self>) {
        CharacterPreferences::record_usage(self.library.read(cx).game_id(), &name, 1);
        self.set_current(Some(name), true, cx);
    }

    /// Opens a character without the user having asked for it.
    pub fn show(&mut self, name: SharedString, cx: &mut Context<Self>) {
        self.set_current(Some(name), false, cx);
    }

    fn name_of(&self, row: &CharacterRow, cx: &App) -> SharedString {
        self.library.read(cx).characters()[row.index].name.clone().into()
    }

    /// Goes to the character before or after the open one, around the end of the row.
    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.rows.len();
        if count < 2 {
            return;
        }
        let next = match self.position(cx) {
            Some(position) if forward => (position + 1) % count,
            Some(position) => (position + count - 1) % count,
            None => 0,
        };
        let name = self.name_of(&self.rows[next], cx);
        self.set_current(Some(name), true, cx);
    }

    /// Where the open character is in the row.
    pub fn position(&self, cx: &App) -> Option<usize> {
        self.rows.iter().position(|row| Some(&self.name_of(row, cx)) == self.current.as_ref())
    }

    fn turn_wheel(&mut self, delta: Pixels, cx: &mut Context<Self>) {
        if (delta > px(0.)) != (self.wheel > px(0.)) {
            self.wheel = px(0.);
        }
        self.wheel += delta;
        if self.wheel.abs() >= WHEEL_STEP {
            let forward = self.wheel < px(0.);
            self.wheel = px(0.);
            self.step(forward, cx);
        }
    }

    /// The character to show when the window opens: the open one when it is on screen, else the
    /// first one that is.
    pub fn on_screen(&self, cx: &App) -> Option<SharedString> {
        let state = self.state.read(cx);
        let open = self.current.clone().filter(|name| state.is_on_screen(name));
        open.or_else(|| self.rows.iter().map(|row| self.name_of(row, cx)).find(|name| state.is_on_screen(name)))
    }

    /// The menu of a character, by its name.
    fn menu_of(&self, name: &SharedString) -> impl Fn(&mut Window, &mut App) -> Menu + 'static {
        let (tools, name) = (self.tools.clone(), name.clone());
        move |_, cx| tools.update(cx, |tools, cx| tools.character_menu(&name, cx)).title(name.clone())
    }

    pub fn shows_with_mods_only(&self) -> bool {
        self.with_mods
    }
    pub fn toggle_with_mods(&mut self, cx: &mut Context<Self>) {
        self.with_mods = !self.with_mods;
        prefs::set_flag(WITH_MODS_KEY, self.with_mods);
        self.arrange(cx);
    }

    /// The faces of all rows, or of what a search finds among all characters.
    fn faces(&self, query: &str, cx: &App) -> Vec<Face> {
        let (state, library) = (self.state.read(cx), self.library.read(cx));
        let face = |row: &CharacterRow| {
            let item = &library.characters()[row.index];
            Face {
                name: item.name.clone().into(),
                label: match library.categories() {
                    Some(categories) => categories.label_of(&item.name).into(),
                    None => item.name.clone().into(),
                },
                cover: item.cover.clone(),
                enabled: row.counts.enabled_count,
                total: row.counts.mod_count,
                active: self.current.as_deref() == Some(&item.name),
                on_screen: state.is_on_screen(&item.name),
            }
        };
        if query.trim().is_empty() {
            return self.rows.iter().map(face).collect();
        }
        library.index().search(query).into_iter().map(|index| face(&library.row(index))).collect()
    }
}

/// A character's face, or the first letters of its name.
pub fn face(cover: Option<&ImageSource>, name: &str, size: Pixels, corner: Pixels, tokens: &Tokens) -> Div {
    let place = div().size(size).flex_none().rounded(corner).overflow_hidden();
    match cover {
        Some(cover) => place.child(Picture::source(cover).rounded(corner).focus(0.5, 0.1)),
        None => place
            .flex()
            .items_center()
            .justify_center()
            .bg(tokens.placeholder())
            .text_size(size * 0.34)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tokens.fg2)
            .child(cover_initials(name)),
    }
}

/// One character to choose.
#[derive(Clone)]
struct Face {
    name: SharedString,
    /// What it is called here; a folder for loose Mods has no name of its own.
    label: SharedString,
    cover: Option<ImageSource>,
    enabled: usize,
    total: usize,
    active: bool,
    on_screen: bool,
}

pub const STRIP: Pixels = px(82.);
const SLOT: Pixels = px(62.);

impl Face {
    fn draw(self, open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, tokens: &Tokens) -> Stateful<Div> {
        let color = if self.active { tokens.accent_text } else { tokens.fg2 };
        div()
            .id(ElementId::Name(self.name.clone()))
            .w(SLOT)
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(5.))
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .p(px(2.))
                    .rounded(px(16.))
                    .border_2()
                    .border_color(if self.active { tokens.accent } else { transparent_black() })
                    .child(face(self.cover.as_ref(), &self.name, px(44.), px(12.), tokens))
                    .when(!self.active, |frame| frame.hover(|style| style.border_color(tokens.line_strong)))
                    .when(self.on_screen, |frame| {
                        frame.child(
                            div()
                                .absolute()
                                .top(px(0.))
                                .left(px(0.))
                                .size(px(12.))
                                .rounded_full()
                                .border_2()
                                .border_color(tokens.bg)
                                .bg(tokens.success),
                        )
                    })
                    .when(self.enabled > 0, |frame| {
                        frame.child(
                            div()
                                .absolute()
                                .bottom(px(-1.))
                                .right(px(-3.))
                                .h(px(16.))
                                .min_w(px(16.))
                                .px(px(4.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .border_1()
                                .border_color(tokens.bg)
                                .bg(tokens.accent)
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.accent_fg)
                                .child(self.enabled.to_string()),
                        )
                    }),
            )
            .child(
                div()
                    .max_w_full()
                    .px(px(2.))
                    .truncate()
                    .text_size(text::TINY)
                    .font_weight(if self.active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(color)
                    .child(self.label.clone()),
            )
            .tooltip(tooltip(if self.on_screen {
                format!("{} · {} · {}/{}", self.label, t!("overlay.activity.detected"), self.enabled, self.total)
            } else {
                format!("{} · {}/{}", self.label, self.enabled, self.total)
            }))
            .on_click(open)
    }
}

/// The row of faces. The wheel over it goes from one character to the next.
pub fn strip<A: IntoElement>(
    characters: &Entity<Characters>,
    scroll: &ScrollHandle,
    all: A,
    cx: &App,
) -> impl IntoElement + use<A> {
    let tokens = cx.tokens().clone();
    let mut row = div().id("faces").h_full().flex().overflow_x_scroll().track_scroll(scroll).pr(px(8.));
    for item in characters.read(cx).faces("", cx) {
        let (menu, name) = (characters.read(cx).menu_of(&item.name), item.name.clone());
        let characters = characters.clone();
        let open = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            characters.update(cx, |list, cx| list.open(name.clone(), cx));
        };
        row = row.child(item.draw(open, &tokens).context_menu(menu));
    }
    div()
        .h(STRIP)
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .child(div().flex_none().pl(px(10.)).pr(px(4.)).child(all))
        .child(div().h(px(36.)).w(px(1.)).flex_none().bg(tokens.line))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .relative()
                .overflow_hidden()
                .child(row)
                .child(wheel_catcher(characters.clone())),
        )
}

/// Takes the wheel before the row scrolls by itself. Sideways it still does.
fn wheel_catcher(characters: Entity<Characters>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |row, (), window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                let delta = event.delta.pixel_delta(px(20.));
                let is_vertical = delta.y.abs() >= delta.x.abs() && delta.y != px(0.);
                if phase == DispatchPhase::Capture && is_vertical && row.contains(&event.position) {
                    cx.stop_propagation();
                    characters.update(cx, |list, cx| list.turn_wheel(delta.y, cx));
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// All characters with a search, for the side panel.
pub struct CharacterPicker {
    characters: Entity<Characters>,
    query: SharedString,
    found: Vec<Face>,
    /// The tabs of the library with the number of faces of each, for a library with several.
    tabs: Vec<(LibraryCategory, usize)>,
    grid: VirtualState,
}

impl CharacterPicker {
    pub fn new(characters: Entity<Characters>, cx: &mut Context<Self>) -> Self {
        cx.observe(&characters, |this, _, cx| this.search(cx)).detach();
        let mut this = Self { characters, query: SharedString::default(), found: Vec::new(), tabs: Vec::new(), grid: VirtualState::new(cx) };
        this.search(cx);
        this
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let list = self.characters.read(cx);
        let mut faces: Vec<_> = list.faces(&self.query, cx).into_iter().map(Some).collect();
        let sections = match list.library.read(cx).categories() {
            Some(categories) => categories.sections(faces.iter().flatten().map(|face| &*face.name)),
            None => Vec::new(),
        };
        if sections.len() < 2 {
            self.found = faces.into_iter().flatten().collect();
            self.tabs.clear();
        } else {
            self.tabs = sections.iter().map(|(tab, places)| (*tab, places.len())).collect();
            let places = sections.into_iter().flat_map(|section| section.1);
            self.found = places.filter_map(|place| faces[place].take()).collect();
        }
        cx.notify();
    }

    fn open(&mut self, place: usize, cx: &mut Context<Self>) {
        if let Some(face) = self.found.get(place) {
            let name = face.name.clone();
            self.characters.update(cx, |list, cx| list.open(name, cx));
            rules::close_side();
        }
    }

    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let with_mods = self.characters.read(cx).shows_with_mods_only();
        let hint = if with_mods { t!("overlay.characters.withModsToggle") } else { t!("overlay.characters.allToggle") };
        div()
            .p(px(10.))
            .pr(px(48.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .child(
                div().flex_1().min_w_0().child(
                    SearchField::new("character-search", self.query.clone())
                        .placeholder(t!("common.actions.search"))
                        .on_change(cx.listener(|this, query: &SharedString, _, cx| {
                            this.query = query.clone();
                            this.search(cx);
                        }))
                        // The first one found is usually the one meant.
                        .on_submit(cx.listener(|this, _: &SharedString, _, cx| this.open(0, cx))),
                ),
            )
            .child(
                IconButton::new("with-mods", Lucide::ListFilter, hint).active(with_mods).on_click(cx.listener(
                    |this, _, _, cx| this.characters.update(cx, |list, cx| list.toggle_with_mods(cx)),
                )),
            )
    }
}

impl Render for CharacterPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let body = if self.found.is_empty() {
            let text = match self.query.is_empty() {
                true => t!("overlay.characters.noLoadedMods"),
                false => t!("overlay.characters.noMatches"),
            };
            EmptyState::new(Lucide::UserRoundSearch, text).into_any_element()
        } else {
            let draw = cx.processor(|this: &mut Self, place: usize, _, cx| {
                let tokens = cx.tokens().clone();
                match this.found.get(place).cloned() {
                    Some(face) => {
                        let menu = this.characters.read(cx).menu_of(&face.name);
                        let open = cx.listener(move |this, _: &ClickEvent, _, cx| this.open(place, cx));
                        let face = face.draw(open, &tokens).context_menu(menu);
                        div().size_full().flex().justify_center().child(face).into_any_element()
                    }
                    None => div().into_any_element(),
                }
            });
            VirtualGrid::new("characters", &self.grid, self.found.len(), draw)
                .min_width(SLOT)
                .height_of(|_| STRIP)
                .gap(px(4.))
                .padding(px(8.))
                .current(self.found.iter().position(|face| face.active))
                .when(!self.tabs.is_empty(), |grid| {
                    let counts = self.tabs.iter().map(|tab| tab.1).collect();
                    let names: Vec<_> = self.tabs.iter().map(|tab| tab.0.label()).collect();
                    let color = tokens.fg2;
                    grid.sections(counts, px(28.), move |tab, _, _| {
                        div()
                            .size_full()
                            .px(px(6.))
                            .flex()
                            .items_center()
                            .text_size(text::SMALL)
                            .text_color(color)
                            .child(names[tab].clone())
                    })
                })
                .on_open(cx.listener(|this, place: &usize, _, cx| this.open(*place, cx)))
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.bar(cx))
            .child(hairline(&tokens))
            .child(div().flex_1().min_h_0().child(body))
    }
}
