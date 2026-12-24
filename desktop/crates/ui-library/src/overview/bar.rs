//! The bar over the pictures: the tabs of the library, which folders and in which order,
//! searching, and everything that concerns the library as a whole.

use qaqr_core::view::{categories::LibraryCategory, character_list::CharacterSort};
use qaqr_ui::{label::tooltip, prelude::*};

use super::{Overview, groups};
use crate::{
    imports::{self, ImportTarget},
    library::Heading,
};

pub const HEIGHT: Pixels = px(58.);
/// Below this width the numbers are left out and the search is short.
const ROOMY: Pixels = px(1180.);

impl Overview {
    pub(super) fn bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let library = self.library.read(cx);
        let roomy = window.viewport_size().width > ROOMY;
        let total: usize = self.rows.iter().map(|row| row.counts.mod_count).sum();
        let has_tabs = library.layout().tabs.len() > 1;
        let summary = if library.category() == Some(LibraryCategory::Characters) || !has_tabs {
            t!("characters.list.summary", visibleCharactersCount = self.rows.len(), totalVisibleMods = total)
        } else {
            t!("characters.categories.summary", count = self.rows.len(), mods = total)
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(HEIGHT)
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded_t(radius::ISLAND - px(1.))
            .block_mouse_except_scroll()
            .bar(&tokens)
            .border_b_1()
            .border_color(tokens.line)
            .map(|bar| {
                if has_tabs {
                    bar.child(self.tabs(cx))
                } else {
                    bar.child(
                        div()
                            .flex_none()
                            .pl(px(4.))
                            .font_family(theme::FONT_DISPLAY)
                            .text_size(text::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("characters.list.title")),
                    )
                }
            })
            .child(self.filters(cx))
            .when(roomy, |bar| {
                bar.child(div().min_w_0().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(summary))
            })
            .child(div().flex_1().min_w_0())
            .child(
                div().w(px(if roomy { 220. } else { 122. })).flex_none().child(
                    SearchField::new("search", self.query.clone())
                        .placeholder(t!(if roomy { "characters.categories.search" } else { "characters.rail.search" }))
                        .on_change(cx.listener(|this, query: &SharedString, _, cx| this.search(query.clone(), cx)))
                        .on_submit(cx.listener(|this, _: &SharedString, _, cx| {
                            if let Some(item) = this.current {
                                this.open(item, cx);
                            }
                        })),
                ),
            )
            .child(
                IconButton::new("more", Lucide::Ellipsis, t!("common.actions.more"))
                    .loading(self.tools.read(cx).is_busy())
                    .align_end()
                    .menu(view_menu(cx, |this, _, cx| this.tools.update(cx, |tools, cx| tools.library_menu(cx)))),
            )
            .child(
                Button::new("import", t!(if roomy { "characters.import.title" } else { "desktop.import.short" }))
                    .primary()
                    .icon(Lucide::Plus)
                    .on_click(|_, window, cx| imports::open(ImportTarget::default(), window, cx)),
            )
    }

    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let library = self.library.read(cx);
        let mut tabs =
            Segmented::new("tabs", library.category()).option(None::<LibraryCategory>, t!("characters.categories.all"));
        for tab in &library.layout().tabs {
            tabs = tabs.option(Some(*tab), tab.label());
        }
        tabs.on_change(cx.listener(|this, tab: &Option<LibraryCategory>, _, cx| this.show_tab(*tab, cx)))
    }

    fn show_tab(&mut self, tab: Option<LibraryCategory>, cx: &mut Context<Self>) {
        self.grid.scroll_to_top();
        self.library.update(cx, |library, cx| library.select_category(tab, cx));
    }

    /// Everything besides the tabs that decides what is listed.
    fn filters(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let library = self.library.read(cx);
        let active = !library.loaders().filter.is_empty() || !library.preferences().show_all;
        FilterMenu::new("filters", view_menu(cx, Self::filter_menu)).active(usize::from(active)).on_clear(cx.listener(
            |this, _, _, cx| {
                this.library.update(cx, |library, cx| {
                    library.select_loader("", cx);
                    library.arrange(|preferences| preferences.set_show_all(true), cx);
                });
            },
        ))
    }

    fn filter_menu(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Menu {
        let library = self.library.read(cx);
        let (preferences, loaders) = (library.preferences(), library.loaders().clone());
        let (sort, show_all) = (preferences.sort, preferences.show_all);
        // A loader never lists folders without its Mods, so these exclude each other.
        let shown = |label: String, all: bool, cx: &mut Context<Self>| {
            let chosen = loaders.filter.is_empty() && show_all == all;
            MenuItem::choice(label, chosen).keep_open().on_click(cx.listener(move |this, _, _, cx| {
                this.grid.scroll_to_top();
                this.library.update(cx, |library, cx| {
                    library.select_loader("", cx);
                    library.arrange(|preferences| preferences.set_show_all(all), cx);
                });
            }))
        };
        let mut menu = Menu::new()
            .heading(t!("common.fields.display"))
            .item(shown(t!("characters.categories.showEmpty"), true, cx))
            .item(shown(t!("characters.filter.withContent"), false, cx));
        for loader in &loaders.loaders {
            let id = loader.id.clone();
            let label = t!("mods.loaders.onlyHint", loader = loader.label);
            let mut entry = MenuItem::choice(label, loaders.filter == loader.id).keep_open().on_click(cx.listener(
                move |this, _, _, cx| {
                    this.grid.scroll_to_top();
                    this.library.update(cx, |library, cx| library.select_loader(&id, cx));
                },
            ));
            if !loader.enabled {
                entry = entry.description(t!("mods.loaders.offHint", loader = loader.label));
            }
            menu = menu.item(entry);
        }
        let sorted = |label: String, by: CharacterSort, cx: &mut Context<Self>| {
            MenuItem::choice(label, sort == by).keep_open().on_click(cx.listener(move |this, _, _, cx| {
                this.grid.scroll_to_top();
                this.library.update(cx, |library, cx| library.arrange(|preferences| preferences.set_sort(by), cx));
            }))
        };
        let common = sorted(t!("characters.sort.usage"), CharacterSort::Common, cx);
        menu.separator()
            .heading(t!("common.fields.sort"))
            .item(common.description(t!("characters.sort.usageHint")))
            .item(sorted(t!("characters.sort.modCount"), CharacterSort::ModCount, cx))
            .item(sorted(t!("common.fields.name"), CharacterSort::Name, cx))
    }

    /// The name over a tab, which a click opens, or over a kind, which has a place for new folders.
    pub(super) fn heading(&mut self, section: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let Some((heading, count)) = self.sections.get(section).copied() else { return div().into_any_element() };
        let line = div()
            .id("heading")
            .group("heading")
            .h_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().text_size(text::LARGE).font_weight(FontWeight::SEMIBOLD).child(heading.label()))
            .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(count.to_string()));
        match heading {
            Heading::None => div().into_any_element(),
            Heading::Tab(tab) => line
                .cursor_pointer()
                .tooltip(tooltip(t!("characters.categories.viewCategory", title = tab.label())))
                .child(
                    div()
                        .opacity(0.)
                        .group_hover("heading", |style| style.opacity(1.))
                        .child(icon(Lucide::ChevronRight, px(14.), tokens.fg3)),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.show_tab(Some(tab), cx)))
                .into_any_element(),
            Heading::Kind(place) => line
                .child(
                    IconButton::new("add", Lucide::Plus, t!("characters.categories.add"))
                        .small()
                        .on_click(move |_, window, cx| groups::add(Some(place), window, cx)),
                )
                .into_any_element(),
        }
    }
}
