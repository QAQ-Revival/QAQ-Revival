//! The wall of GameBanana's Mods.

use qaqr_core::{
    api::sites::Post,
    view::downloads::short_date,
};
use qaqr_ui::{label::Tone, prelude::*};

use super::{BananaView, Load, SOURCE, command};
use crate::sites::{
    art::art,
    card::{cover, veiled, wall},
    failure::Failure,
    states,
};

impl BananaView {
    pub(super) fn render_content(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let content = self.render_wall(cx);
        div().relative().size_full().overflow_hidden().child(content).child(self.render_bar(cx))
    }

    fn render_wall(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = *self.shared.look.read(cx);
        if let Some(failure) = &self.unreadable {
            return states::failed(failure, command(cx, Self::describe));
        }
        if self.site.is_some() && !self.has_section() {
            return states::empty(
                Lucide::Unlink,
                t!("desktop.downloads.noSection"),
                t!("desktop.downloads.noSectionHint"),
                Some(
                    Button::new("section", t!("downloads.site.sectionSettings"))
                        .on_click(cx.listener(|this, _, window, cx| this.ask_section(window, cx))),
                ),
            );
        }
        let retry = command(cx, |this, cx| this.load(Load::Retry, cx));
        if self.feed.items.is_empty() {
            return match self.feed.failure() {
                Some(failure) if failure.verify.is_some() => self.render_verify(failure, cx),
                Some(failure) => states::failed(failure, retry),
                None if self.feed.is_empty() => self.render_empty(cx),
                None => states::waiting(look),
            };
        }
        wall(
            "mods",
            &self.feed.scroll,
            self.feed.items.len(),
            look,
            cx.processor(|this, item: usize, _, cx| this.card(item, cx)),
        )
        .key(cx.processor(|this, item: usize, _, _| this.feed.items.get(item).map(|post| post.key())))
        .current(self.feed.current)
        .on_select(cx.listener(|this, item: &usize, _, cx| {
            this.feed.current = Some(*item);
            cx.notify();
        }))
        .on_open(cx.listener(|this, item: &usize, window, cx| this.open_post(*item, window, cx)))
        .on_near_end(command(cx, |this, cx| this.load(Load::More, cx)))
        .when_some(states::tail(self.feed.is_loading(), self.feed.failure(), retry), |grid, tail| grid.footer(tail))
        .into_any_element()
    }

    /// The site wants to see the user first.
    fn render_verify(&self, failure: &Failure, cx: &mut Context<Self>) -> AnyElement {
        let url = failure.verify.clone().unwrap_or_default();
        states::empty(
            Lucide::ShieldQuestionMark,
            t!("downloads.site.loginRequired"),
            failure.message.to_string(),
            Some(
                Button::new("verify", t!("downloads.site.loginOrVerify"))
                    .primary()
                    .icon(Lucide::LogIn)
                    .loading(self.visit.is_some())
                    .on_click(cx.listener(move |this, _, _, cx| this.verify(url.clone(), cx))),
            ),
        )
    }

    fn render_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        let filtered = !self.query.is_empty() || self.category != 0;
        states::empty(
            Lucide::SearchX,
            t!("downloads.site.noMatches"),
            if self.hidden > 0 {
                t!("desktop.downloads.hiddenAdult", count = self.hidden)
            } else {
                t!("downloads.archive.noMatchesHint")
            },
            filtered.then(|| {
                Button::new("clear", t!("desktop.downloads.clearFilters"))
                    .on_click(cx.listener(|this, _, _, cx| this.clear_filters(cx)))
            }),
        )
    }

    fn card(&mut self, item: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(post) = self.feed.items.get(item).cloned() else { return div().into_any_element() };
        let veil = self.is_veiled(&post);
        // The site's own tame preview when it has one, and even that only as colours.
        let url = if veil && !post.safe_thumbnail.is_empty() { &post.safe_thumbnail } else { &post.thumbnail };
        let picture = (!url.is_empty()).then(|| art(SOURCE, &self.game_id, url).blurred(veil));
        let current = self.feed.current == Some(item);
        let note: Vec<String> = std::iter::once(post.creator.name.clone()).chain(short_date(post.published)).collect();
        let card = cover(&post.title, picture)
            .note(note.join(" · "))
            .selected(current)
            .when(post.is_adult() && !veil, |card| {
                card.badge(Badge::new(t!("downloads.gamebanana.adultBadge")).tone(Tone::Warning).on_image())
            })
            .on_click(cx.listener(move |this, _, window, cx| this.open_post(item, window, cx)));
        let menu = view_menu(cx, move |this, _, cx| this.card_menu(item, cx));
        let cell = div().id("menu").size_full().context_menu(menu);
        if veil {
            cell.child(veiled(card, t!("downloads.gamebanana.reveal"))).into_any_element()
        } else {
            cell.child(card).into_any_element()
        }
    }

    fn card_menu(&self, item: usize, cx: &mut Context<Self>) -> Menu {
        let Some(post) = self.feed.items.get(item) else { return Menu::new() };
        let url = SharedString::from(Post::clone(post).url);
        Menu::new()
            .item(
                MenuItem::new(if self.is_veiled(post) {
                    t!("downloads.gamebanana.reveal")
                } else {
                    t!("desktop.downloads.openPost")
                })
                .icon(Lucide::Image)
                .on_click(cx.listener(move |this, _, window, cx| this.open_post(item, window, cx))),
            )
            .item(
                MenuItem::new(t!("downloads.post.openOriginal"))
                    .icon(Lucide::ExternalLink)
                    .disabled(url.is_empty())
                    .on_click(cx.listener(move |this, _, _, cx| this.browse(url.clone(), cx))),
            )
    }
}
