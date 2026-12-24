//! Everything the game has, by kind. The user comes to find the thing whose look is to change.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use qaqr_core::{
    api::arknights_preview::StoryKind,
    games::{
        arknights::view::{
            items::{self, Listed as _, Sort, Status},
            listed::{Section, Tab},
            roster::Class,
            stories::{self, runs},
        },
        definitions::ARKNIGHTS,
    },
    view::character_list::{CharacterListOptions, CharacterRow, Place as At, arrange},
};
use qaqr_ui::prelude::*;
use qaqr_ui_library::{
    imports::{self, ImportTarget},
    library::{LibraryEvent, LoadState},
    overview::{CoverShape, LibraryTools, PortraitCard, numbers, shape_button},
};

use super::{
    CompactOptions, Links, Target,
    filters::{Change, Choices, Filters, Group, character_sort, sort_of},
    tiles::{CAPTION, LONG_CAPTION, Line, Tile},
};
use crate::{
    library::{ArknightsLibrary, Contents},
    preview,
};

const OPERATOR_WIDTH: Pixels = px(152.);
const TILE_WIDTH: Pixels = px(208.);
const LINE_WIDTH: Pixels = px(270.);
const HEADING: Pixels = px(42.);
/// How long a list may take before it says what it waits for.
const PATIENCE: Duration = Duration::from_millis(1200);
/// Below this width the bar leaves out what a menu says too.
const ROOMY: Pixels = px(1200.);

/// A run of rows under one heading.
struct Heading {
    title: SharedString,
    count: usize,
    /// Shows only this group, or the whole kind.
    leads: Lead,
}

#[derive(Clone, Copy)]
enum Lead {
    Tab(Tab),
    Group(Group),
}

#[derive(Default)]
enum Rows {
    #[default]
    None,
    Operators(Vec<CharacterRow>),
    /// Positions in the directory's stories.
    Stories(Vec<usize>),
    /// Positions in the directory's items.
    Items(Vec<usize>),
}

impl Rows {
    fn len(&self) -> usize {
        match self {
            Self::None => 0,
            Self::Operators(rows) => rows.len(),
            Self::Stories(rows) | Self::Items(rows) => rows.len(),
        }
    }

    /// Adds what is not there yet.
    fn append(&mut self, more: Self) {
        match (self, more) {
            (Self::Operators(rows), Self::Operators(more)) => {
                let known: HashSet<usize> = rows.iter().map(|row| row.index).collect();
                rows.extend(more.into_iter().filter(|row| !known.contains(&row.index)));
            }
            (Self::Stories(rows), Self::Stories(more)) | (Self::Items(rows), Self::Items(more)) => {
                let known: HashSet<usize> = rows.iter().copied().collect();
                rows.extend(more.into_iter().filter(|at| !known.contains(at)));
            }
            _ => {}
        }
    }
}

/// A list of one kind of thing as it is arranged now.
#[derive(Default)]
struct Arranged {
    rows: Rows,
    headings: Vec<Heading>,
    /// The kinds there are to choose from, with their numbers.
    groups: Vec<(Group, usize)>,
}

pub(super) struct Overview {
    library: Entity<ArknightsLibrary>,
    tools: Entity<LibraryTools>,
    links: Links,
    compact: Option<CompactOptions>,
    tab: Tab,
    filters: HashMap<Tab, Filters>,
    /// One list for a kind, several on the page of everything.
    lists: Vec<(Tab, Arranged)>,
    grid: VirtualState,
    /// The width of the page of everything in the last frame.
    width: Rc<Cell<Pixels>>,
    places: HashMap<Tab, qaqr_ui::collection::ScrollPlace>,
    current: Option<usize>,
    /// Things with Mods of each kind.
    counts: HashMap<Tab, usize>,
    searching: bool,
    /// One of the tools is at work.
    working: bool,
    /// What the lists were arranged from.
    arranged: Option<Contents>,
}

