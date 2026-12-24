//! The things beside the open one: every name card while one is open, every piece of music.

use qaqr_core::{
    games::arknights::view::{
        items::{Item, Listed as _},
        listed::Section,
        parts::Kind,
    },
    view::search::normalize,
};
use qaqr_ui::{label::tooltip, prelude::*};

use super::{Links, Target, tiles::mod_counts};
use crate::{
    library::{ArknightsLibrary, Contents},
    thumb::{Subject, Thumb, part_icon},
};

const ROW: Pixels = px(58.);
/// A sound has no picture, so its row is lower.
const SOUND_ROW: Pixels = px(42.);

pub(super) struct Siblings {
    library: Entity<ArknightsLibrary>,
    links: Links,
    open: SharedString,
    section: Option<Section>,
    query: SharedString,
    /// Positions in the directory's items.
    rows: Vec<usize>,
    list: VirtualState,
    /// What the rows were arranged from.
    arranged: Option<Contents>,
}

impl Siblings {
    pub fn new(open: SharedString, links: Links, cx: &mut Context<Self>) -> Self {
        let library = ArknightsLibrary::global(cx);
        cx.observe(&library, |this, library, cx| {
            let contents = library.read(cx).contents();
            if this.arranged.as_ref() == Some(&contents) { cx.notify() } else { this.arrange(cx) }
        })
        .detach();
        let mut this = Self {
            library,
            links,
            open,
            section: None,
            query: SharedString::default(),
            rows: Vec::new(),
            list: VirtualState::new(cx),
            arranged: None,
        };
        this.arrange(cx);
        if let Some(row) = this.current(cx) {
            this.list.reveal(row);
        }
        this
    }

    pub fn set_open(&mut self, open: SharedString, cx: &mut Context<Self>) {
        self.open = open;
        self.arrange(cx);
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        self.arranged = Some(self.library.read(cx).contents());
        let directory = self.library.read(cx).directory().clone();
        self.section = directory.item(&self.open).map(|item| item.section).or(self.section);
        let query = normalize(&self.query);
        self.rows = (0..directory.items.len())
            .filter(|at| {
                let item = &directory.items[*at];
                Some(item.section) == self.section
                    && (query.is_empty() || normalize(&item.title).contains(&query) || item.key.contains(&query))
            })
            .collect();
        cx.notify();
    }

    fn current(&self, cx: &App) -> Option<usize> {
        let directory = self.library.read(cx).directory();
        self.rows.iter().position(|at| directory.items.get(*at).is_some_and(|item| item.id == self.open.as_ref()))
    }

    fn follow(&self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.rows.get(row).and_then(|at| Some(self.library.read(cx).directory().items.get(*at)?.id.clone()));
        if let Some(id) = id {
            (self.links.open.clone())(Target::Item(id.into()), None, window, cx);
        }
    }

    fn row(&mut self, row: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let directory = self.library.read(cx).directory().clone();
        let Some(item): Option<&std::sync::Arc<Item>> = self.rows.get(row).and_then(|at| directory.items.get(*at))
        else {
            return div().into_any_element();
        };
        let tokens = cx.tokens().clone();
        let kind = Kind::Item(item.section);
        let selected = item.id == self.open.as_ref();
        div()
            .id("sibling")
            .size_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(11.))
            .cursor_pointer()
            .map(|row| if selected { row.bg(tokens.accent_soft) } else { row.hover(|style| style.bg(tokens.hover)) })
            .map(|row| {
                if kind.is_sound() {
                    row.child(icon(part_icon(kind), px(16.), tokens.fg3))
                } else {
                    row.child(
                        div()
                            .w(px(68.))
                            .h(px(44.))
                            .flex_none()
                            .child(Thumb::new(Subject::of_item(item), part_icon(kind))),
                    )
                }
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(if selected { tokens.accent_text } else { tokens.fg })
                    .child(item.title.clone()),
            )
            .children(mod_counts((item.enabled_count(), item.mod_count()), &tokens))
            .tooltip(tooltip(item.title.clone()))
            .on_click(cx.listener(move |this, _, window, cx| this.follow(row, window, cx)))
            .into_any_element()
    }
}

impl Render for Siblings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let section = self.section;
        let title = section.map(Section::name).unwrap_or_default();
        let tab = self.library.read(cx).directory().item(&self.open).map(|item| item.tab).unwrap_or_default();
        let open = self.links.open.clone();
        let bar = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        IconButton::new("back", Lucide::ArrowLeft, t!("common.actions.back"))
                            .on_click(move |_, window, cx| open(Target::Tab(tab), None, window, cx)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(text::LARGE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    ),
            )
            .child(
                SearchField::new("search siblings", self.query.clone())
                    .small()
                    .placeholder(t!("common.actions.search"))
                    .on_change(cx.listener(|this, query: &SharedString, _, cx| {
                        this.query = query.clone();
                        this.list.scroll_to_top();
                        this.arrange(cx);
                    })),
            );
        let height = if section.is_some_and(|section| Kind::Item(section).is_sound()) { SOUND_ROW } else { ROW };
        let body = cx.processor(move |this: &mut Self, insets: Insets, _: &mut Window, cx: &mut Context<Self>| {
            let current = this.current(cx);
            // Asked only for the rows on the screen; a kind can have thousands.
            let own = cx.entity();
            let id = move |row: usize, cx: &App| {
                let this = own.read(cx);
                let directory = this.library.read(cx).directory();
                this.rows.get(row).and_then(|at| directory.items.get(*at)).map(|item| item.id.clone())
            };
            VirtualList::new("siblings", &this.list, this.rows.len(), cx.processor(Self::row))
                .item_height(height)
                .top(insets.top)
                .key(move |row, _, cx| id(row, cx))
                .current(current)
                .on_select(cx.listener(|this, row: &usize, window, cx| this.follow(*row, window, cx)))
        });
        div().size_full().child(
            ScrollPage::new("siblings page").padding(px(12.)).corner(radius::ISLAND - px(1.)).bar(bar).body(body),
        )
    }
}
