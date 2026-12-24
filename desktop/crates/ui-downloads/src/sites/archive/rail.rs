//! The left list: where to look, and the favourite authors.

use qaqr_core::{
    api::sites::{Creator, CreatorSort},
    view::downloads::{date_time, services},
};
use qaqr_ui::{card::ThumbRow, collection::VirtualList, prelude::*, surface::hairline};

use super::{ArchiveView, Place, author_key, command};
use crate::sites::art::art;

/// Fewer favourites than this are seen at a glance.
const SEARCHABLE: usize = 8;

impl ArchiveView {
    pub(super) fn render_rail(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let places = [
            (Place::Updates, Lucide::Bell, t!("desktop.downloads.updates"), self.state.post_update_count),
            (Place::Latest, Lucide::Images, t!("downloads.archive.latestContent"), 0),
            (Place::Authors, Lucide::Users, t!("desktop.downloads.allAuthors"), 0),
        ];
        let favorites = self.state.favorites.len();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().p(px(8.)).flex().flex_col().gap(px(2.)).children(places.into_iter().map(
                |(place, icon, label, count)| {
                    let chosen = self.place == place;
                    div().h(px(38.)).child(
                        ThumbRow::new(SharedString::from(format!("{place:?}")), label)
                            .icon(icon)
                            .thumb(px(26.), 1.)
                            .selected(chosen)
                            .when(count > 0, |row| row.trailing(news(count)))
                            .on_click(cx.listener(move |this, _, _, cx| this.go(place.clone(), cx))),
                    )
                },
            )))
            .child(div().px(px(16.)).child(hairline(&tokens)))
            .when(favorites >= SEARCHABLE, |rail| {
                rail.child(
                    div().px(px(12.)).pt(px(12.)).child(
                        // Ctrl+F belongs to the search of the content.
                        TextField::new("favorites", self.rail.typed.clone())
                            .icon(Lucide::Search)
                            .clearable()
                            .escape_clears()
                            .small()
                            .placeholder(t!("desktop.downloads.searchFavorites"))
                            .on_change(cx.listener(|this, text: &SharedString, _, cx| {
                                this.rail.typed = text.clone();
                                this.order_rail();
                                this.rail.scroll.scroll_to_top();
                                cx.notify();
                            })),
                    ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        if let Place::Author(key) = this.place.clone()
                            && event.keystroke.key == "delete"
                            && this.opened.contains(&key)
                        {
                            cx.stop_propagation();
                            this.close_author(&key, cx);
                        }
                    }))
                    .child(self.render_authors(cx)),
            )
    }

    fn render_authors(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(failure) = &self.unreadable {
            return div()
                .p(px(12.))
                .child(InlineError::new(failure.message.clone()).on_retry(command(cx, Self::load_state)))
                .into_any_element();
        }
        let opened = self.opened.len();
        let mut sections = Vec::new();
        if opened > 0 {
            sections.push(opened);
        }
        sections.push(self.rail.shown.len());
        let current = self.rail_position();
        let count = sections.iter().sum();
        let none = self.ready && self.state.favorites.is_empty();
        VirtualList::new("authors", &self.rail.scroll, count, cx.processor(|this, item, _, cx| this.author_row(item, cx)))
            .item_height(px(44.))
            .sections(
                sections,
                px(38.),
                cx.processor(move |this, section, _, cx| {
                    if section == 0 && opened > 0 {
                        this.heading(t!("desktop.downloads.openedAuthors"), None, cx).into_any_element()
                    } else {
                        this.favorites_heading(cx)
                    }
                }),
            )
            .key(cx.processor(|this, item, _, _| this.author_at(item).map(author_key)))
            .current(current)
            .on_select(cx.listener(|this, item: &usize, _, cx| {
                if let Some(creator) = this.author_at(*item).cloned() {
                    this.open_author(creator, cx);
                }
            }))
            .when(none, |list| {
                let tokens = cx.tokens();
                list.footer(
                    div()
                        .px(px(8.))
                        .text_size(text::SMALL)
                        .text_color(tokens.fg3)
                        .child(t!("desktop.downloads.noFavorites")),
                )
            })
            .into_any_element()
    }

    /// The line of the author that is shown.
    pub(super) fn rail_position(&self) -> Option<usize> {
        let Place::Author(key) = &self.place else { return None };
        let opened = self.opened.iter().position(|other| other == key);
        opened.or_else(|| {
            let mut favorites = self.rail.shown.iter().map(|index| author_key(&self.state.favorites[*index].creator));
            favorites.position(|other| other == *key).map(|index| index + self.opened.len())
        })
    }

    /// The author on a line of the list: first those that were opened, then the favourites.
    fn author_at(&self, item: usize) -> Option<&Creator> {
        match self.opened.get(item) {
            Some(key) => self.known.get(key),
            None => {
                let index = *self.rail.shown.get(item - self.opened.len())?;
                Some(&self.state.favorites.get(index)?.creator)
            }
        }
    }

    fn heading(&self, text: String, count: Option<usize>, cx: &App) -> Div {
        let tokens = cx.tokens();
        div()
            .size_full()
            .pl(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(text::SMALL)
            .text_color(tokens.fg3)
            .child(text)
            .when_some(count, |heading, count| heading.child(count.to_string()))
            .child(div().flex_1())
    }

    fn favorites_heading(&self, cx: &mut Context<Self>) -> AnyElement {
        let favorites = self.state.favorites.len();
        let heading =
            self.heading(t!("desktop.downloads.favorites"), Some(favorites).filter(|count| *count > 0), cx);
        if favorites == 0 {
            return heading.into_any_element();
        }
        let filtered = self.rail.service.is_some() || self.rail.sort != CreatorSort::default();
        heading
            .when(favorites > 1, |heading| {
                heading.child(
                    IconButton::new("order", Lucide::ArrowDownWideNarrow, t!("desktop.downloads.sortAndFilter"))
                        .small()
                        .active(filtered)
                        .menu(view_menu(cx, |this, _, cx| this.favorites_menu(cx))),
                )
            })
            .into_any_element()
    }

    /// What a check does, and when the last one was.
    pub(super) fn check_hint(&self) -> String {
        let last = date_time(self.state.last_checked_at).map_or_else(
            || t!("downloads.archive.notChecked"),
            |date| t!("downloads.archive.lastCheck", date = date),
        );
        format!("{} · {last}", t!("downloads.archive.checkHint"))
    }

    fn favorites_menu(&self, cx: &mut Context<Self>) -> Menu {
        let platforms = services(&self.state.favorites);
        let mut menu = Menu::new().heading(t!("common.fields.sortOrder"));
        for (sort, label) in sort_orders() {
            menu = menu.item(MenuItem::choice(label, self.rail.sort == sort).on_click(cx.listener(move |this, _, _, cx| {
                this.rail.sort = sort;
                this.order_rail();
                cx.notify();
            })));
        }
        if platforms.len() < 2 {
            return menu;
        }
        menu.separator().heading(t!("downloads.archive.platformFilter")).items(platform_items(
            &platforms,
            &self.rail.service,
            cx,
            |this, service, cx| {
                this.rail.service = service;
                this.order_rail();
                cx.notify();
            },
        ))
    }

    fn author_row(&mut self, item: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(creator) = self.author_at(item).cloned() else { return div().into_any_element() };
        let key = author_key(&creator);
        let favorite = self.favorite(&key);
        let unread = favorite.map_or(0, |favorite| favorite.changes_count);
        let missing = favorite.is_some_and(|favorite| favorite.missing);
        let detail = if missing { t!("downloads.archive.missingAuthor") } else { creator.service.clone() };
        let chosen = matches!(&self.place, Place::Author(other) if *other == key);
        let opened = favorite.is_none();
        let (source, avatar) = (self.source, creator.avatar.clone());
        let closing = key.clone();
        let row = ThumbRow::new("author", creator.name.clone())
            .picture(art(source, "", &avatar))
            .thumb(px(32.), 1.)
            .note(detail)
            .selected(chosen)
            .when(unread > 0, |row| row.trailing(news(unread)))
            .when(opened, |row| {
                row.action(
                    IconButton::new("close", Lucide::X, t!("downloads.archive.closeTab"))
                        .size(px(24.))
                        .on_click(cx.listener(move |this, _, _, cx| this.close_author(&closing, cx))),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| this.open_author(creator.clone(), cx)));
        div()
            .id("menu")
            .size_full()
            .context_menu(view_menu(cx, move |this, _, cx| this.author_menu(&key, cx)))
            .child(row)
            .into_any_element()
    }

    /// What can be done with an author, wherever he is shown.
    pub(super) fn author_menu(&self, key: &str, cx: &mut Context<Self>) -> Menu {
        let Some(creator) = self.creator(key).cloned() else { return Menu::new() };
        let favorite = self.favorite(key);
        let (unread, on) = (favorite.is_some_and(|favorite| favorite.unread()), favorite.is_some());
        let mut menu = Menu::new().title(creator.name.clone());
        if unread {
            let key = key.to_owned();
            menu = menu.item(
                MenuItem::new(t!("downloads.archive.markRead"))
                    .icon(Lucide::Check)
                    .on_click(cx.listener(move |this, _, _, cx| this.mark_author_read(&key, cx))),
            );
        }
        let (heart, url) = (creator.clone(), SharedString::from(creator.url.clone()));
        let label = if on { t!("desktop.downloads.unfavorite") } else { t!("downloads.archive.favoriteAction") };
        menu.item(
            MenuItem::new(label)
                .icon(if on { Lucide::HeartOff } else { Lucide::Heart })
                .disabled(!self.ready || self.saving.contains(key))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_favorite(&heart, cx))),
        )
        .item(
            MenuItem::new(t!("downloads.archive.authorHomepage"))
                .icon(Lucide::ExternalLink)
                .disabled(url.is_empty())
                .on_click(move |_, _, cx| crate::sites::open_in_browser(url.clone(), cx)),
        )
    }
}

/// How many posts are new.
fn news(count: usize) -> impl IntoElement {
    Badge::new(count.to_string()).tone(qaqr_ui::label::Tone::Accent)
}

pub(super) fn sort_orders() -> [(CreatorSort, String); 3] {
    [
        (CreatorSort::Updated, t!("downloads.archive.sortRecentlyUpdated")),
        (CreatorSort::Popular, t!("downloads.archive.sortMostFavorited")),
        (CreatorSort::Name, t!("downloads.archive.sortName")),
    ]
}

/// One choice for all platforms and one for each.
pub(super) fn platform_items(
    platforms: &[String],
    chosen: &Option<String>,
    cx: &mut Context<ArchiveView>,
    choose: impl Fn(&mut ArchiveView, Option<String>, &mut Context<ArchiveView>) + Clone + 'static,
) -> Vec<MenuItem> {
    let all = std::iter::once((None, t!("downloads.archive.allPlatforms")));
    all.chain(platforms.iter().map(|name| (Some(name.clone()), name.clone())))
        .map(|(value, label)| {
            let choose = choose.clone();
            MenuItem::choice(label, *chosen == value)
                .on_click(cx.listener(move |this, _, _, cx| choose(this, value.clone(), cx)))
        })
        .collect()
}