impl Overview {
    pub fn new(compact: Option<CompactOptions>, links: Links, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let library = ArknightsLibrary::global(cx);
        cx.observe(&library, |this, library, cx| {
            let contents = library.read(cx).contents();
            if this.arranged.as_ref() == Some(&contents) { cx.notify() } else { this.arrange(cx) }
        })
        .detach();
        let shared = library.read(cx).shared().clone();
        cx.subscribe(&shared, |this, _, _: &LibraryEvent, cx| this.arrange(cx)).detach();
        let tools = cx.new(LibraryTools::new);
        cx.observe(&tools, |this, tools, cx| {
            // The user had everything read again, or tidied.
            let working = tools.read(cx).is_busy();
            if std::mem::replace(&mut this.working, working) && !working {
                this.library.update(cx, |library, cx| library.everything_changed(cx));
            }
            cx.notify();
        })
        .detach();
        let mut this = Self {
            library,
            tools,
            links,
            compact,
            tab: Tab::All,
            filters: HashMap::new(),
            lists: Vec::new(),
            grid: VirtualState::new(cx),
            width: Rc::default(),
            places: HashMap::new(),
            current: None,
            counts: HashMap::new(),
            searching: false,
            working: false,
            arranged: None,
        };
        this.arrange(cx);
        this
    }

    /// Reads everything from the disk again and says so.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tools.update(cx, |tools, cx| tools.refresh(window, cx));
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    fn filter(&self) -> Filters {
        self.filters.get(&self.tab).cloned().unwrap_or_default()
    }

