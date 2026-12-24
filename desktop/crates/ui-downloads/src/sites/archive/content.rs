//! The wall of posts and the directory of authors.

use qaqr_core::{
    api::sites::{ChangeKind, CreatorItem, Post},
    view::downloads::{compact_number, date_time, short_date},
};
use qaqr_ui::{label::Tone, prelude::*};

use super::{ArchiveView, Content, Place, Shelf, author_key, command};
use crate::sites::{
    art::{art, portrait},
    card::{cover, directory, wall},
    feed::Load,
    states,
};

impl ArchiveView {
    pub(super) fn render_content(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let content = self.render_shelf(cx);
        div().relative().size_full().overflow_hidden().child(content).child(self.render_bar(cx))
    }

    fn render_shelf(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = *self.shared.look.read(cx);
        let (on_end, retry) = (command(cx, Self::load_more), command(cx, Self::retry));
        let Some(shelf) = self.shelves.get(&self.place) else {
            return match &self.unreadable {
                Some(failure) => states::failed(failure, command(cx, Self::load_state)),
                None => states::waiting(look),
            };
        };
        let filtered = !shelf.query.is_empty() || shelf.service.is_some();
        match &shelf.content {
            Content::Posts(feed) => {
                if feed.items.is_empty() {
                    return match feed.failure() {
                        Some(failure) => states::failed(failure, retry.clone()),
                        None if feed.is_empty() => self.render_empty(filtered, cx),
                        None => states::waiting(look),
                    };
                }
                wall("posts", &feed.scroll, feed.items.len(), look, cx.processor(|this, item, _, cx| this.post_card(item, cx)))
                    .key(cx.processor(|this, item, _, _| this.post_at(item).map(Post::key)))
                    .current(feed.current)
                    .on_select(cx.listener(|this, item: &usize, _, cx| this.point_at(*item, cx)))
                    .on_open(cx.listener(|this, item: &usize, window, cx| this.open_post(*item, window, cx)))
                    .on_near_end(on_end.clone())
                    .when_some(states::tail(feed.is_loading(), feed.failure(), retry.clone()), |grid, tail| grid.footer(tail))
                    .into_any_element()
            }
            Content::Authors(feed) => {
                if feed.items.is_empty() {
                    return match feed.failure() {
                        Some(failure) => states::failed(failure, retry.clone()),
                        None if feed.is_empty() => self.render_empty(filtered, cx),
                        None => states::waiting_authors(),
                    };
                }
                let draw = cx.processor(|this, item, _, cx| this.author_card(item, cx));
                directory(&feed.scroll, feed.items.len(), draw)
                    .key(cx.processor(|this, item, _, _| this.listed_author(item).map(|author| author_key(&author.creator))))
                    .on_near_end(on_end.clone())
                    .when_some(states::tail(feed.is_loading(), feed.failure(), retry.clone()), |grid, tail| grid.footer(tail))
                    .into_any_element()
            }
        }
    }

    /// The arrow keys went to another post.
    fn point_at(&mut self, item: usize, cx: &mut Context<Self>) {
        if let Some(Shelf { content: Content::Posts(feed), .. }) = self.shelves.get_mut(&self.place) {
            feed.current = Some(item);
            cx.notify();
        }
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        self.load(self.place.clone(), Load::More, false, cx);
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        self.load(self.place.clone(), Load::Retry, true, cx);
    }

    fn render_empty(&self, filtered: bool, cx: &mut Context<Self>) -> AnyElement {
        if filtered {
            return states::empty(
                Lucide::SearchX,
                t!("downloads.archive.noMatchingContent"),
                t!("downloads.archive.noMatchesHint"),
                Some(
                    Button::new("clear", t!("desktop.downloads.clearFilters"))
                        .on_click(cx.listener(|this, _, _, cx| this.clear_filters(cx))),
                ),
            );
        }
        let discover = || {
            Button::new("discover", t!("downloads.archive.discoverAuthors"))
                .icon(Lucide::Users)
                .on_click(cx.listener(|this, _, _, cx| this.go(Place::Authors, cx)))
        };
        match &self.place {
            Place::Updates if self.state.favorites.is_empty() => states::empty(
                Lucide::Heart,
                t!("downloads.archive.noFavoriteAuthors"),
                t!("desktop.downloads.noFavorites"),
                Some(discover()),
            ),
            Place::Updates => states::empty(
                Lucide::BellOff,
                t!("downloads.archive.noUnreadUpdates"),
                t!("downloads.archive.automaticCheckHint"),
                None,
            ),
            _ => states::empty(Lucide::Images, t!("downloads.archive.empty"), t!("downloads.archive.emptyHint"), None),
        }
    }

    fn post_at(&self, item: usize) -> Option<&Post> {
        match self.shelves.get(&self.place)? {
            Shelf { content: Content::Posts(feed), .. } => feed.items.get(item).map(|post| &**post),
            _ => None,
        }
    }

    fn listed_author(&self, item: usize) -> Option<&CreatorItem> {
        match self.shelves.get(&self.place)? {
            Shelf { content: Content::Authors(feed), .. } => feed.items.get(item),
            _ => None,
        }
    }

