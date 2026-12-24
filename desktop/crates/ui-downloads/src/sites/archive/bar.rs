//! The bar over the content: what is shown, the search and the filters.

use qaqr_core::{
    api::sites::CreatorSort,
    view::downloads::{compact_number, short_date},
};
use qaqr_ui::prelude::*;

use super::{ArchiveView, Content, Place, Shelf, rail::{platform_items, sort_orders}};
use crate::sites::{art::art, bar::{ContentBar, title}};

impl ArchiveView {
    pub(super) fn render_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shelf = self.shelves.get(&self.place);
        let total = shelf.and_then(|shelf| match &shelf.content {
            Content::Posts(_) => None,
            Content::Authors(feed) => feed.total,
        });
        let bar = match &self.place {
            Place::Updates => ContentBar::new(title(t!("desktop.downloads.updates"), None, cx)),
            Place::Latest => ContentBar::new(title(t!("downloads.archive.latestContent"), None, cx)),
            Place::Authors => {
                let count = total.map(|total| t!("downloads.archive.authorsCount", number = compact_number(total as u64)));
                ContentBar::new(title(t!("desktop.downloads.allAuthors"), count, cx))
            }
            Place::Author(key) => ContentBar::new(self.author_title(key, cx)),
        };
        let bar = bar.tool(self.search_field(shelf, cx));
        let bar = match &self.place {
            Place::Updates | Place::Authors => bar.tool(self.filter_button(shelf, cx)),
            _ => bar,
        };
        match &self.place {
            Place::Updates => bar
                .when(self.state.post_update_count > 0, |bar| {
                    bar.tool(
                        Button::new("read-all", t!("downloads.archive.markAllRead"))
                            .icon(Lucide::CheckCheck)
                            .loading(self.marking)
                            .disabled(self.is_checking())
                            .on_click(cx.listener(|this, _, _, cx| this.mark_all_read(cx))),
                    )
                })
                .tool(
                    Button::new("check", t!("downloads.archive.checkUpdates"))
                        .icon(Lucide::RefreshCw)
                        .loading(self.is_checking())
                        .disabled(!self.ready || self.state.favorites.is_empty())
                        .tooltip(if self.state.favorites.is_empty() {
                            t!("downloads.archive.favoriteBeforeCheck")
                        } else {
                            self.check_hint()
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.check(cx))),
                ),
            Place::Author(key) => self.author_tools(bar, key, cx),
            _ => bar,
        }
    }

    fn search_field(&self, shelf: Option<&Shelf>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let placeholder = match &self.place {
            Place::Updates => t!("downloads.archive.searchUpdatesPlaceholder"),
            Place::Latest => t!("downloads.archive.searchContentPlaceholder"),
            Place::Authors => t!("downloads.archive.searchAuthorsPlaceholder"),
            Place::Author(_) => t!("downloads.archive.searchAuthorContentPlaceholder"),
        };
        div().flex_1().min_w(px(120.)).max_w(px(300.)).child(
            SearchField::new("search", shelf.map(|shelf| shelf.typed.clone()).unwrap_or_default())
                .placeholder(placeholder)
                .on_change(cx.listener(|this, text: &SharedString, _, cx| this.type_query(text, cx)))
                .on_submit(cx.listener(|this, _: &SharedString, _, cx| this.search(cx))),
        )
    }

    fn filter_button(&self, shelf: Option<&Shelf>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let active = shelf.is_some_and(|shelf| shelf.service.is_some() || shelf.sort != CreatorSort::default());
        IconButton::new("filter", Lucide::ListFilter, t!("desktop.downloads.sortAndFilter"))
            .filled()
            .active(active)
            .menu(view_menu(cx, |this, _, cx| this.filter_menu(cx)))
    }

    fn filter_menu(&self, cx: &mut Context<Self>) -> Menu {
        let Some(shelf) = self.shelves.get(&self.place) else { return Menu::new() };
        let mut menu = Menu::new();
        if self.place == Place::Authors {
            menu = menu.heading(t!("common.fields.sortOrder")).items(sort_orders().map(|(sort, label)| {
                MenuItem::choice(label, shelf.sort == sort)
                    .on_click(cx.listener(move |this, _, _, cx| this.filter(|shelf| shelf.sort = sort, cx)))
            }));
        }
        let mut platforms = shelf.services.clone();
        // The chosen one stays in the menu when nothing of it is left.
        if let Some(service) = &shelf.service
            && !platforms.contains(service)
        {
            platforms.push(service.clone());
        }
        menu.separator().heading(t!("downloads.archive.platformFilter")).items(platform_items(
            &platforms,
            &shelf.service,
            cx,
            |this, service, cx| this.filter(|shelf| shelf.service = service, cx),
        ))
    }

    fn author_title(&self, key: &str, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let Some(creator) = self.creator(key) else { return div().into_any_element() };
        let mut facts = vec![creator.service.clone()];
        if creator.favorited > 0 {
            facts.push(t!("downloads.archive.favoriteCount", number = compact_number(creator.favorited)));
        }
        if let Some(date) = short_date(creator.updated) {
            facts.push(t!("downloads.archive.updatedDate", date = date));
        }
        let name = SharedString::from(creator.name.clone());
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                IconButton::new("back", Lucide::ArrowLeft, t!("common.actions.back"))
                    .on_click(cx.listener(|this, _, _, cx| this.go(this.home.clone(), cx))),
            )
            .child(div().size(px(36.)).flex_none().child(art(self.source, "", &creator.avatar).rounded(px(10.))))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("author")
                            .truncate()
                            .text_size(text::LARGE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone())
                            .tooltip(qaqr_ui::label::tooltip(format!("{name} · {}", creator.id))),
                    )
                    .child(div().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(facts.join(" · "))),
            )
            .into_any_element()
    }

    fn author_tools(&self, bar: ContentBar, key: &str, cx: &mut Context<Self>) -> ContentBar {
        let Some(creator) = self.creator(key).cloned() else { return bar };
        let unread = self.favorite(key).is_some_and(|favorite| favorite.unread());
        let (heart, hint) = self.heart(&creator);
        let (key, url) = (key.to_owned(), SharedString::from(creator.url.clone()));
        bar.when(unread, |bar| {
            bar.tool(
                IconButton::new("read", Lucide::Check, t!("downloads.archive.markRead"))
                    .filled()
                    .loading(self.marking)
                    .on_click(cx.listener(move |this, _, _, cx| this.mark_author_read(&key, cx))),
            )
        })
        .tool(
            IconButton::new("heart", Lucide::Heart, hint)
                .filled()
                .active(heart.on)
                .loading(heart.busy)
                .disabled(!self.ready)
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_favorite(&creator, cx))),
        )
        .tool(
            IconButton::new("homepage", Lucide::ExternalLink, t!("downloads.archive.authorHomepage"))
                .filled()
                .disabled(url.is_empty())
                .on_click(move |_, _, cx| crate::sites::open_in_browser(url.clone(), cx)),
        )
    }
}