    pub fn select(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.places.insert(self.tab, self.grid.place());
            self.tab = tab;
            self.current = None;
            self.arrange(cx);
            match self.places.get(&tab) {
                Some(place) => self.grid.restore(place.clone()),
                None => self.grid.scroll_to_top(),
            }
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Filters), cx: &mut Context<Self>) {
        change(self.filters.entry(self.tab).or_default());
        self.current = None;
        self.grid.scroll_to_top();
        self.arrange(cx);
    }

    fn apply(&mut self, change: Change, cx: &mut Context<Self>) {
        if let (Change::Sort(sort), Tab::Operators) = (change, self.tab) {
            let shared = self.library.read(cx).shared().clone();
            shared.update(cx, |library, cx| {
                library.arrange(|preferences| preferences.set_sort(character_sort(sort)), cx)
            });
        }
        self.change(
            |filters| match change {
                Change::Group(group) => filters.group = group,
                Change::Status(status) => (filters.status, filters.favorites) = (Some(status), false),
                Change::Favorites(on) => filters.favorites = on,
                Change::Sort(sort) => filters.sort = sort,
            },
            cx,
        );
    }

    fn search(&mut self, query: SharedString, cx: &mut Context<Self>) {
        if self.filter().query != query {
            self.change(|filters| filters.query = query, cx);
            // Enter opens the first match.
            self.current = (!self.filter().query.is_empty()).then_some(0);
        }
    }

    /// What is listed when the user chose nothing: things with Mods where there are any. A search
    /// finds everything the game has.
    fn status(&self, tab: Tab) -> Status {
        let filters = self.filter();
        let has_mods = self.counts.get(&tab).is_some_and(|count| *count > 0);
        filters.status.unwrap_or(match has_mods && filters.query.is_empty() {
            true => Status::WithMods,
            false => Status::Everything,
        })
    }

    /// Which rows there are, in which order. Called when something changed, never while drawing.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let directory = library.directory().clone();
        let shared = library.shared().read(cx);
        self.arranged = Some(library.contents());
        self.counts.clear();
        let operators = shared
            .characters()
            .iter()
            .filter(|character| stories::is_operator(character) && character.counts.mod_count > 0);
        self.counts.insert(Tab::Operators, operators.count());
        self.counts.insert(Tab::Story, directory.stories.iter().filter(|story| story.mod_count() > 0).count());
        for item in directory.items.iter().filter(|item| item.mod_count() > 0) {
            *self.counts.entry(item.tab).or_default() += 1;
        }
        let tabs = if self.tab == Tab::All { &Tab::EVERY[1..] } else { std::slice::from_ref(&self.tab) };
        let recent = items::recent();
        let lists = tabs.iter().map(|tab| {
            let status = self.status(*tab);
            let mut arranged = self.arrange_tab(*tab, status, &recent, cx);
            // A row on the page of everything is always full: what has Mods, then the others.
            if self.tab == Tab::All && self.filter().status.is_none() && status == Status::WithMods {
                let mut others = self.arrange_tab(*tab, Status::Everything, &recent, cx).rows;
                if let Rows::Items(rows) = &mut others {
                    rows.sort_by_key(|at| !directory.items[*at].is_named());
                }
                arranged.rows.append(others);
            }
            (*tab, arranged)
        });
        self.lists = lists.collect();
        cx.notify();
    }

    fn arrange_tab(&self, tab: Tab, status: Status, recent: &[String], cx: &App) -> Arranged {
        // On the page of everything one search counts for every kind.
        let filters = self.filter();
        let own = self.tab == tab;
        let group = filters.group.filter(|_| own);
        let library = self.library.read(cx);
        let directory = library.directory();
        match tab {
            Tab::Operators => {
                let shared = library.shared().read(cx);
                let preferences = shared.preferences();
                let options = CharacterListOptions {
                    preferences,
                    sort: preferences.sort,
                    show_empty: status == Status::Everything,
                    loaders: shared.loaders(),
                    query: &filters.query,
                    filled_first: true,
                };
                let class = |name: &str| library.operator(name).and_then(|operator| operator.class);
                let mut found = arrange(shared.characters(), shared.index(), &options, stories::is_operator);
                let characters = shared.characters();
                found.retain(|row| match status {
                    Status::Enabled => row.counts.enabled_count > 0,
                    Status::Disabled => row.counts.enabled_count == 0,
                    _ => true,
                });
                if filters.favorites {
                    found.retain(|row| preferences.is_pinned(&characters[row.index].name));
                }
                let groups = Class::ALL.into_iter().filter_map(|wanted| {
                    let count = found.iter().filter(|row| class(&characters[row.index].name) == Some(wanted)).count();
                    (count > 0).then_some((Group::Class(wanted), count))
                });
                let groups = groups.collect();
                if let Some(Group::Class(wanted)) = group {
                    found.retain(|row| class(&characters[row.index].name) == Some(wanted));
                }
                Arranged { rows: Rows::Operators(found), headings: Vec::new(), groups }
            }
            Tab::Story => {
                let kind = if let Some(Group::Story(kind)) = group { Some(kind) } else { None };
                let (mut rows, kinds) = stories::listing(&directory.stories, &filters.query, kind, status);
                let mut headings = Vec::new();
                let ranges = runs(rows.len(), |at| directory.stories[rows[at]].kind);
                for range in ranges {
                    let kind: StoryKind = directory.stories[rows[range.start]].kind;
                    // Chapters keep the order they are told in.
                    if filters.sort != Sort::Recent || !own {
                        items::sort(&mut rows[range.clone()], &directory.stories, filters.sort, recent);
                    }
                    headings.push(Heading {
                        title: stories::kind_name(kind).into(),
                        count: range.len(),
                        leads: Lead::Group(Group::Story(kind)),
                    });
                }
                let groups = kinds.into_iter().map(|(kind, count)| (Group::Story(kind), count)).collect();
                Arranged { rows: Rows::Stories(rows), headings, groups }
            }
            _ => {
                let section = if let Some(Group::Section(section)) = group { Some(section) } else { None };
                let (mut rows, sections) = items::listing(&directory.items, tab, &filters.query, section, status);
                let mut headings = Vec::new();
                for range in runs(rows.len(), |at| directory.items[rows[at]].section) {
                    let section: Section = directory.items[rows[range.start]].section;
                    items::sort(&mut rows[range.clone()], &directory.items, filters.sort, recent);
                    headings.push(Heading {
                        title: section.name().into(),
                        count: range.len(),
                        leads: Lead::Group(Group::Section(section)),
                    });
                }
                let groups = sections.into_iter().map(|(section, count)| (Group::Section(section), count)).collect();
                Arranged { rows: Rows::Items(rows), headings, groups }
            }
        }
    }

    fn choices(&self, cx: &App) -> Choices {
        let filters = self.filter();
        let sort = if self.tab == Tab::Operators {
            sort_of(self.library.read(cx).shared().read(cx).preferences().sort)
        } else {
            filters.sort
        };
        let groups = match &self.lists[..] {
            [(_, only)] if self.tab != Tab::All => only.groups.clone(),
            _ => Vec::new(),
        };
        Choices {
            operators: self.tab == Tab::Operators,
            groups,
            group: filters.group,
            status: self.status(self.tab),
            favorites: filters.favorites,
            sort,
        }
    }

    fn target(&self, tab: Tab, arranged: &Rows, at: usize, cx: &App) -> Option<Target> {
        let library = self.library.read(cx);
        let directory = library.directory();
        Some(match arranged {
            Rows::Operators(rows) => {
                let shared = library.shared().read(cx);
                Target::Operator(shared.characters().get(rows.get(at)?.index)?.name.clone().into())
            }
            Rows::Stories(rows) => Target::Story(directory.stories.get(*rows.get(at)?)?.id.clone().into()),
            Rows::Items(rows) => Target::Item(directory.items.get(*rows.get(at)?)?.id.clone().into()),
            Rows::None => Target::Tab(tab),
        })
    }

    fn open(&mut self, tab: Tab, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, arranged)) = self.lists.iter().find(|(own, _)| *own == tab) else { return };
        let Some(target) = self.target(tab, &arranged.rows, at, cx) else { return };
        if let Target::Story(id) | Target::Item(id) = &target {
            items::remember(id);
        }
        self.current = Some(at);
        (self.links.open.clone())(target, None, window, cx);
    }

    /// One thing of a list.
    fn cell(&mut self, tab: Tab, at: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((_, arranged)) = self.lists.iter().find(|(own, _)| *own == tab) else {
            return div().into_any_element();
        };
        let library = self.library.read(cx);
        let directory = library.directory().clone();
        let current = self.current == Some(at) && self.tab == tab;
        let open = cx.listener(move |this, _: &ClickEvent, window, cx| this.open(tab, at, window, cx));
        match &arranged.rows {
            Rows::Operators(rows) => {
                let shared = library.shared().read(cx);
                let Some(character) = rows.get(at).and_then(|row| shared.characters().get(row.index)) else {
                    return div().into_any_element();
                };
                let name = SharedString::from(character.name.clone());
                let title =
                    library.operator(&name).map_or_else(|| name.clone(), |operator| operator.title.clone().into());
                let (on, all) = match &character.parts {
                    Some(parts) => (parts.enabled_part_count, parts.part_count),
                    None => (character.counts.enabled_count, character.counts.mod_count),
                };
                let (pinned, cover, bare) =
                    (shared.preferences().is_pinned(&name), character.cover.clone(), character.counts.mod_count == 0);
                let tokens = cx.tokens().clone();
                let (menu_tools, drop_tools) = (self.tools.clone(), self.tools.clone());
                let (menu_name, drop_name) = (name.clone(), name.clone());
                PortraitCard::new(name.clone(), title)
                    .cover(cover.as_ref())
                    .pinned(pinned)
                    .faded(bare && self.counts.get(&Tab::Operators).is_some_and(|count| *count > 0))
                    .current(current)
                    .when(!bare, |card| card.corner(numbers(on, all, &tokens)))
                    .menu(move |_, cx| menu_tools.update(cx, |tools, cx| tools.character_menu(&menu_name, cx)))
                    .on_drop(move |paths, window, cx| {
                        drop_tools.update(cx, |tools, cx| tools.drop_files(&drop_name, paths.to_vec(), window, cx))
                    })
                    .on_click(open)
                    .into_any_element()
            }
            Rows::Stories(rows) => match rows.get(at).and_then(|at| directory.stories.get(*at)) {
                Some(story) => Tile::story(story).current(current).on_click(open).into_any_element(),
                None => div().into_any_element(),
            },
            Rows::Items(rows) => match rows.get(at).and_then(|at| directory.items.get(*at)) {
                Some(item) => {
                    let tile = Tile::item(item).current(current).on_click(open);
                    if tab == Tab::Audio { Line::new(tile).into_any_element() } else { tile.into_any_element() }
                }
                None => div().into_any_element(),
            },
            Rows::None => div().into_any_element(),
        }
    }

    fn cell_shape(&self, tab: Tab) -> (Pixels, fn(Pixels) -> Pixels) {
        let narrow = self.compact.is_some();
        let tile = if narrow { px(170.) } else { TILE_WIDTH };
        match tab {
            // Three beside each other in the narrow window, so that names have room.
            Tab::Operators => {
                let shape = CoverShape::of(ARKNIGHTS);
                let least = shape.least_width(if narrow { px(112.) } else { OPERATOR_WIDTH });
                (least, match shape {
                    CoverShape::Square => |width| width,
                    CoverShape::Upright => |width| (width * CoverShape::Upright.aspect()).round(),
                    CoverShape::Wide => |width| (width * CoverShape::Wide.aspect()).round(),
                })
            }
            Tab::Audio => (LINE_WIDTH, |_| px(40.)),
            Tab::Story => (tile, |width| (width * 9. / 16.).round() + LONG_CAPTION),
            _ => (tile, |width| (width * 9. / 16.).round() + CAPTION),
        }
    }

    fn heading(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.lists.first().and_then(|(_, arranged)| arranged.headings.get(at)) {
            Some(heading) => heading_line(heading.title.clone(), heading.count, heading.leads, cx),
            None => div().into_any_element(),
        }
    }

    fn follow(&mut self, lead: Lead, window: &mut Window, cx: &mut Context<Self>) {
        match lead {
            Lead::Tab(tab) => (self.links.open.clone())(Target::Tab(tab), None, window, cx),
            Lead::Group(group) => self.apply(Change::Group(Some(group)), cx),
        }
    }

    /// One kind of thing, all of it.
    fn list(&mut self, insets: Insets, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.tab;
        let Some((_, arranged)) = self.lists.first() else { return div().into_any_element() };
        let (min_width, height) = self.cell_shape(tab);
        let counts: Vec<_> = arranged.headings.iter().map(|heading| heading.count).collect();
        let can_reorder = tab == Tab::Operators
            && self.filter().query.is_empty()
            && self.choices(cx).sort == Sort::Recent
            && self.filter().group.is_none();
        // Asked only for what is on the screen; a kind can have thousands.
        let own = cx.entity();
        let key = move |at: usize, cx: &App| {
            let this = own.read(cx);
            this.lists.first().and_then(|(_, arranged)| this.target(tab, &arranged.rows, at, cx))
        };
        let gap = if self.compact.is_some() { px(10.) } else { px(14.) };
        VirtualGrid::new(
            "things",
            &self.grid,
            arranged.rows.len(),
            cx.processor(move |this: &mut Self, at: usize, window: &mut Window, cx: &mut Context<Self>| {
                this.cell(tab, at, window, cx)
            }),
        )
        .min_width(min_width)
        .height_of(height)
        .gap(gap)
        .top(insets.top)
        .when(counts.len() > 1, |grid| grid.sections(counts, HEADING, cx.processor(Self::heading)).section_gap(px(10.)))
        .key(move |at, _, cx| key(at, cx))
        .current(self.current)
        .on_select(cx.listener(|this, at: &usize, _, cx| {
            this.current = Some(*at);
            cx.notify();
        }))
        .on_open(cx.listener(move |this, at: &usize, window, cx| this.open(tab, *at, window, cx)))
        .when(can_reorder, |grid| {
            grid.draggable(|at, _, _| Lift::one(at))
                .on_move(cx.listener(|this, moved: &Moved, window, cx| this.move_operator(moved, window, cx)))
        })
        .into_any_element()
    }

    /// The first of every kind, with the way to all of it.
    fn everything(&mut self, insets: Insets, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let known = self.width.get();
        let width = if known > px(0.) { known } else { window.viewport_size().width - px(84.) };
        let inner = width - px(32.);
        let gap = px(14.);
        let kinds: Vec<_> = self
            .lists
            .iter()
            .map(|(tab, arranged)| (*tab, arranged.rows.len()))
            .filter(|(tab, count)| *count > 0 || self.awaits(*tab, cx))
            .collect();
        let mut sections = Vec::new();
        for (tab, count) in kinds {
            let (min_width, height) = self.cell_shape(tab);
            let columns = (((inner + gap) / (min_width + gap)).floor() as usize).max(1);
            let cell = (inner - gap * (columns - 1) as f32) / columns as f32;
            // One full row of each kind, which the cards share evenly. Fewer things keep that size.
            // A kind still being read keeps its row, so that nothing moves when it arrives.
            let cells = (0..columns).map(|at| {
                let place = div().flex_1().min_w_0().h(height(cell));
                match count {
                    0 => place.rounded(radius::CARD).bg(cx.tokens().placeholder()),
                    _ if at < count => place.child(self.cell(tab, at, window, cx)),
                    _ => place,
                }
            });
            let cells: Vec<_> = cells.collect();
            sections.push(
                div()
                    .flex()
                    .flex_col()
                    .child(div().h(HEADING).child(heading_line(tab.name().into(), count, Lead::Tab(tab), cx)))
                    .child(div().w_full().flex().gap(gap).children(cells)),
            );
        }
        div()
            .relative()
            .size_full()
            .child(measure(self.width.clone()).absolute().inset_0())
            .child(ScrollArea::new("everything").child(
                div().pt(insets.top + px(4.)).px(px(16.)).pb(px(20.)).flex().flex_col().gap(px(20.)).children(sections),
            ))
            .into_any_element()
    }

    fn move_operator(&mut self, moved: &Moved, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, Arranged { rows: Rows::Operators(rows), .. })) = self.lists.first() else { return };
        let shared = self.library.read(cx).shared().clone();
        let (name, place) = {
            let library = shared.read(cx);
            let name_at = |at: usize| Some(library.characters().get(rows.get(at)?.index)?.name.clone());
            let Some(name) = moved.items.first().and_then(|at| name_at(*at)) else { return };
            let last = rows.len().checked_sub(1).and_then(name_at).map(|other| (other, false));
            (name, name_at(moved.before).map(|other| (other, true)).or(last))
        };
        let Some((other, before)) = place else { return };
        let saved = shared.update(cx, |library, cx| {
            library.move_character(&name, if before { At::Before(&other) } else { At::After(&other) }, cx)
        });
        window
            .spawn(cx, async move |cx| {
                if let Err(error) = saved.await {
                    let _ = cx.update(|window, cx| Toast::error(&error).show_in(window, cx));
                }
            })
            .detach();
    }

    /// Whether the things of a kind the game has are still being read.
    fn awaits(&self, tab: Tab, cx: &App) -> bool {
        let library = self.library.read(cx);
        library.error().is_none()
            && match tab {
                Tab::Operators => *library.shared().read(cx).state() == LoadState::Loading,
                Tab::Story => !library.has_stories(),
                _ => !library.has_game(),
            }
    }

    /// Whether what is listed may still grow.
    fn is_loading(&self, cx: &App) -> bool {
        let library = self.library.read(cx);
        if library.error().is_some() {
            return false;
        }
        match self.tab {
            Tab::All | Tab::Operators => *library.shared().read(cx).state() == LoadState::Loading,
            Tab::Story => !library.has_mods() || !library.has_stories(),
            _ => !library.has_mods() || !library.has_game(),
        }
    }

    fn body(&mut self, insets: Insets, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let state = self.library.read(cx).shared().read(cx).state().clone();
        if state == LoadState::MissingFolder {
            let name = self.library.read(cx).shared().read(cx).game().map(|game| game.name.clone()).unwrap_or_default();
            return EmptyState::new(Lucide::FolderX, t!("characters.errors.modsFolderUnset", name = name))
                .action(
                    Button::new("settings", t!("characters.actions.openGameSettings"))
                        .primary()
                        .on_click(|_, _, cx| session::open(Route::GameSettings(Some("game-paths".into())), cx)),
                )
                .into_any_element();
        }
        if let LoadState::Failed(error) = state {
            let shared = self.library.read(cx).shared().clone();
            let retry =
                InlineError::new(error).on_retry(move |_, cx| shared.update(cx, |library, cx| library.reload(cx)));
            return div().size_full().flex().items_center().justify_center().child(retry).into_any_element();
        }
        let is_empty = self.lists.iter().all(|(_, arranged)| arranged.rows.len() == 0);
        if is_empty {
            return if self.is_loading(cx) { self.placeholders(insets, window, cx) } else { self.nothing(cx) };
        }
        if self.tab == Tab::All { self.everything(insets, window, cx) } else { self.list(insets, cx) }
    }

    fn placeholders(&self, insets: Insets, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (min_width, height) = self.cell_shape(self.tab);
        let grid = VirtualGrid::new("placeholders", &self.grid, 24, |_, _, cx| {
            div().size_full().rounded(radius::CARD).bg(cx.tokens().placeholder())
        })
        .min_width(min_width)
        .height_of(height)
        .top(insets.top);
        // Said once it takes longer than a glance. Reading the game for the first time does.
        let since = *window.use_keyed_state("reading since", cx, |_, _| Instant::now()).read(cx);
        let waited = since.elapsed();
        if waited < PATIENCE {
            window.request_animation_frame();
        }
        let tokens = cx.tokens().clone();
        let note = (waited >= PATIENCE).then(|| {
            div().absolute().inset_0().flex().items_center().justify_center().child(
                div()
                    .px(px(16.))
                    .h(px(44.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .glass(&tokens, radius::CARD)
                    .text_color(tokens.fg2)
                    .child(Spinner::new())
                    .child(t!("desktop.arknights.reading")),
            )
        });
        div().size_full().relative().child(grid).children(note).into_any_element()
    }

    /// Nothing fits the search or the filter, or there is nothing yet.
    fn nothing(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.filter().query.is_empty() || self.choices(cx).is_set() {
            return EmptyState::new(Lucide::SearchX, t!("characters.search.noMatches"))
                .action(Button::new("clear", t!("desktop.arknights.showEverything")).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.change(
                            |filters| {
                                *filters = Filters {
                                    status: Some(Status::Everything),
                                    sort: filters.sort,
                                    ..Default::default()
                                }
                            },
                            cx,
                        );
                    },
                )))
                .into_any_element();
        }
        EmptyState::new(Lucide::Shirt, t!("arknights.categories.empty"))
            .detail(t!("arknights.library.drop"))
            .action(import_button().primary())
            .into_any_element()
    }

    fn tools_menu(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Menu {
        let menu = self.tools.update(cx, |tools, cx| tools.library_menu(cx));
        menu.separator().item(
            MenuItem::new(t!("arknights.preview.openBundle"))
                .icon(Lucide::FileSearch)
                .on_click(|_, window, cx| preview::open_file(window, cx)),
        )
    }

    fn search_field(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        SearchField::new(("search", self.tab as usize), self.filter().query)
            .placeholder(if self.tab == Tab::Operators {
                t!("characters.search.placeholder")
            } else {
                t!("arknights.categories.search")
            })
            .on_change(cx.listener(|this, query: &SharedString, _, cx| this.search(query.clone(), cx)))
            .on_submit(cx.listener(|this, _: &SharedString, window, cx| {
                let first = this.lists.iter().find(|(_, arranged)| arranged.rows.len() > 0).map(|(tab, _)| *tab);
                if let Some(tab) = first {
                    this.open(tab, this.current.unwrap_or(0), window, cx);
                }
            }))
    }

    /// One row: which kind, then searching and the filter, then what concerns the library.
    fn bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let roomy = window.viewport_size().width > ROOMY;
        let mut tabs = Segmented::new("kinds", self.tab);
        for tab in Tab::EVERY {
            tabs = tabs.option(tab, tab.name());
            if let Some(count) = self.counts.get(&tab).filter(|count| roomy && **count > 0) {
                tabs = tabs.count(count.to_string());
            }
        }
        let choices = self.choices(cx);
        let busy = self.tools.read(cx).is_busy();
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(tabs.on_change(cx.listener(|this, tab: &Tab, window, cx| {
                (this.links.open.clone())(Target::Tab(*tab), None, window, cx);
            })))
            .child(div().flex_1())
            .child(div().w(px(if roomy { 220. } else { 150. })).child(self.search_field(cx)))
            .when(matches!(self.tab, Tab::All | Tab::Operators), |bar| {
                let this = cx.weak_entity();
                bar.child(shape_button(ARKNIGHTS, move |cx| {
                    let _ = this.update(cx, |_, cx| cx.notify());
                }))
            })
            .map(|bar| {
                let is_set = choices.is_set();
                let menu = view_menu(cx, |this: &mut Self, _, cx| this.choices(cx).menu(Self::apply, cx));
                if roomy {
                    bar.child(
                        Button::new("filter", choices.summary())
                            .icon(Lucide::ListFilter)
                            .selected(is_set)
                            .align_end()
                            .menu(menu),
                    )
                } else {
                    bar.child(
                        IconButton::new("filter", Lucide::ListFilter, choices.summary())
                            .active(is_set)
                            .align_end()
                            .menu(menu),
                    )
                }
            })
            .child(import_button())
            .child(
                IconButton::new("more", Lucide::Ellipsis, t!("common.actions.more"))
                    .loading(busy)
                    .align_end()
                    .menu(view_menu(cx, Self::tools_menu)),
            )
    }

    /// The header of the narrow window: the kind's name opens the others.
    fn compact_bar(&mut self, options: &CompactOptions, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let choices = self.choices(cx);
        let is_set = choices.is_set();
        let kinds = view_menu(cx, |this: &mut Self, _, _| {
            let open = this.links.open.clone();
            Menu::new().items(Tab::EVERY[1..].iter().map(|tab| {
                let (tab, open) = (*tab, open.clone());
                let count = this.counts.get(&tab).copied().unwrap_or_default();
                MenuItem::choice(tab.name(), tab == this.tab)
                    .trailing(if count > 0 { count.to_string() } else { String::new() })
                    .on_click(move |_, window, cx| open(Target::Tab(tab), None, window, cx))
            }))
        });
        let searching = self.searching;
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(TitleMenu::new("kind", self.tab.name()).menu(kinds))
                    .child(div().flex_1().h(px(36.)).window_control_area(WindowControlArea::Drag))
                    .child(
                        IconButton::new("find", Lucide::Search, t!("overlay.library.search"))
                            .size(px(36.))
                            .active(searching)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.searching = !this.searching;
                                if !this.searching {
                                    this.search(SharedString::default(), cx);
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        IconButton::new("filter", Lucide::ListFilter, choices.summary())
                            .size(px(36.))
                            .active(is_set)
                            .align_end()
                            .menu(view_menu(cx, |this: &mut Self, _, cx| this.choices(cx).menu(Self::apply, cx))),
                    )
                    .children(options.controls.as_ref().map(|controls| controls(window, cx))),
            )
            .when(searching, |bar| bar.child(self.search_field(cx)))
            .when(is_set, |bar| {
                bar.child(div().text_size(text::SMALL).text_color(tokens.fg2).child(self.choices(cx).summary()))
            })
            .into_any_element()
    }
}

