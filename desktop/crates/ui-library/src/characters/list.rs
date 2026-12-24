//! The island beside a character's Mods, so that going from one character to another never leaves
//! the page.

use qaqr_core::{
    prefs,
    view::{
        categories::LibraryCategory,
        character_list::{CharacterRow, rail},
    },
};
use qaqr_ui::prelude::*;

use super::CharacterItem;
use crate::library::{Heading, Library, LibraryEvent, LibraryExt as _, category_menu};

const NARROW_KEY: &str = "qaqr.characterRailCollapsed";
/// Where everything visible begins and ends: the arrow, the field, the portraits, the counts.
const EDGE: Pixels = px(12.);
/// The space of a row beside its content, which its fill covers.
const INSET: Pixels = px(8.);
/// A round button reaches this far beyond its icon.
const BUTTON_RIM: Pixels = px(9.);
const HEAD: Pixels = px(96.);
const NARROW_HEAD: Pixels = px(88.);

/// The characters with Mods, or those a search finds. Clicking one opens it.
pub struct CharacterList {
    library: Entity<Library>,
    list: VirtualState,
    selected: SharedString,
    query: SharedString,
    rows: Vec<CharacterRow>,
    sections: Vec<(Heading, usize)>,
    current: Option<usize>,
    narrow: bool,
}

/// The list was folded to pictures, or unfolded.
pub struct NarrowChanged;

impl EventEmitter<NarrowChanged> for CharacterList {}

impl CharacterList {
    pub fn new(selected: SharedString, cx: &mut Context<Self>) -> Self {
        let library = cx.library();
        cx.subscribe(&library, |this, _, event: &LibraryEvent, cx| {
            if *event == LibraryEvent::Game {
                this.query = SharedString::default();
            }
            this.arrange(cx);
        })
        .detach();
        let mut this = Self {
            library,
            list: VirtualState::new(cx),
            selected,
            query: SharedString::default(),
            rows: Vec::new(),
            sections: Vec::new(),
            current: None,
            narrow: prefs::flag(NARROW_KEY, false),
        };
        this.arrange(cx);
        this.reveal();
        this
    }

    /// Marks another character as the open one.
    pub fn select(&mut self, name: SharedString, cx: &mut Context<Self>) {
        if self.selected != name {
            self.selected = name;
            self.arrange(cx);
            self.reveal();
        }
    }

    /// Whether only pictures are shown.
    pub fn is_narrow(&self) -> bool {
        self.narrow
    }

    fn reveal(&self) {
        if let Some(current) = self.current {
            self.list.reveal(current);
        }
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let characters = library.characters();
        let rows = rail(
            characters,
            library.index(),
            library.preferences(),
            library.loaders(),
            &self.query,
            &self.selected,
            |character| library.is_on_view(character),
        );
        let (rows, sections) = library.divide(rows, true, false);
        self.current = rows.iter().position(|row| characters[row.index].name == *self.selected);
        self.rows = rows;
        self.sections = sections;
        cx.notify();
    }

    fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else { return };
        let name = self.library.read(cx).characters()[row.index].name.clone();
        crate::open_character(name.into(), cx);
    }

    fn fold(&mut self, cx: &mut Context<Self>) {
        self.narrow = !self.narrow;
        prefs::set_flag(NARROW_KEY, self.narrow);
        cx.emit(NarrowChanged);
        cx.notify();
    }

    fn row(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let library = self.library.read(cx);
        let Some((row, character)) =
            self.rows.get(index).and_then(|row| Some((row, library.characters().get(row.index)?)))
        else {
            return div().into_any_element();
        };
        CharacterItem::new("character", library.title(&character.name), character.cover.as_ref())
            .symbol(library.symbol(&character.name))
            .counts(row.counts)
            .active(character.name == *self.selected)
            .narrow(self.narrow)
            .on_click(cx.listener(move |this, _, _, cx| this.open(index, cx)))
            .into_any_element()
    }

    fn head(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let has_categories = self.library.read(cx).layout().tabs.len() > 1;
        let category = self.library.read(cx).category();
        let back = category.map_or_else(|| t!("characters.rail.allCharacters"), LibraryCategory::label);
        let go_back = |_: &ClickEvent, _: &mut Window, cx: &mut App| session::open(Route::default(), cx);
        let bar = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .rounded_t(radius::ISLAND - px(1.))
            .block_mouse_except_scroll()
            .bar(&tokens)
            .border_b_1()
            .border_color(tokens.line);
        if self.narrow {
            return bar
                .h(NARROW_HEAD)
                .items_center()
                .justify_center()
                .gap(px(4.))
                .child(IconButton::new("back", Lucide::LayoutGrid, back).on_click(go_back))
                .child(
                    IconButton::new("fold", Lucide::PanelLeftOpen, t!("characters.rail.expand"))
                        .on_click(cx.listener(|this, _, _, cx| this.fold(cx))),
                );
        }
        bar.h(HEAD)
            .py(px(10.))
            .px(EDGE)
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("back")
                            .ml(-INSET - px(2.))
                            .h(height::CONTROL)
                            .min_w_0()
                            .pl(INSET)
                            .pr(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .rounded(radius::CONTROL)
                            .cursor_pointer()
                            .text_color(tokens.fg2)
                            .hover(|style| style.bg(tokens.hover).text_color(tokens.fg))
                            .child(icon(Lucide::LayoutGrid, px(16.), tokens.fg2))
                            .child(div().min_w_0().truncate().child(back))
                            .on_click(go_back),
                    )
                    .child(
                        div().mr(-BUTTON_RIM).child(
                            IconButton::new("fold", Lucide::PanelLeftClose, t!("characters.rail.collapse"))
                                .on_click(cx.listener(|this, _, _, cx| this.fold(cx))),
                        ),
                    ),
            )
            .child(div().flex().items_center().gap(px(4.)).child(
                SearchField::new("list-search", self.query.clone())
                    .placeholder(t!("characters.search.placeholder"))
                    .on_change(cx.listener(|this, query: &SharedString, _, cx| {
                        this.query = query.clone();
                        this.list.scroll_to_top();
                        this.arrange(cx);
                    }))
                    .on_submit(cx.listener(|this, _: &SharedString, _, cx| {
                        if !this.query.is_empty() {
                            this.open(0, cx);
                        }
                    })),
            ).when(has_categories, |line| {
                line.child(
                    div().mr(-BUTTON_RIM).child(
                        IconButton::new("category", Lucide::ListFilter, t!("characters.categories.choose"))
                            .active(category.is_some())
                            .align_end()
                            .menu(view_menu(cx, |this, _, cx| {
                                let list = this.list.clone();
                                category_menu(&this.library, move |_| list.scroll_to_top(), cx)
                            })),
                    ),
                )
            }))
    }
}

impl Render for CharacterList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let sections: Vec<usize> = self.sections.iter().map(|section| section.1).collect();
        let kinds: Vec<_> = self.sections.iter().map(|section| section.0).collect();
        let headings = kinds.iter().any(|kind| *kind != Heading::None) && !self.narrow;
        let body = if self.rows.is_empty() {
            div()
                .size_full()
                .pt(HEAD)
                .flex()
                .items_center()
                .justify_center()
                .text_color(tokens.fg3)
                .child(t!("characters.search.noMatches"))
                .into_any_element()
        } else {
            VirtualList::new("character-list", &self.list, self.rows.len(), cx.processor(Self::row))
                .item_height(px(52.))
                .padding(EDGE - INSET)
                .top(if self.narrow { NARROW_HEAD } else { HEAD })
                .when(headings, |list| {
                    list.sections(sections, px(32.), move |section, _, cx| {
                        div()
                            .h_full()
                            .px(INSET)
                            .flex()
                            .items_center()
                            .text_size(text::SMALL)
                            .text_color(cx.tokens().fg3)
                            .child(kinds[section].label())
                    })
                })
                .key(cx.processor(|this, index: usize, _, cx| {
                    let characters = this.library.read(cx).characters();
                    this.rows.get(index).and_then(|row| characters.get(row.index)).map(|character| character.name.clone())
                }))
                .current(self.current)
                .on_select(cx.listener(|this, index: &usize, _, cx| this.open(*index, cx)))
                .into_any_element()
        };
        div().size_full().relative().overflow_hidden().child(body).child(self.head(cx))
    }
}
