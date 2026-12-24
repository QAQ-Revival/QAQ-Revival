//! All characters of the current game as pictures. The user comes to find a character and open
//! its Mods.

mod actions;
mod bar;
mod card;
pub mod cover;
mod groups;
mod hidden;
mod organize;
mod shape;
mod tools;

pub use card::{PortraitCard, numbers};
pub use shape::{CoverShape, shape_button};
pub use tools::LibraryTools;
pub(crate) use tools::{perform, report};

use qaqr_core::{
    api::characters::CharacterSummary,
    view::character_list::{CharacterListOptions, CharacterRow, CharacterSort, arrange},
};
use gpui_kit::base::ScrollbarHandle as _;
use qaqr_ui::prelude::*;

use crate::library::{Heading, Library, LibraryEvent, LibraryExt as _, LoadState};

const CARD_WIDTH: Pixels = px(164.);
/// Placeholders while the first list is read.
const PLACEHOLDERS: usize = 24;

pub struct Overview {
    library: Entity<Library>,
    grid: VirtualState,
    query: SharedString,
    /// Under their headings, below each in the chosen order.
    rows: Vec<CharacterRow>,
    sections: Vec<(Heading, usize)>,
    current: Option<usize>,
    tools: Entity<LibraryTools>,
}

impl Overview {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let library = cx.library();
        cx.subscribe(&library, |this, _, event: &LibraryEvent, cx| {
            if *event == LibraryEvent::Game {
                this.query = SharedString::default();
                this.current = None;
                this.grid.scroll_to_top();
            }
            this.arrange(cx);
        })
        .detach();
        let tools = cx.new(LibraryTools::new);
        cx.observe(&tools, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            library,
            grid: VirtualState::new(cx),
            query: SharedString::default(),
            rows: Vec::new(),
            sections: Vec::new(),
            current: None,
            tools,
        };
        this.arrange(cx);
        this
    }

    fn character<'a>(&self, item: usize, cx: &'a App) -> Option<&'a CharacterSummary> {
        let row = self.rows.get(item)?;
        self.library.read(cx).characters().get(row.index)
    }

    /// Which characters are shown, in which order.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        let selected = self.current.and_then(|item| self.character(item, cx)).map(|character| character.name.clone());
        let library = self.library.read(cx);
        let characters = library.characters();
        let options = CharacterListOptions {
            preferences: library.preferences(),
            sort: library.preferences().sort,
            show_empty: library.preferences().show_all,
            loaders: library.loaders(),
            query: &self.query,
            filled_first: false,
        };
        let rows = arrange(characters, library.index(), &options, |character| library.is_on_view(character));
        // All tabs together are only divided into tabs. An open tab shows each of its kinds, also
        // while nothing is in it; a search only shows what it found.
        let (rows, sections) = library.divide(rows, library.tab().is_some(), self.query.is_empty());
        self.current = selected.and_then(|name| rows.iter().position(|row| characters[row.index].name == name));
        self.rows = rows;
        self.sections = sections;
        cx.notify();
    }

    fn search(&mut self, query: SharedString, cx: &mut Context<Self>) {
        if self.query != query {
            self.query = query;
            self.grid.scroll_to_top();
            self.arrange(cx);
            // Enter opens the first match.
            self.current = (!self.query.is_empty() && !self.rows.is_empty()).then_some(0);
        }
    }

    fn can_reorder(&self, cx: &App) -> bool {
        self.query.is_empty() && self.library.read(cx).preferences().sort == CharacterSort::Common
    }

    fn open(&mut self, item: usize, cx: &mut Context<Self>) {
        if let Some(name) = self.character(item, cx).map(|character| character.name.clone()) {
            self.current = Some(item);
            crate::open_character(name.into(), cx);
        }
    }

    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let library = self.library.read(cx);
        let shape = CoverShape::of(library.game_id());
        match library.state() {
            LoadState::Loading if library.sorting().is_some() => self.sorting(library.sorting().flatten(), cx),
            LoadState::Loading => VirtualGrid::new("placeholders", &self.grid, PLACEHOLDERS, |_, _, cx| {
                div().size_full().rounded(radius::CARD).bg(cx.tokens().placeholder())
            })
            .min_width(shape.least_width(CARD_WIDTH))
            .aspect(shape.aspect())
            .top(bar::HEIGHT)
            .padding(bar::EDGE)
            .into_any_element(),
            LoadState::MissingFolder => self.missing_folder(cx),
            LoadState::Failed(error) => self.failed(error.clone()),
            LoadState::Ready if self.rows.is_empty() && self.sections.is_empty() => self.nothing(cx),
            LoadState::Ready => self.characters(window, cx),
        }
    }

    fn characters(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let shape = CoverShape::of(self.library.read(cx).game_id());
        let sections: Vec<usize> = self.sections.iter().map(|section| section.1).collect();
        let headings = self.sections.iter().any(|section| section.0 != Heading::None);
        VirtualGrid::new("characters", &self.grid, self.rows.len(), cx.processor(Self::card))
            .min_width(shape.least_width(CARD_WIDTH))
            .aspect(shape.aspect())
            .top(bar::HEIGHT)
            .padding(bar::EDGE)
            .when(headings, |grid| grid.sections(sections, px(44.), cx.processor(Self::heading)).section_gap(px(12.)))
            .key(cx.processor(|this, item: usize, _, cx| this.character(item, cx).map(|character| character.name.clone())))
            .current(self.current)
            .on_select(cx.listener(|this, item: &usize, _, cx| {
                this.current = Some(*item);
                cx.notify();
            }))
            .on_open(cx.listener(|this, item: &usize, _, cx| this.open(*item, cx)))
            .when(self.can_reorder(cx), |grid| {
                grid.draggable(|item, _, _| Lift::one(item))
                    .on_move(cx.listener(|this, moved: &Moved, window, cx| this.move_character(moved, window, cx)))
            })
            .into_any_element()
    }
}

impl Render for Overview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let body = self.body(window, cx);
        let bar = self.bar(cx);
        let far = !self.rows.is_empty() && self.grid.offset().y < px(-600.);
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .island(&tokens)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "f5" {
                    cx.stop_propagation();
                    this.tools.update(cx, |tools, cx| tools.refresh(window, cx));
                }
            }))
            .child(body)
            .child(bar)
            .when(far, |page| {
                page.child(
                    div().absolute().right(px(20.)).bottom(px(20.)).glass(&tokens, px(20.)).child(
                        IconButton::new("top", Lucide::ArrowUp, t!("common.actions.backToTop")).size(px(38.)).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.grid.scroll_to_top();
                                cx.notify();
                            }),
                        ),
                    ),
                )
            })
    }
}