/// Notes the width it is given and draws again when that is another one.
fn measure(width: Rc<Cell<Pixels>>) -> Canvas<()> {
    canvas(
        move |bounds, window, _| {
            if width.replace(bounds.size.width) != bounds.size.width {
                window.request_animation_frame();
            }
        },
        |_, (), _, _| {},
    )
}

/// Quiet beside a library: the accent belongs to the button that starts the game.
fn import_button() -> Button {
    Button::new("import", t!("characters.import.title"))
        .icon(Lucide::Plus)
        .on_click(|_, window, cx| imports::open(ImportTarget::default(), window, cx))
}

/// A heading that shows its kind alone when it is clicked.
fn heading_line(title: SharedString, count: usize, lead: Lead, cx: &mut Context<Overview>) -> AnyElement {
    let tokens = cx.tokens().clone();
    let group = SharedString::from(format!("heading {title}"));
    div()
        .id(title.clone())
        .group(group.clone())
        .h_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .cursor_pointer()
        .child(div().text_size(text::LARGE).font_weight(FontWeight::SEMIBOLD).child(title))
        .when(count > 0, |line| {
            line.child(div().text_size(text::SMALL).text_color(tokens.fg3).child(count.to_string()))
        })
        .child(div().opacity(0.5).group_hover(group, |style| style.opacity(1.)).child(icon(
            Lucide::ChevronRight,
            px(15.),
            tokens.fg2,
        )))
        .on_click(cx.listener(move |this, _, window, cx| this.follow(lead, window, cx)))
        .into_any_element()
}

impl Render for Overview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let bar = match self.compact.clone() {
            Some(options) => self.compact_bar(&options, window, cx),
            None => self.bar(window, cx).into_any_element(),
        };
        let body = cx.processor(|this: &mut Self, insets: Insets, window: &mut Window, cx: &mut Context<Self>| {
            this.body(insets, window, cx)
        });
        let page = ScrollPage::new("library").bar(bar).body(body);
        if self.compact.is_some() {
            return div().size_full().child(page).into_any_element();
        }
        div()
            .size_full()
            .overflow_hidden()
            .island(&tokens)
            .child(page.corner(radius::ISLAND - px(1.)))
            .into_any_element()
    }
}