    fn post_card(&mut self, item: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(post) = self.post_at(item) else { return div().into_any_element() };
        let current = match self.shelves.get(&self.place) {
            Some(Shelf { content: Content::Posts(feed), .. }) => feed.current == Some(item),
            _ => false,
        };
        let (heart, hint) = self.heart(&post.creator);
        let files = post.attachments.len() + usize::from(post.file.is_some());
        let at_author = matches!(&self.place, Place::Author(_));
        let note: Vec<String> = (!at_author)
            .then(|| post.creator.name.clone())
            .into_iter()
            .chain(short_date(post.published))
            .collect();
        let picture = (!post.thumbnail.is_empty()).then(|| art(self.source, "", &post.thumbnail));
        let mut card = cover(&post.title, picture).note(note.join(" · ")).selected(current);
        if let Some(change) = &post.change {
            // Most posts of the list are new; only the others need a word.
            if change.kind == ChangeKind::Edited {
                card = card.badge(Badge::new(t!("downloads.archive.editedContent")).tone(Tone::Info).on_image());
            }
            card = card.action(
                IconButton::new("read", Lucide::Check, t!("downloads.archive.markRead"))
                    .small()
                    .on_image()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(post) = this.post_at(item).cloned() {
                            this.mark_post_read(&post, cx);
                        }
                    })),
            );
        }
        if post.preview_only {
            card = card.badge(Badge::new(t!("common.actions.preview")).on_image());
        }
        if files > 0 {
            card = card.badge(Badge::new(files.to_string()).icon(Lucide::Paperclip).on_image());
        }
        let (creator, key) = (post.creator.clone(), author_key(&post.creator));
        if !at_author {
            let creator = creator.clone();
            card = card.action(
                IconButton::new("author", Lucide::User, t!("downloads.archive.viewAuthorContent"))
                    .small()
                    .on_image()
                    .on_click(cx.listener(move |this, _, _, cx| this.open_author(creator.clone(), cx))),
            );
        }
        card = card.action(
            IconButton::new("heart", Lucide::Heart, hint)
                .small()
                .on_image()
                .active(heart.on)
                .loading(heart.busy)
                .disabled(!self.ready)
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_favorite(&creator, cx))),
        );
        div()
            .id("menu")
            .size_full()
            .context_menu(view_menu(cx, move |this, _, cx| this.post_menu(item, &key, cx)))
            .child(card.on_click(cx.listener(move |this, _, window, cx| this.open_post(item, window, cx))))
            .into_any_element()
    }

    fn post_menu(&self, item: usize, key: &str, cx: &mut Context<Self>) -> Menu {
        let Some(post) = self.post_at(item) else { return Menu::new() };
        let mut dates = vec![t!("downloads.archive.publishedDate", date = known_date(post.published))];
        if post.edited > 0 {
            dates.push(t!("downloads.archive.editedDate", date = known_date(post.edited)));
        }
        let url = SharedString::from(post.url.clone());
        let creator = post.creator.clone();
        let mut menu = Menu::new()
            .title(dates.join(" · "))
            .item(
                MenuItem::new(t!("desktop.downloads.openPost"))
                    .icon(Lucide::Image)
                    .on_click(cx.listener(move |this, _, window, cx| this.open_post(item, window, cx))),
            )
            .item(
                MenuItem::new(t!("downloads.post.openOriginal"))
                    .icon(Lucide::ExternalLink)
                    .disabled(url.is_empty())
                    .on_click(move |_, _, cx| crate::sites::open_in_browser(url.clone(), cx)),
            );
        if post.change.is_some() {
            menu = menu.item(MenuItem::new(t!("downloads.archive.markRead")).icon(Lucide::Check).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(post) = this.post_at(item).cloned() {
                        this.mark_post_read(&post, cx);
                    }
                },
            )));
        }
        let (heart, _) = self.heart(&creator);
        let opened = creator.clone();
        menu.separator()
            .item(
                MenuItem::new(t!("downloads.archive.viewAuthorContent"))
                    .icon(Lucide::User)
                    .on_click(cx.listener(move |this, _, _, cx| this.open_author(opened.clone(), cx))),
            )
            .item(
                MenuItem::new(if heart.on {
                    t!("desktop.downloads.unfavorite")
                } else {
                    t!("downloads.archive.favoriteAction")
                })
                .icon(if heart.on { Lucide::HeartOff } else { Lucide::Heart })
                .disabled(!self.ready || self.saving.contains(key))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_favorite(&creator, cx))),
            )
    }

    fn author_card(&mut self, item: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(author) = self.listed_author(item) else { return div().into_any_element() };
        let creator = author.creator.clone();
        let key = author_key(&creator);
        let (heart, hint) = self.heart(&creator);
        let unread = self.favorite(&key).map_or(0, |favorite| favorite.changes_count);
        let tokens = cx.tokens().clone();
        let mut facts = vec![creator.service.clone()];
        facts.push(t!("downloads.archive.favoriteCount", number = compact_number(creator.favorited)));
        if author.missing {
            facts = vec![t!("downloads.archive.missingAuthor")];
        } else if let Some(date) = short_date(creator.updated) {
            facts.push(t!("downloads.archive.updatedDate", date = date));
        }
        self.known.entry(key.clone()).or_insert_with(|| creator.clone());
        let (liked, opened) = (creator.clone(), creator.clone());
        div()
            .id("author")
            .size_full()
            .context_menu(view_menu(cx, move |this, _, cx| this.author_menu(&key, cx)))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(radius::CARD)
            .bg(tokens.control)
            .cursor_pointer()
            .hover(|style| style.bg(tokens.control_hover))
            .child(portrait(self.source, "", &creator.avatar, px(44.), cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(creator.name.clone()))
                            .when(unread > 0, |line| {
                                line.child(
                                    Badge::new(t!("downloads.archive.updateCount", changesCount = unread))
                                        .tone(Tone::Accent),
                                )
                            }),
                    )
                    .child(div().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(facts.join(" · "))),
            )
            .child(
                IconButton::new("heart", Lucide::Heart, hint)
                    .active(heart.on)
                    .loading(heart.busy)
                    .disabled(!self.ready)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_favorite(&liked, cx))),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.open_author(opened.clone(), cx)))
            .into_any_element()
    }
}

fn known_date(time: i64) -> String {
    date_time(time).unwrap_or_else(|| t!("common.status.noDate"))
}
